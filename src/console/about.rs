use laravel::console::{Console, command};
use laravel::lang;

/// The commit a release was built from, which `deploy/build-release.sh` hands to cargo: cargo builds anew when it
/// changes, so it can't differ from the release's `REVISION` file.
const REVISION: Option<&str> = option_env!("APP_REVISION");

/// Show the application, the commit its release was built from and the version of Laravel for Rust.
#[command("about")]
async fn about(console: &mut Console) -> laravel::Result<u8> {
    let config = laravel::config();
    console.line(lang::get!("Application: :name", name = config.app.name.as_str()));
    console.line(match REVISION {
        Some(revision) => lang::get!("Revision: :revision", revision = revision),
        None => lang::get!("Revision: not a release build"),
    });
    console.line(lang::get!("Laravel for Rust: :version", version = laravel::VERSION));

    Ok(0)
}
