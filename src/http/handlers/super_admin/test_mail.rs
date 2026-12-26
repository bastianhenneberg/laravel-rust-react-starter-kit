use laravel::prelude::*;
use laravel_rust_support::text;

use crate::actions::test_mail::{self, Sent};
use crate::http::flash::Flash;
use crate::http::toast::Toast;
use crate::models::User;

pub async fn store(user: Authenticated<User>) -> laravel::Result<Redirect> {
    match test_mail::send(&user).await? {
        Sent::Delivered => Toast::success(text!("Test email sent. Check your inbox.")).flash()?,
        Sent::Failed(error) => {
            Toast::error(text!("The test email didn't go out.")).flash()?;
            Flash::MailError(error).flash()?;
        }
        Sent::Wait(seconds) => Toast::error(text!("Too many test emails. Please try again in :seconds s."))
            .replacing("seconds", seconds)
            .flash()?,
    }

    Ok(Redirect::back())
}
