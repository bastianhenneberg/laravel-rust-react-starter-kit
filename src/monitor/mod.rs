//! Who looks at the monitor and gets its mails: the super administrators, as the rest of the super-admin area.
//!
//! Through MCP, the person behind a token; a service account finds nothing, as resolving a group names a person.

use laravel::mail::Address;
use laravel_rust_localization::PrefersLocale;
use laravel_rust_monitor::MonitorViewer;
#[cfg(feature = "mcp")]
use laravel_rust_monitor::mcp::MonitorHolder;
use laravel_rust_support::text;

use crate::actions::super_admin;
use crate::audit;
use crate::features;
#[cfg(feature = "mcp")]
use crate::mcp::Actor;
use crate::models::User;

/// Switches the monitor's recording on or off for every server of the installation, and writes the change to the audit
/// log in the same transaction.
pub async fn switch_recording(recording: bool) -> laravel::Result<()> {
    // The name the package stores its switch under.
    let name = "monitor";
    features::switch(
        name,
        laravel_rust_monitor::is_active().await?,
        recording,
        async |was| {
            audit::setting_changed(
                audit::MONITORING_SWITCHED,
                name,
                text!("Monitor"),
                "active",
                was,
                recording,
            )
            .await
        },
        async || {
            if recording {
                laravel_rust_monitor::activate().await
            } else {
                laravel_rust_monitor::deactivate().await
            }
        },
    )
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
        let address = Address::from(self);
        match self.preferred_locale() {
            Some(locale) => address.with_locale(locale.tag()),
            None => address,
        }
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
}
