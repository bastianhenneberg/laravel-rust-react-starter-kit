use laravel::http::UploadedFile;
use laravel::prelude::*;
use laravel::validation::invalid;
use laravel_rust_localization::trans;

use crate::avatar;
use crate::http::toast::Toast;
use crate::models::User;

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
    let Some(picture) = avatar::render(input.avatar.bytes().await?).await? else {
        invalid!(avatar => trans("validation.avatar_unreadable"));
    };

    avatar::replace(&mut user, picture).await?;

    Toast::success("app.profile.avatar_saved").flash()?;

    Ok(Redirect::back())
}

pub async fn destroy(Authenticated(mut user): Authenticated<User>) -> laravel::Result<Redirect> {
    avatar::remove(&mut user).await?;

    Toast::success("app.profile.avatar_removed").flash()?;

    Ok(Redirect::back())
}
