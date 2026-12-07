use laravel::inertia;
use laravel::prelude::*;
use laravel_rust_wayfinder::Page;
use serde::Serialize;
use ts_rs::TS;

use crate::features::MailStatus;
use crate::http::handlers::super_admin::test_mail;

/// Whether this installation sends email: resetting a password, registering and every link need it.
#[derive(Page)]
#[page("super-admin/Mail")]
struct Show {
    mail: MailSetup,
    test_mail: String,
}

/// Whether email goes out, and through what.
#[derive(Serialize, TS)]
struct MailSetup {
    state: MailStatus,
    mailer: String,
    from: String,
}

pub async fn show() -> laravel::Result<inertia::Page> {
    let config = laravel::config();

    Ok(Show {
        mail: MailSetup {
            state: MailStatus::current().await?,
            mailer: config.mail.default.clone(),
            from: config.mail.from.email().to_owned(),
        },
        test_mail: route!(test_mail::store)?,
    }
    .render())
}
