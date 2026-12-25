pub mod actions;
pub mod administration;
mod app;
pub mod audit;
pub mod avatar;
pub mod config;
mod console;
pub mod features;
pub mod http;
pub mod installation;
pub mod listeners;
pub mod mail;
#[cfg(feature = "mcp")]
pub mod mcp;
pub mod models;
pub mod modules;
#[cfg(feature = "monitor")]
pub mod monitor;
pub mod permissions;
pub mod routes;
#[path = "../database/seeders/mod.rs"]
pub mod seeders;
pub mod support;
#[cfg(feature = "tenancy")]
pub mod tenancy;
#[cfg(feature = "testing")]
pub mod testing;
pub mod text;

pub use app::{SERVER_TEXTS, TOKEN_PREFIX, configure, create};
