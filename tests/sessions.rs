//! Sessions live in the database, where requests of one browser that overlap keep what each of them stored.

use app::http::handlers::profile;
use app::models::User;
use laravel::model::create;
use laravel::testing::prelude::*;
use tokio::sync::Notify;

/// The request in the background has read its session.
static STARTED: Notify = Notify::const_new();
/// The request in the background may answer, which stores its session.
static ANSWER: Notify = Notify::const_new();

fn with_a_request_in_the_background() -> Application {
    app::testing::configure()
        .with_envs([("SESSION_DRIVER", "database")])
        .with_routing(|routing, _| {
            routing.web(|route| {
                route.get("/background", async || {
                    STARTED.notify_one();
                    ANSWER.notified().await;
                    "done"
                });
            });
        })
        .create()
}

#[laravel::test(app = with_a_request_in_the_background)]
async fn a_toast_outlives_a_request_that_overlaps_the_save(app: Application) -> laravel::Result<()> {
    let user = create!(User::factory() { name: "Anna" }).await?;
    let appearance = route!(profile::appearance::update)?;
    let page = app.get(route!(profile::edit)?).acting_as(&user).await;

    // A fetch changes nothing in the session, a page is remembered there as the previous one.
    for requested_with in [Some("XMLHttpRequest"), None] {
        let background = async {
            let request = app.get("/background").with_cookies_from(&page).acting_as(&user);
            match requested_with {
                Some(value) => request.header("X-Requested-With", value),
                None => request,
            }
            .await
            .assert_ok();
        };
        let save = async {
            STARTED.notified().await;
            app.put(&appearance)
                .with_cookies_from(&page)
                .acting_as(&user)
                .form([("appearance", "dark")])
                .await
                .assert_redirect();
            ANSWER.notify_one();
        };
        tokio::join!(background, save);

        app.get(route!(profile::edit)?)
            .with_cookies_from(&page)
            .acting_as(&user)
            .await
            .assert_inertia()
            .flash("toast", json!({ "type": "success", "message": "Appearance saved." }));
    }

    Ok(())
}
