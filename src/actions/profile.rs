use std::future::ready;

use laravel::db;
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
    // Whether another account has the address, the action tells only once the password proved who asks.
    #[transform(lowercase)]
    #[validate(required, email, max_length(255), Printable)]
    pub email: String,
}

#[laravel::input]
#[validate(authenticated)]
#[derive(Debug)]
pub struct ChosenLocale {
    // Left empty, the browser decides.
    #[validate(Offered)]
    pub locale: Option<String>,
}

/// A locale the application offers: one of the folders under `lang/`, or what the settings narrow them to.
#[derive(Debug)]
pub struct Offered;

impl ValidationRule for Offered {
    fn validate(&self, field: &Field<'_>) -> impl Future<Output = Result<(), RuleError>> {
        let offered = match field.value.and_then(|value| value.as_str()) {
            Some(tag) if !tag.is_empty() => StoredLocale::offered(tag).map(|locale| locale.is_some()),
            _ => Ok(true),
        };

        ready(match offered {
            Ok(true) => Ok(()),
            Ok(false) => Err(field.reject("The selected :attribute is invalid.")),
            Err(error) => Err(error.into()),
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
    db::transaction(async |_| update!(user { name: name }).await).await?;

    Ok(user)
}

/// The language `user` reads the app in, as `ChosenLocale` checked it; left empty, their browser decides.
pub async fn change_locale(mut user: User, chosen: Option<&str>) -> laravel::Result<User> {
    let locale = chosen.map(StoredLocale::offered).transpose()?.flatten();
    db::transaction(async |_| update!(user { locale }).await).await?;

    Ok(user)
}

pub async fn change_appearance(mut user: User, appearance: Appearance) -> laravel::Result<User> {
    db::transaction(async |_| update!(user { appearance }).await).await?;

    Ok(user)
}
