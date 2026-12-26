use laravel::prelude::*;
use laravel_rust_support::text;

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
        text!("Monitor switched on.")
    } else {
        text!("Monitor switched off.")
    })
    .flash()?;

    Ok(redirect!(modules::index))
}
