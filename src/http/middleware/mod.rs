mod built_assets;
mod central;
mod features;
mod handle_inertia_requests;
mod locale;
mod modules;
mod permission;
mod super_admin;
mod unknown_addresses;

pub use built_assets::cache_built_assets;
pub use central::central_only;
#[cfg(feature = "mcp")]
pub use central::{mcp_without_oauth_at_tenants, oauth_only_central};
pub use features::LoadFeaturesFirst;
pub use handle_inertia_requests::HandleInertiaRequests;
pub use locale::{offered_to_browser, user_locale};
pub use modules::{ensure_enabled, remember};
pub use permission::OnlyWith;
pub use super_admin::ensure_super_admin;
pub use unknown_addresses::{find_no_page_in_the_visitors_language, refusals_in_the_visitors_language};
