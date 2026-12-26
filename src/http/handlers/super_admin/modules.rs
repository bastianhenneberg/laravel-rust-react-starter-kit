use laravel::inertia;
use laravel::lang;
use laravel::prelude::*;
use laravel_rust_support::text;
use laravel_rust_wayfinder::Page;
use serde::Serialize;
use ts_rs::TS;

use super::devtools;
#[cfg(feature = "monitor")]
use super::monitoring;
use crate::features::Devtools;
use crate::http::toast::Toast;
use crate::installation::is_central;
#[cfg(feature = "monitor")]
use crate::models::User;
use crate::modules::{self, Module, NavIcon};

#[laravel::input]
#[validate(authenticated)]
#[derive(Debug)]
pub struct Switch {
    enabled: bool,
}

/// The modules the installation has, each with its switch.
#[derive(Page)]
#[page("super-admin/Modules")]
struct Index {
    modules: Vec<ListedModule>,
    /// Only a build with the developer tools has their switch, at the application's own hosts.
    devtools: Option<Switched>,
    /// Only a build with the monitor has its switch, at the application's own hosts.
    #[page(omit_if_none)]
    monitoring: Option<Monitoring>,
}

#[derive(Serialize, TS)]
struct ListedModule {
    name: &'static str,
    title: String,
    icon: NavIcon,
    enabled: bool,
    href: String,
}

/// The monitor's switch: whether every server records errors and times.
#[derive(Serialize, TS)]
struct Monitoring {
    recording: bool,
    href: String,
    /// The monitor's pages, there only while it records.
    monitor: Option<String>,
}

/// The developer tools' switch, where they run.
#[derive(Serialize, TS)]
struct Switched {
    shown: bool,
    href: String,
}

pub async fn index() -> laravel::Result<inertia::Page> {
    let mut listed = Vec::new();

    for module in modules::ALL {
        listed.push(ListedModule {
            name: module.name,
            title: lang::get!(module.title.english()),
            icon: module.icon,
            enabled: module.is_enabled().await?,
            href: route!(update, module)?,
        });
    }

    let central = is_central().await?;
    let devtools = if central && Devtools::is_available() {
        Some(Switched {
            shown: Devtools::shown().await?,
            href: route!(devtools::update)?,
        })
    } else {
        None
    };

    #[cfg(feature = "monitor")]
    let monitoring = if central {
        Some(Monitoring::current().await?)
    } else {
        None
    };
    #[cfg(not(feature = "monitor"))]
    let monitoring = None;

    Ok(Index {
        modules: listed,
        devtools,
        monitoring,
    }
    .render())
}

#[cfg(feature = "monitor")]
impl Monitoring {
    async fn current() -> laravel::Result<Self> {
        let recording = laravel_rust_monitor::is_active().await?;

        Ok(Self {
            recording,
            href: route!(monitoring::update)?,
            monitor: recording
                .then(|| route!(laravel_rust_monitor::http::overview::<User>))
                .transpose()?,
        })
    }
}

pub async fn update(Params(module): Params<&'static Module>, Valid(input): Valid<Switch>) -> laravel::Result<Redirect> {
    module.switch(input.enabled).await?;

    Toast::success(if input.enabled {
        text!("Module switched on.")
    } else {
        text!("Module switched off.")
    })
    .flash()?;

    Ok(redirect!(index))
}
