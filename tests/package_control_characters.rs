//! A NUL in what reaches the packages' endpoints and lists used to reach the database, which refused it with an
//! internal error and an alarm mail to every super admin. Now OAuth answers as for any client it doesn't know, and a
//! list drops such a filter as one that doesn't parse.

use app::features::MailStatus;
#[cfg(feature = "mcp")]
use app::mcp::Area;
#[cfg(feature = "mcp")]
use app::models::User;
#[cfg(feature = "mcp")]
use app::permissions::{MANAGE_MCP, USE_MCP, VIEW_AUDIT};
#[cfg(feature = "mcp")]
use app::testing::{mcp_call, mcp_token};
#[cfg(feature = "mcp")]
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::{db, mail};
use laravel_rust_authentication::Methods;
#[cfg(feature = "mcp")]
use laravel_rust_permissions::HasPermissions;

#[cfg(feature = "oauth")]
#[laravel::test]
async fn oauth_answers_a_client_id_with_a_nul_as_an_unknown_client(app: Application) -> laravel::Result<()> {
    for endpoint in ["/oauth/token", "/oauth/revoke"] {
        let answer = app
            .post(endpoint)
            .form([
                ("grant_type", "client_credentials"),
                ("token", "x"),
                ("client_id", "oauth_a\0b"),
            ])
            .await;
        answer.assert_status(401);
        assert_eq!(answer.json()["error"], "invalid_client", "{endpoint}");
    }

    let ada = create!(User::factory() { name: "Ada" }).await?;
    ada.give_permission(&USE_MCP).await?;
    app::testing::with_second_factor(&ada).await?;
    app.get("/oauth/authorize?response_type=code&client_id=a%00b")
        .acting_as(&ada)
        .header("accept", "application/json")
        .await
        .assert_status(400)
        .assert_json_path("error", "unknown_client");

    Ok(())
}

#[cfg(feature = "mcp")]
#[laravel::test]
async fn the_mcp_lists_and_the_log_drop_a_filter_with_a_nul(app: Application) -> laravel::Result<()> {
    let olga = create!(User::factory() { name: "Olga" }).await?;
    for permission in [USE_MCP, MANAGE_MCP, VIEW_AUDIT] {
        olga.give_permission(&permission).await?;
    }
    app::testing::with_second_factor(&olga).await?;

    for path in [
        "/administration/mcp/actions?tool=users%00update",
        "/administration/mcp/actions?holder=us%00er:1",
        "/administration/mcp/tokens?holder=us%00er:1",
        "/administration/audit?action=crea%00ted",
        "/administration/audit?subject=us%00er:1",
        "/administration/audit?actor=us%00er:1",
    ] {
        let page = app
            .get(path)
            .acting_as(&olga)
            .header("accept", "application/json")
            .await;
        assert_eq!(page.status(), 200, "{path}: {}", page.text());
    }
    app.delete("/administration/mcp/holders/us%00er/1/tokens")
        .acting_as(&olga)
        .header("accept", "application/json")
        .await
        .assert_status(404);

    let token = mcp_token(&olga, &[Area::Audit], true).await?;
    let listed = mcp_call(&app, &token, "audit_entries_list", json!({ "action": "crea\u{0}ted" })).await;
    assert_eq!(listed["isError"], json!(false), "{listed}");
    assert!(listed["structuredContent"]["query"]["action"].is_null(), "{listed}");

    Ok(())
}

#[laravel::test(app = app::testing::working)]
async fn a_sign_up_with_a_nul_in_the_name_is_refused_in_the_browsers_language(app: Application) -> laravel::Result<()> {
    MailStatus::passed_test().await?;
    app.scope(Methods::current).await?;
    db::table("features")
        .filter(db::col("name").eq("authentication_methods"))
        .update(db::values! { value: json!({ "registration": true }).to_string() })
        .await?;
    let _mail = mail::fake();
    let password = "ein-langes-gewaehltes-passwort";

    for (language, refused) in [
        ("en", "The name field can't contain control or invisible characters."),
        (
            "de",
            "Das Feld Name darf keine Steuerzeichen oder unsichtbaren Zeichen enthalten.",
        ),
    ] {
        for name in ["Gr\0ace", "Gr\u{202E}ace"] {
            app.post("/register")
                .header("accept-language", language)
                .json(json!({ "name": name, "email": "grace@example.com", "password": password, "password_confirmation": password }))
                .await
                .assert_invalid_messages(&[("name", refused)]);
        }
    }
    assert_eq!(db::table("authentication_sign_ups").count().await?, 0);

    Ok(())
}
