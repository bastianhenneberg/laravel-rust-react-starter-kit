//! A build with tenants (`--features tenancy`): each tenant runs this application at its own hosts, in a database of
//! its own, while the application's own host is the operator's.

use laravel_rust_tenants::TenancyServiceProvider;

/// What a new tenant's process runs after its migrations: it makes the first administrator.
pub const SETUP_COMMAND: &str = "tenant:setup";

/// The package's provider, registered before every provider that reads the database when it boots.
pub fn provider() -> TenancyServiceProvider {
    let provider = TenancyServiceProvider::new().setup_command(SETUP_COMMAND);
    #[cfg(feature = "testing")]
    if let Some(program) = crate::testing::tenant_program() {
        return provider.program(program);
    }

    provider
}
