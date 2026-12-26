//! The example module: a team's notes, with the pieces every module has, all of them behind the Cargo feature `notes`.
//!
//! Its pages, its switch and its table's migration live here, its record in `models`, what it does in `actions::notes`,
//! its MCP tools in `mcp::notes`, its right in `permissions`, its texts in `lang/` and `lang-server/notes`.

use laravel::auth::Authenticate;
use laravel::container::Registrar;
use laravel::feature::flag;
use laravel::foundation::ServiceProvider;
use laravel::prelude::*;
use laravel::routing::{Action, resource};
use laravel_rust_support::text;

use super::{Module, NavIcon, NavItem};
use crate::http::middleware::{OnlyWith, ensure_enabled, remember};
use crate::permissions::{MANAGE_NOTES, NOTES};

pub mod handlers;

pub const MODULE: Module = Module {
    name: "notes",
    title: text!("Notes"),
    icon: NavIcon::NotebookPen,
    navigation,
    permission: Some(MANAGE_NOTES),
    permission_group: Some(NOTES),
    provider: |providers| {
        providers.add(Provider);
    },
};

#[flag(name = "module.notes")]
fn enabled() -> bool {
    true
}

// Its table comes with the module: a build without it creates none and leaves an existing one alone.
laravel::db::migrations!(fn migrations = "database/migrations/notes");

#[derive(Debug)]
pub struct Provider;

impl ServiceProvider for Provider {
    fn register(&self, app: &mut Registrar) {
        app.migrations().add(migrations());
        // The resource's routes start with `/notes`, the module's home.
        app.routing().web(|route| {
            route
                .middleware(Authenticate)
                .middleware(ensure_enabled(&MODULE))
                .middleware(OnlyWith(MANAGE_NOTES))
                .middleware(remember(&MODULE))
                .group(|route| {
                    resource!(handlers::notes).except([Action::Show]);
                });
        });
    }
}

fn navigation() -> laravel::Result<Vec<NavItem>> {
    Ok(vec![NavItem::new(
        text!("Notes"),
        route!(handlers::notes::index)?,
        NavIcon::NotebookPen,
    )])
}
