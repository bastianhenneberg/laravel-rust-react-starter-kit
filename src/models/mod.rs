#[cfg(feature = "notes")]
mod note;
#[cfg(feature = "mcp")]
mod service_account;
mod user;

#[cfg(feature = "notes")]
pub use note::{Note, NoteFactory};

#[cfg(feature = "mcp")]
pub use service_account::{
    SERVICE_ACCOUNT, SERVICE_ACCOUNT_TABLES, ServiceAccount, ServiceAccountFactory, ServiceAccountPolicy,
};
pub use user::{
    AccountState, Appearance, StoredLocale, User, UserFactory, UserPolicy, hidden_from, offered_locales,
    sees_super_admins,
};
