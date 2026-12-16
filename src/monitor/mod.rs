//! Who looks at the monitor and gets its mails: the super administrators, as the rest of the super-admin area.
//!
//! Through MCP, the person behind a token; a service account finds nothing, as resolving a group names a person.

use laravel::db;
use laravel::mail::Address;
use laravel_rust_localization::{in_locale_of, trans_choice, trans_with};
#[cfg(feature = "mcp")]
use laravel_rust_monitor::mcp::MonitorHolder;
use laravel_rust_monitor::{MonitorServiceProvider, MonitorText, MonitorViewer};

use crate::actions::super_admin;
use crate::audit;
#[cfg(feature = "mcp")]
use crate::mcp::Actor;
use crate::models::User;

/// The monitor, without the developer tools' own requests: their bar asks for its traces with every page, which are no
/// page of the application and would crowd the slowest pages.
#[must_use]
pub fn provider() -> MonitorServiceProvider<User> {
    MonitorServiceProvider::new().ignore_route("/_devtools-routes/*")
}

/// Switches the monitor's recording on or off for every server of the installation, and writes the change to the audit
/// log in the same transaction.
pub async fn switch_recording(recording: bool) -> laravel::Result<()> {
    db::transaction(async |_| {
        let was = laravel_rust_monitor::is_active().await?;
        // The entry first: switching also switches this process's recorder, which no rollback takes back. The
        // monitor package stores its switch as `monitor`.
        if was != recording {
            audit::setting_changed(
                audit::MONITORING_SWITCHED,
                "monitor",
                "app.super_admin.monitoring.section",
                "active",
                was,
                recording,
            )
            .await?;
        }
        if recording {
            laravel_rust_monitor::activate().await
        } else {
            laravel_rust_monitor::deactivate().await
        }
    })
    .await
}

impl MonitorViewer for User {
    fn may_monitor(&self) -> impl Future<Output = laravel::Result<bool>> + Send {
        std::future::ready(Ok(self.is_super_admin && self.is_active))
    }

    async fn monitor_recipients() -> laravel::Result<Vec<Self>> {
        super_admin::active().await
    }

    fn mail_address(&self) -> Address {
        Address::from(self)
    }

    async fn with_locale<T>(&self, work: impl Future<Output = T> + Send) -> T {
        in_locale_of(self, work).await
    }

    fn translate(&self, text: MonitorText) -> String {
        translate(&text)
    }
}

#[cfg(feature = "mcp")]
impl MonitorHolder for Actor {
    type Viewer = User;

    fn monitor_viewer(&self) -> Option<&User> {
        match self {
            Actor::User(user) => Some(user),
            Actor::Service(_) => None,
        }
    }

    fn describe(&self, text: MonitorText) -> String {
        translate(&text)
    }
}

fn translate(text: &MonitorText) -> String {
    let replacements = text.replacements();
    match text.count() {
        Some(count) => trans_choice(text.key(), count, replacements),
        None => trans_with(text.key(), replacements),
    }
}
