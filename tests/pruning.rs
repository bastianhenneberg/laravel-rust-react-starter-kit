//! What the installation keeps only for a while is pruned every day, on one runner: the packages schedule their own.

use laravel::testing::prelude::*;
use serde_json::Value;

/// The scheduled command lines, each with its cron expression and whether it runs on one runner only.
async fn scheduled(app: &Application) -> laravel::Result<Vec<(String, String, bool)>> {
    let listed = app.command("schedule:list --json").await;
    listed.assert_successful();
    let tasks: Vec<Value> = serde_json::from_str(listed.output().trim())?;

    Ok(tasks
        .iter()
        .map(|task| {
            (
                task["command"].as_str().unwrap_or_default().to_owned(),
                task["expression"].as_str().unwrap_or_default().to_owned(),
                task["on_one_server"] == Value::Bool(true),
            )
        })
        .collect())
}

#[laravel::test]
async fn the_packages_prune_their_data_every_day_on_one_runner(app: Application) -> laravel::Result<()> {
    let tasks = scheduled(&app).await?;

    for command in [
        #[cfg(feature = "mcp")]
        "mcp-access:prune",
        #[cfg(feature = "mcp")]
        "api-tokens:prune-expired",
        #[cfg(feature = "oauth")]
        "oauth:prune",
        "authentication:prune",
        "audit:prune",
        #[cfg(feature = "monitor")]
        "monitor:prune",
    ] {
        let found = tasks.iter().find(|(line, _, _)| line.ends_with(command));
        let Some((_, expression, on_one_runner)) = found else {
            panic!("{command} isn't scheduled: {tasks:?}");
        };
        assert!(expression.ends_with(" * * *"), "{command} runs at {expression}");
        assert!(on_one_runner, "{command} runs on every runner");
    }

    Ok(())
}
