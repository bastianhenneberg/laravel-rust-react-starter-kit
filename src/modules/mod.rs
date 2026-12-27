use std::borrow::Cow;
use std::fmt;

use laravel::feature::{self, AnyFlag};
use laravel::foundation::Providers;
use laravel::lang;
use laravel::url::RouteParam;
use laravel_rust_permissions::{HasPermissions, Permission, PermissionGroup};
use laravel_rust_support::Text;
use serde::de::{self, Deserializer};
use serde::{Deserialize, Serialize, Serializer};
use ts_rs::TS;

use crate::features;
use crate::models::User;

#[cfg(feature = "testing")]
pub mod fixture;
#[cfg(feature = "notes")]
pub mod notes;

/// Every module of the app, in the order menus list them. A module is its folder and its line here.
pub static ALL: &[&Module] = &[
    #[cfg(feature = "notes")]
    &notes::MODULE,
    #[cfg(feature = "testing")]
    &fixture::MODULE,
];

pub fn register(providers: &mut Providers) {
    for module in ALL {
        (module.provider)(providers);
    }
}

#[laravel::once]
pub async fn enabled() -> laravel::Result<Vec<&'static Module>> {
    let mut enabled = Vec::new();

    for &module in ALL {
        if module.is_enabled().await? {
            enabled.push(module);
        }
    }

    Ok(enabled)
}

/// The switched-on modules `user` may use, in the order menus list them.
pub async fn open_to(user: &User) -> laravel::Result<Vec<&'static Module>> {
    let mut open = Vec::new();
    for module in enabled().await? {
        if module.is_open_to(user).await? {
            open.push(module);
        }
    }

    Ok(open)
}

// The module used last, as long as it is still open to the user; otherwise the first one that is.
pub async fn landing(user: &User) -> laravel::Result<Option<&'static Module>> {
    let open = open_to(user).await?;
    let last = open.iter().find(|module| user.last_used_module() == Some(**module));

    Ok(last.or(open.first()).copied())
}

/// The pictures a menu entry may have. The frontend maps each to a Lucide icon in `nav-icon.tsx`, and a new one
/// that it doesn't map yet is a type error there instead of an empty dot in the menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "kebab-case")]
pub enum NavIcon {
    Activity,
    Bot,
    Building,
    History,
    KeyRound,
    Mail,
    NotebookPen,
    Palette,
    Plug,
    ScrollText,
    Settings,
    Shield,
    ToggleRight,
    Users,
}

pub struct Module {
    /// The module's name: in its URL, in the stored last visit and in its switch, the flag `module.<name>`. The last
    /// visit stays plain text in the database, so removing or renaming a module only forgets where its users were.
    pub name: &'static str,
    pub title: Text,
    pub icon: NavIcon,
    pub navigation: fn() -> laravel::Result<Vec<NavItem>>,
    /// The right a user needs for the module, which also guards its routes; `None` opens it to everyone signed in.
    pub permission: Option<Permission>,
    /// The permissions the module brings into the role and user forms while it is on.
    pub permission_group: Option<PermissionGroup>,
    /// Adds the module's service provider, with its routes.
    pub provider: fn(&mut Providers),
}

impl PartialEq for Module {
    fn eq(&self, other: &Self) -> bool {
        self.name == other.name
    }
}

impl fmt::Debug for Module {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name)
    }
}

#[derive(Debug, Serialize, TS)]
pub struct ModuleLink {
    pub title: String,
    pub href: String,
    pub icon: NavIcon,
    /// Whether the current page belongs to this module.
    pub active: bool,
}

#[derive(Debug, Serialize, TS)]
pub struct NavItem {
    pub title: String,
    pub href: String,
    pub icon: NavIcon,
}

impl NavItem {
    // Inertia reports the current page as a path, so menu links are paths too and the active item is a plain
    // comparison.
    pub fn new(title: Text, url: String, icon: NavIcon) -> Self {
        let href = match url.split_once("://") {
            Some((_, rest)) => rest
                .find('/')
                .map_or_else(|| "/".to_owned(), |start| rest[start..].to_owned()),
            None => url,
        };

        Self {
            title: lang::get!(title.english()),
            href,
            icon,
        }
    }
}

impl Module {
    /// The module of this name; `None` for one that is gone.
    pub fn named(name: &str) -> Option<&'static Module> {
        ALL.iter().copied().find(|module| module.name == name)
    }

    /// Where the module's pages start, which its provider takes as the prefix of its routes.
    pub fn home(&self) -> String {
        format!("/{}", self.name)
    }

    pub async fn is_enabled(&self) -> laravel::Result<bool> {
        feature::active(self.switch_flag()?).await
    }

    pub async fn is_open_to(&self, user: &User) -> laravel::Result<bool> {
        match &self.permission {
            Some(permission) => user.has_permission(permission).await,
            None => Ok(true),
        }
    }

    /// Switches the module for the whole installation, and writes the change to the audit log in the same
    /// transaction.
    pub async fn switch(&'static self, enabled: bool) -> laravel::Result<()> {
        let flag = self.switch_flag()?;
        features::switch(
            flag.name(),
            self.is_enabled().await?,
            enabled,
            async |_| crate::audit::module_switched(self, enabled).await,
            async || {
                if enabled {
                    feature::activate(self.switch_flag()?).await
                } else {
                    feature::deactivate(self.switch_flag()?).await
                }
            },
        )
        .await
    }

    // Each module defines its flag next to its provider, `#[flag(name = "module.<name>")]`; the test below finds a
    // module without one.
    pub(crate) fn switch_flag(&self) -> laravel::Result<AnyFlag> {
        feature::find(&format!("module.{}", self.name))
            .ok_or_else(|| laravel::Error::msg(format!("the module {} has no flag module.{0}", self.name)))
    }

    pub fn owning(path: &str) -> Option<&'static Module> {
        ALL.iter().copied().find(|module| {
            let home = module.home();

            path == home || path.starts_with(&format!("{home}/"))
        })
    }

    pub fn link(&self, current: Option<&Module>) -> ModuleLink {
        ModuleLink {
            title: lang::get!(self.title.english()),
            href: self.home(),
            icon: self.icon,
            active: current.is_some_and(|current| current == self),
        }
    }
}

impl RouteParam for &Module {
    fn to_route_param(&self) -> String {
        self.name.to_owned()
    }
}

impl Serialize for Module {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.name)
    }
}

// A module in a URL or an MCP call is its name; an unknown one fails as input does, so the page answers 404.
impl<'de> Deserialize<'de> for &'static Module {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let name = Cow::<'de, str>::deserialize(deserializer)?;

        Module::named(&name).ok_or_else(|| de::Error::custom(format!("no module is named {name}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_module_has_its_switch_and_is_found_by_its_name() {
        for &module in ALL {
            assert!(
                module.switch_flag().is_ok(),
                "{module:?} has no flag module.{}",
                module.name
            );
            assert_eq!(Module::named(module.name), Some(module));
        }
        assert_eq!(Module::named("buchhaltung"), None);
    }
}
