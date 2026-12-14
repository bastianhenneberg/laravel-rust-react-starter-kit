use laravel::prelude::*;

use super::modules;
use crate::http::toast::Toast;
use crate::monitor;

#[laravel::input]
#[validate(authenticated)]
#[derive(Debug)]
pub struct Recording {
    recording: bool,
}

/// Switches the monitor's recording on or off for every server of the installation.
pub async fn update(Valid(input): Valid<Recording>) -> laravel::Result<Redirect> {
    monitor::switch_recording(input.recording).await?;

    Toast::success(if input.recording {
        "app.super_admin.monitoring.on"
    } else {
        "app.super_admin.monitoring.off"
    })
    .flash()?;

    Ok(redirect!(modules::index))
}
