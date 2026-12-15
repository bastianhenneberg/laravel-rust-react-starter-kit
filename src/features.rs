//! What the super admin switches for the whole installation, kept in the feature store.

use laravel::config::mail::MailerConfig;
use laravel::db;
use laravel::feature::{self, Feature, flag};
use laravel::http::Request;
use laravel::prelude::Enum;
use laravel::time::Timestamp;
use laravel_rust_devtools::{DevtoolsGate, DevtoolsServiceProvider};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::audit;
use crate::installation::is_central;
use crate::models::User;

/// Whether this installation can send email: a real mailer, and a test email that went through it
/// with the sender it uses now. Changing either in `.env` asks for a new test.
#[laravel_rust_wayfinder::typescript]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum MailStatus {
    Missing,
    Untested,
    Working { tested_at: Timestamp },
}

#[derive(Clone, Serialize, Deserialize)]
struct Test {
    mailer: String,
    from: String,
    at: Timestamp,
}

impl MailStatus {
    pub async fn current() -> laravel::Result<Self> {
        let config = &laravel::config().mail;

        if matches!(config.mailers.get(&config.default), None | Some(MailerConfig::Log)) {
            return Ok(Self::Missing);
        }

        Ok(match feature::value(tested).await? {
            Some(test) if test.mailer == config.default && test.from == config.from.email() => {
                Self::Working { tested_at: test.at }
            }
            _ => Self::Untested,
        })
    }

    pub fn is_working(&self) -> bool {
        matches!(self, Self::Working { .. })
    }

    pub async fn passed_test() -> laravel::Result<()> {
        let config = &laravel::config().mail;

        feature::activate_with(
            tested,
            Test {
                mailer: config.default.clone(),
                from: config.from.email().to_owned(),
                at: laravel::now().timestamp(),
            },
        )
        .await
    }

    pub async fn failed_test() -> laravel::Result<()> {
        feature::deactivate(tested).await
    }
}

#[flag(name = "mail_tested")]
fn tested() -> Option<Test> {
    None
}

/// The color scheme of the whole installation, each a shadcn preset in `resources/css/themes/`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Enum, TS)]
#[serde(rename_all = "snake_case")]
pub enum Theme {
    #[default]
    Standard,
    Blue,
    Warm,
}

impl Theme {
    pub const ALL: [Theme; 3] = [Theme::Standard, Theme::Blue, Theme::Warm];

    /// The key of its name in words, as the theme page and the audit log show it.
    pub const fn label(self) -> &'static str {
        match self {
            Theme::Standard => "app.super_admin.theme.standard",
            Theme::Blue => "app.super_admin.theme.blue",
            Theme::Warm => "app.super_admin.theme.warm",
        }
    }

    pub async fn current() -> laravel::Result<Self> {
        Ok(feature::value(chosen).await?.unwrap_or_default())
    }

    /// Makes this the installation's color scheme, and writes the change to the audit log in the same transaction.
    pub async fn choose(self) -> laravel::Result<()> {
        db::transaction(async |_| {
            let was = Self::current().await?;
            feature::activate_with(chosen, self).await?;
            if was != self {
                audit::setting_changed(
                    audit::THEME_CHOSEN,
                    <chosen as Feature>::NAME,
                    "app.super_admin.theme.title",
                    "theme",
                    was,
                    self,
                )
                .await?;
            }
            Ok(())
        })
        .await
    }
}

#[flag(name = "theme")]
#[expect(
    clippy::unnecessary_wraps,
    reason = "a flag with a value is `Some(value)`, `None` would mean off"
)]
fn chosen() -> Option<Theme> {
    Some(Theme::Standard)
}

/// Whether the developer tools are on, the package's one switch.
///
/// On, the super admins see the toolbar on each page and its panel wherever their browser is, without a key; off, they
/// are gone for everyone, on the application's machine too.
///
/// Only where the developer tools run, which their package decides.
#[derive(Debug)]
pub struct Devtools;

impl Devtools {
    /// Whether the developer tools run here, and with them the switch, in the browser and by MCP.
    pub fn is_available() -> bool {
        DevtoolsServiceProvider::runs_with(&laravel::config())
    }

    pub async fn shown() -> laravel::Result<bool> {
        laravel_rust_devtools::is_active().await
    }

    /// Switches the developer tools on or off, and writes the change to the audit log in the same transaction.
    pub async fn show(shown: bool) -> laravel::Result<()> {
        db::transaction(async |_| {
            let was = Self::shown().await?;
            if shown {
                laravel_rust_devtools::activate().await?;
            } else {
                laravel_rust_devtools::deactivate().await?;
            }
            if was != shown {
                audit::setting_changed(
                    audit::DEVTOOLS_SWITCHED,
                    "devtools",
                    "app.super_admin.devtools.section",
                    "active",
                    was,
                    shown,
                )
                .await?;
            }
            Ok(())
        })
        .await
    }
}

/// The package asks only while the developer tools are switched on. Their traces are the process's, every tenant's
/// requests among them, so only the operator's super admins see them, at the application's own hosts.
impl DevtoolsGate for Devtools {
    async fn allows(&self, request: &Request) -> laravel::Result<bool> {
        if !is_central().await? {
            return Ok(false);
        }
        let user: Option<User> = request.user().await?;
        Ok(user.is_some_and(|user| user.is_super_admin))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // A new theme stops this match from compiling until it is listed in `ALL` too.
    #[test]
    fn every_theme_is_offered() {
        let offered = |theme| match theme {
            Theme::Standard | Theme::Blue | Theme::Warm => Theme::ALL.contains(&theme),
        };

        assert!([Theme::Standard, Theme::Blue, Theme::Warm].into_iter().all(offered));
    }
}
