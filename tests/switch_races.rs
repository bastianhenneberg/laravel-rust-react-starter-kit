//! Two changes of one of the installation's switches at the same moment: the later one sees what the earlier one
//! stored, so the audit log tells each change once.

mod races;

use app::features::{Devtools, Theme};
use app::models::User;
use app::modules::fixture;
use app::testing::audit_trail;
use laravel::testing::prelude::*;
use races::{Race, database_server, hold_until, on_fresh_database};

/// Makes the same change twice while the row of the switch `feature` is held, so both have read what the switch was
/// before either changes it. Each runs in a context of its own, as two requests do.
async fn change_twice(
    own: &Application,
    feature: &str,
    change: impl AsyncFn() -> laravel::Result<()>,
) -> laravel::Result<()> {
    let race = Race::with_second_side(1);
    let row = format!("SELECT * FROM features WHERE name = '{feature}' FOR UPDATE");
    let held = hold_until(&row, &race);
    let first = async {
        race.holding.wait().await?;
        own.scope(&change).await
    };
    let second = async {
        race.holding.wait().await?;
        race.second_side(own.scope(&change)).await
    };
    let (held, first, second) = laravel::task::join!(held, first, second);

    held.and(first).and(second)
}

#[laravel::test(app = database_server)]
async fn the_same_change_made_twice_at_once_is_logged_once(_server: Application) -> laravel::Result<()> {
    on_fresh_database("switch_races", async |own| {
        let sam = User::factory().super_admin().create().await?;
        // Read once, each switch is stored as it starts out.
        Theme::current().await?;
        Devtools::shown().await?;
        fixture::MODULE.is_enabled().await?;

        change_twice(own, "theme", async || Theme::Warm.choose().await).await?;
        change_twice(own, "devtools", async || Devtools::show(false).await).await?;
        let module = format!("module.{}", fixture::MODULE.name);
        change_twice(own, &module, async || fixture::MODULE.switch(true).await).await?;

        assert_eq!(audit_trail(&sam, "feature", "theme").await?.len(), 1);
        assert_eq!(audit_trail(&sam, "feature", "devtools").await?.len(), 1);
        assert_eq!(audit_trail(&sam, "module", fixture::MODULE.name).await?.len(), 1);

        Ok(())
    })
    .await
}

#[cfg(feature = "monitor")]
#[laravel::test(app = database_server)]
async fn the_monitor_switched_off_twice_at_once_is_logged_once(_server: Application) -> laravel::Result<()> {
    on_fresh_database("switch_races_monitor", async |own| {
        let sam = User::factory().super_admin().create().await?;
        laravel_rust_monitor::activate().await?;

        change_twice(own, "monitor", async || app::monitor::switch_recording(false).await).await?;

        assert_eq!(audit_trail(&sam, "feature", "monitor").await?.len(), 1);

        Ok(())
    })
    .await
}
