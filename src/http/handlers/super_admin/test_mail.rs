use laravel::auth::Authenticated;
use laravel::prelude::*;

use crate::actions::test_mail::{self, Sent};
use crate::http::flash::Flash;
use crate::http::toast::Toast;
use crate::models::User;

pub async fn store(user: Authenticated<User>) -> laravel::Result<Redirect> {
    match test_mail::send(&user).await? {
        Sent::Delivered => Toast::success("auth.test_mail.sent").flash()?,
        Sent::Failed(error) => {
            Toast::error("auth.test_mail.failed").flash()?;
            Flash::MailError(error).flash()?;
        }
        Sent::Wait(seconds) => Toast::error("auth.test_mail.throttled")
            .replacing("seconds", seconds)
            .flash()?,
    }

    Ok(Redirect::back())
}
