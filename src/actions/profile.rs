use laravel::model::update;
use laravel::validation::{Field, RuleError, ValidationRule};

use crate::models::{Appearance, StoredLocale, User};
use crate::support::printable::Printable;

/// The name and address as the profile page and the MCP tool `profile_update` submit them.
#[laravel::input]
#[validate(authenticated)]
#[derive(Debug)]
pub struct ChangedProfile {
    #[validate(required, max_length(255), Printable)]
    pub name: String,
    // Whether another account has the address, the action tells only once the password proved who asks...
    #[transform(lowercase)]
    #[validate(required, email, max_length(255), Printable)]
    pub email: String,
}

#[laravel::input]
#[validate(authenticated)]
#[derive(Debug)]
pub struct ChosenLocale {
    // Left empty, the browser decides...
    #[validate(Offered)]
    pub locale: Option<String>,
}

/// A locale the application offers: one of the folders under `lang/`, or what the settings narrow them to.
#[derive(Debug)]
pub struct Offered;

impl ValidationRule for Offered {
    fn validate(&self, field: &Field<'_>) -> impl Future<Output = Result<(), RuleError>> {
        std::future::ready(match field.value.and_then(|value| value.as_str()) {
            Some(tag) if !tag.is_empty() && StoredLocale::offered(tag).is_none() => {
                Err(field.reject("The selected :attribute is invalid."))
            }
            _ => Ok(()),
        })
    }
}

#[laravel::input]
#[validate(authenticated)]
#[derive(Debug)]
pub struct ChosenAppearance {
    pub appearance: Appearance,
}

/// Changes only the name: the address has its own way, through [`email_change::request`](super::email_change::request).
pub async fn rename(mut user: User, name: &str) -> laravel::Result<User> {
    update!(user { name: name }).await?;

    Ok(user)
}

/// The language `user` reads the app in, as `ChosenLocale` checked it; left empty, their browser decides.
pub async fn change_locale(mut user: User, chosen: Option<&str>) -> laravel::Result<User> {
    let locale = chosen.and_then(StoredLocale::offered);
    update!(user { locale }).await?;

    Ok(user)
}

pub async fn change_appearance(mut user: User, appearance: Appearance) -> laravel::Result<User> {
    update!(user { appearance }).await?;

    Ok(user)
}

/// Remembers the language `user`'s browser asks for, for mail while they chose none; `None` when the app doesn't
/// offer it, so their mail speaks the default.
pub async fn remember_mail_locale(user: &User, mail_locale: Option<StoredLocale>) -> laravel::Result<()> {
    if user.mail_locale != mail_locale {
        update!(User::query().filter(User::id.eq(user.id)) { mail_locale }).await?;
    }

    Ok(())
}
