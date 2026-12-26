//! A module of the tests' own, in a build with `testing` only: what every module goes through, its switch, menu,
//! landing page and right, is tested on it, whichever modules a build brings.

use laravel::auth::Authenticate;
use laravel::container::Registrar;
use laravel::feature::flag;
use laravel::foundation::ServiceProvider;
use laravel::inertia::{self, Page};
use laravel::prelude::*;
use laravel_rust_permissions::{Permission, PermissionGroup};
use laravel_rust_support::text;

use super::{Module, NavIcon, NavItem};
use crate::http::middleware::{OnlyWith, ensure_enabled, remember};

pub const USE_FIXTURE: Permission = Permission::new("fixture.use", text!("Use the test module"));

pub const MODULE: Module = Module {
    name: "fixture",
    title: text!("Test module"),
    icon: NavIcon::ToggleRight,
    navigation,
    permission: Some(USE_FIXTURE),
    permission_group: Some(PermissionGroup::new(text!("Test module"), &[USE_FIXTURE])),
    provider: |providers| {
        providers.add(Provider);
    },
};

#[flag(name = "module.fixture")]
fn enabled() -> bool {
    false
}

#[derive(Debug)]
pub struct Provider;

impl ServiceProvider for Provider {
    fn register(&self, app: &mut Registrar) {
        app.routing().web(|route| {
            route
                .prefix(&MODULE.home())
                .middleware(Authenticate)
                .middleware(ensure_enabled(&MODULE))
                .middleware(OnlyWith(USE_FIXTURE))
                .middleware(remember(&MODULE))
                .group(|route| {
                    route.get("/", index);
                });
        });
    }
}

fn navigation() -> laravel::Result<Vec<NavItem>> {
    Ok(vec![NavItem::new(
        text!("Test module"),
        route!(index)?,
        NavIcon::ToggleRight,
    )])
}

// A page by name rather than a `Page` struct, which wayfinder would write into the frontend of every build: the
// frontend has no page for it, and the tests read only which one was asked for.
pub async fn index() -> Page {
    inertia::render("fixture/Index", ())
}
