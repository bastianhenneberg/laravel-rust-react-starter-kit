pub mod current_password;
pub mod email_change;
pub mod first_password;
#[cfg(feature = "mcp")]
pub mod mcp;
#[cfg(feature = "notes")]
pub mod notes;
pub mod profile;
#[cfg(feature = "mcp")]
pub mod roles;
#[cfg(feature = "mcp")]
pub mod service_accounts;
pub mod super_admin;
pub mod test_mail;
pub mod through;
pub mod users;

/// How often deleting a person or a service account, or switching a person off, runs when it meets a deadlock.
///
/// It takes the holder's tokens and OAuth clients along, which exchanging a code or removing a client may hold in
/// another order.
pub const ENDING_ATTEMPTS: u32 = 3;
