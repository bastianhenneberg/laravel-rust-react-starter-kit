use laravel::http::UploadedFile;
use laravel::lang;
use laravel::prelude::*;
use laravel::rate_limit::Limit;
use laravel::validation::invalid;
use laravel_rust_support::text;

use crate::avatar;
use crate::http::toast::Toast;
use crate::models::User;
use crate::support::throttle;

/// People pick a new picture now and then, and drawing one takes a moment and some memory.
const UPLOADS_PER_ACCOUNT: Limit = Limit::per_minute(5);

#[laravel::input]
#[validate(authenticated)]
#[derive(Debug)]
pub struct NewAvatar {
    #[validate(required, mimes("jpg", "png", "webp"), max_kilobytes(5120))]
    avatar: UploadedFile,
}

pub async fn store(
    Authenticated(mut user): Authenticated<User>,
    Valid(input): Valid<NewAvatar>,
) -> laravel::Result<Redirect> {
    // Counted once the body is read, not in a middleware before: a browser still sending the file when the answer
    // comes reports a broken connection instead of the message.
    if let Some(seconds) = throttle::attempt(&format!("avatar-uploads:{}", user.id), UPLOADS_PER_ACCOUNT).await? {
        Toast::error(text!(
            "Too many pictures in a short time. Please try again in :seconds s."
        ))
        .replacing("seconds", seconds)
        .flash()?;

        return Ok(Redirect::back());
    }

    let Some(picture) = avatar::render(input.avatar.bytes().await?).await? else {
        invalid!(avatar => lang::get!("The picture can't be read. Please choose another one."));
    };

    avatar::replace(&mut user, picture).await?;

    Toast::success(text!("Profile picture saved.")).flash()?;

    Ok(Redirect::back())
}

pub async fn destroy(Authenticated(mut user): Authenticated<User>) -> laravel::Result<Redirect> {
    avatar::remove(&mut user).await?;

    Toast::success(text!("Profile picture removed.")).flash()?;

    Ok(Redirect::back())
}
