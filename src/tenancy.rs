//! A build with tenants (`--features tenancy`): each tenant runs this application at its own hosts, in a database of
//! its own, while the application's own host is the operator's.
//!
//! The operator's console is the super admins' alone, in the browser and through MCP: looking after the tenants is the
//! work of whoever runs the installation, not a right a role hands out. What the console changes is written to the
//! central audit log; a module it switches for a tenant goes into the tenant's own flags, without an entry in the
//! tenant's log, whose accounts aren't the operator's.

use laravel::feature;
use laravel_rust_audit::{Action, Subject, audit};
use laravel_rust_localization::trans;
#[cfg(feature = "mcp")]
use laravel_rust_multi_tenant::mcp::TenantHolder;
use laravel_rust_multi_tenant::{TenancyServiceProvider, TenantAction, TenantChange, TenantOperator, TenantSetting};

#[cfg(feature = "mcp")]
use crate::mcp::Actor;
use crate::models::User;
use crate::modules::{self, Module};

/// What a new tenant's process runs after its migrations: it makes the first administrator.
pub const SETUP_COMMAND: &str = "tenant:setup";

/// What the console does, for the audit log to name.
pub fn actions() -> [Action; TenantAction::ALL.len()] {
    TenantAction::ALL.map(|action| Action::new(action.name()))
}

/// The package's provider, registered before every provider that reads the database when it boots.
pub fn provider() -> TenancyServiceProvider {
    let provider = TenancyServiceProvider::new().setup_command(SETUP_COMMAND);
    #[cfg(feature = "testing")]
    if let Some(program) = crate::testing::tenant_program() {
        return provider.program(program);
    }

    provider
}

impl TenantOperator for User {
    fn may_operate_tenants(&self) -> impl Future<Output = laravel::Result<bool>> + Send {
        std::future::ready(Ok(self.is_super_admin && self.is_active))
    }

    async fn noted(&self, change: TenantChange) -> laravel::Result<()> {
        audit(Action::new(change.action.name()))
            .on(Subject::named("tenant", change.tenant_id.to_string()).labeled(change.name))
            .changed(&change.field, change.old, change.new)
            .await
    }

    /// Each module, switched on or off for the tenant alone.
    async fn tenant_settings(&self) -> laravel::Result<Vec<TenantSetting>> {
        let mut settings = Vec::new();
        for module in modules::ALL {
            settings.push(TenantSetting::switch(
                module.name,
                trans(module.title),
                module.is_enabled().await?,
            ));
        }

        Ok(settings)
    }

    async fn change_tenant_setting(&self, name: &str, value: &str) -> laravel::Result<bool> {
        let (Some(module), Some(on)) = (Module::named(name), switched(value)) else {
            return Ok(false);
        };
        let flag = module.switch_flag()?;
        if on {
            feature::activate(flag).await?;
        } else {
            feature::deactivate(flag).await?;
        }

        Ok(true)
    }
}

/// The value of a switch, as [`TenantSetting::switch`] offers it.
fn switched(value: &str) -> Option<bool> {
    match value {
        "on" => Some(true),
        "off" => Some(false),
        _ => None,
    }
}

/// The console's tools are a super admin's, never a service account's.
#[cfg(feature = "mcp")]
impl TenantHolder for Actor {
    type Operator = User;

    fn tenant_operator(&self) -> Option<&User> {
        match self {
            Actor::User(user) => Some(user),
            Actor::Service(_) => None,
        }
    }

    fn describe(&self, tool: &'static str, english: &'static str) -> String {
        let key = format!("tenants.mcp.{tool}");
        match trans(&key) {
            missing if missing == key => english.to_owned(),
            translated => translated,
        }
    }
}
