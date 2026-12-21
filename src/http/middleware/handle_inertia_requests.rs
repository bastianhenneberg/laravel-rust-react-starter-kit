use laravel::inertia::{self, Props};
use laravel::prelude::*;
use laravel_rust_wayfinder::SharedProps;
use serde::Serialize;
use ts_rs::TS;

use crate::features::Theme;
use crate::http::handlers::{home, profile, super_admin};
use crate::models::{Appearance, User};
use crate::modules::{self, Module, ModuleLink, NavIcon, NavItem};
use crate::{administration, avatar};

#[derive(Debug)]
pub struct HandleInertiaRequests;

/// What every page receives, besides the translations that laravel-rust-localization adds.
#[derive(SharedProps)]
struct Shared {
    /// The app's name, at a tenant's hosts the tenant's, which heads the sidebar.
    name: String,
    theme: Theme,
    auth: SharedAuth,
    links: FrameLinks,
    sidebar_open: bool,
    /// The switched-on modules, for the signed-in only.
    module_links: Vec<ModuleLink>,
    navigation: Vec<NavItem>,
    administration: Option<AdministrationEntry>,
    /// Everyone else must not even learn that this menu exists, so for them it never comes.
    #[page(omit_if_none)]
    super_admin_menu: Option<Vec<NavItem>>,
}

#[derive(Serialize, TS)]
struct SharedAuth {
    user: Option<SignedIn>,
}

/// Only what the frame shows of the signed-in user.
#[derive(Serialize, TS)]
struct SignedIn {
    name: String,
    email: String,
    avatar: Option<String>,
    appearance: Appearance,
}

impl SignedIn {
    fn of(user: User) -> laravel::Result<Self> {
        Ok(Self {
            avatar: user.avatar.as_deref().map(avatar::url).transpose()?,
            name: user.name,
            email: user.email,
            appearance: user.appearance,
        })
    }
}

#[derive(Serialize, TS)]
struct FrameLinks {
    home: String,
    profile: String,
    logout: String,
}

/// The administration's entry in a module's menu.
#[derive(Serialize, TS)]
struct AdministrationEntry {
    #[serde(flatten)]
    link: NavItem,
    active: bool,
}

impl inertia::Middleware for HandleInertiaRequests {
    // A script that asks for data gets no frame: building it reads the visitor's permissions, which the data doesn't
    // need. The root view copes without it. An Inertia visit draws a page, whatever it accepts, so it keeps the frame.
    async fn share(&self, request: &Request) -> laravel::Result<Props> {
        if request.wants_json() && request.header("X-Inertia").is_none() {
            return Ok(Props::default());
        }
        let user: Option<User> = request.user().await?;
        let path = request.path();
        let module = Module::owning(path);
        let administration = match &user {
            Some(user) => administration::navigation(user).await?,
            None => Vec::new(),
        };
        let in_administration = administration.iter().any(|item| path.starts_with(&item.href));
        let entry = administration.first().map(|first| AdministrationEntry {
            link: NavItem::new("app.nav.administration", first.href.clone(), NavIcon::Settings),
            active: in_administration,
        });
        let navigation = match (&user, module) {
            _ if in_administration => administration,
            (Some(_), Some(module)) => (module.navigation)()?,
            (Some(user), None) => match modules::landing(user).await? {
                Some(module) => (module.navigation)()?,
                None => Vec::new(),
            },
            (None, _) => Vec::new(),
        };
        let module_links = match &user {
            Some(user) => modules::open_to(user)
                .await?
                .into_iter()
                .map(|open| open.link(module))
                .collect(),
            None => Vec::new(),
        };
        let is_super_admin = user.as_ref().is_some_and(|user| user.is_super_admin);

        let mut shared = Shared {
            name: frame_name(),
            theme: Theme::current().await?,
            auth: SharedAuth {
                user: user.map(SignedIn::of).transpose()?,
            },
            links: FrameLinks {
                home: route!(home::show)?,
                profile: route!(profile::edit)?,
                logout: laravel::url::route(laravel_rust_authentication::sessions::destroy::<User>, ())?,
            },
            sidebar_open: request.cookie("sidebar_state").as_deref() != Some("false"),
            module_links,
            navigation,
            administration: entry,
            super_admin_menu: if is_super_admin {
                let menu = super_admin_menu()?;
                #[cfg(feature = "tenancy")]
                let menu = with_tenants(menu)?;
                #[cfg(feature = "monitor")]
                let menu = with_monitor(menu).await?;
                Some(menu)
            } else {
                None
            },
        }
        .into_props();

        // `mcp-access` for the label of its write scope, which the consent page of an agent shows.
        shared.extend(laravel_rust_localization::inertia::shared(&[
            "app",
            "auth",
            "permissions",
            #[cfg(feature = "mcp")]
            "mcp-access",
        ]));

        Ok(shared)
    }

    // Pages carry what the back button must not show again after signing out, such as a setup's secret.
    fn configure(&self, config: inertia::Config) -> inertia::Config {
        config.encrypt_history(true)
    }

    fn error_page(&self) -> Option<&str> {
        Some("Error")
    }

    // The tests visit pages as a client without built assets, whether or not `npm run build` left a manifest in the
    // tree: its hash would turn each of their Inertia visits into a 409 that asks for a full reload.
    #[cfg(feature = "testing")]
    fn version(&self) -> Option<String> {
        Some(String::new())
    }
}

fn super_admin_menu() -> laravel::Result<Vec<NavItem>> {
    Ok(vec![
        NavItem::new(
            "app.nav.modules",
            route!(super_admin::modules::index)?,
            NavIcon::ToggleRight,
        ),
        NavItem::new("app.nav.theme", route!(super_admin::theme::edit)?, NavIcon::Palette),
        NavItem::new(
            "app.nav.authentication",
            laravel::url::route(laravel_rust_authentication::settings::edit::<User>, ())?,
            NavIcon::KeyRound,
        ),
        NavItem::new("app.nav.mail", route!(super_admin::mail::show)?, NavIcon::Mail),
        #[cfg(feature = "mcp")]
        NavItem::new(
            "app.nav.mcp",
            route!(laravel_rust_mcp_access::administration::show)?,
            NavIcon::Plug,
        ),
    ])
}

/// The monitor's pages at the end of the menu, while it records, at the application's own hosts.
#[cfg(feature = "monitor")]
async fn with_monitor(mut menu: Vec<NavItem>) -> laravel::Result<Vec<NavItem>> {
    if crate::installation::is_central().await? && laravel_rust_monitor::is_active().await? {
        menu.push(NavItem::new(
            "app.nav.monitor",
            route!(laravel_rust_monitor::http::overview::<User>)?,
            NavIcon::Activity,
        ));
    }

    Ok(menu)
}

/// The tenants' console, at the application's own hosts: a tenant's super admin looks after their tenant only.
#[cfg(feature = "tenancy")]
fn with_tenants(mut menu: Vec<NavItem>) -> laravel::Result<Vec<NavItem>> {
    if laravel_rust_multi_tenant::current().is_none() {
        menu.push(NavItem::new(
            "app.nav.tenants",
            route!(laravel_rust_multi_tenant::http::index::<User>)?,
            NavIcon::Building,
        ));
    }

    Ok(menu)
}

#[cfg(feature = "tenancy")]
fn frame_name() -> String {
    laravel_rust_multi_tenant::current().map_or_else(|| laravel::config().app.name.clone(), |tenant| tenant.name)
}

#[cfg(not(feature = "tenancy"))]
fn frame_name() -> String {
    laravel::config().app.name.clone()
}
