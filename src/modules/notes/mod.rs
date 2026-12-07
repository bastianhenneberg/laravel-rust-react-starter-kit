//! The example module: a team's notes, with the pieces every module has. Its pages and its switch live here, its
//! record in `models`, what it does in `actions::notes`, its MCP tools in `mcp::notes`, its right in `permissions`.

use laravel::auth::Authenticate;
use laravel::container::Registrar;
use laravel::feature::flag;
use laravel::foundation::ServiceProvider;
use laravel::prelude::*;
use laravel::routing::{Action, resource};
use laravel_rust_permissions::RequirePermission;

use super::{Module, NavIcon, NavItem};
use crate::http::middleware::{ensure_enabled, remember};
use crate::models::User;
use crate::permissions::{MANAGE_NOTES, NOTES};

pub mod handlers;

pub const MODULE: Module = Module {
    name: "notes",
    title: "app.modules.notes",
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

pub struct Provider;

impl ServiceProvider for Provider {
    fn register(&self, app: &mut Registrar) {
        // The resource's routes start with `/notes`, the module's home.
        app.routing().web(|route| {
            route
                .middleware(Authenticate)
                .middleware(ensure_enabled(&MODULE))
                .middleware(RequirePermission::<User>::new(MANAGE_NOTES))
                .middleware(remember(&MODULE))
                .group(|route| {
                    resource!(handlers::notes).except([Action::Show]);
                });
        });
    }
}

fn navigation() -> laravel::Result<Vec<NavItem>> {
    Ok(vec![NavItem::new(
        "app.notes.title",
        route!(handlers::notes::index)?,
        NavIcon::NotebookPen,
    )])
}
