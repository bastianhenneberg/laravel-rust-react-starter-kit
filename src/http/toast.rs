use laravel::inertia;
use laravel::prelude::*;
use serde::Serialize;
use serde_json::{Map, Value, json};

/// Where Inertia keeps the next page's flash data in the session: `inertia::session::key::FLASH` of the
/// `inertia-laravel-rust` crate, which `laravel` doesn't re-export.
///
/// The documented way for an early redirect, `Redirect::with` and a shared prop, would put the toast into the page's
/// props, where the back button shows it again; a framework update that renames the key fails every test that reads a
/// toast through `testing::flashed`.
pub const INERTIA_FLASH: &str = "inertia.flash_data";

/// What a change answers with: the page's `flash.toast`, shown by the toaster that wraps every page.
///
/// The message is a translation key, translated with the page it arrives on, so a message about a change of language
/// already speaks the new one.
#[derive(Debug, Serialize)]
pub struct Toast {
    #[serde(rename = "type")]
    kind: Kind,
    message: &'static str,
    #[serde(skip_serializing_if = "Map::is_empty")]
    replace: Map<String, Value>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "lowercase")]
enum Kind {
    Success,
    Info,
    Error,
}

impl Toast {
    pub fn success(message: &'static str) -> Self {
        Self::new(Kind::Success, message)
    }

    pub fn info(message: &'static str) -> Self {
        Self::new(Kind::Info, message)
    }

    pub fn error(message: &'static str) -> Self {
        Self::new(Kind::Error, message)
    }

    fn new(kind: Kind, message: &'static str) -> Self {
        Self {
            kind,
            message,
            replace: Map::new(),
        }
    }

    /// Fill a `:name` placeholder of the message, which the page translates.
    #[must_use]
    pub fn replacing(mut self, name: &str, value: impl Into<Value>) -> Self {
        self.replace.insert(name.to_owned(), value.into());
        self
    }

    /// Shows the toast on the page this request renders or redirects to.
    pub fn flash(self) -> laravel::Result<()> {
        inertia::flash("toast", self)
    }

    /// For a redirect answered before Inertia's middleware runs, such as a failed CSRF check, where
    /// [`flash`](Self::flash) has no page to flash to.
    pub fn with(self, redirect: Redirect) -> Redirect {
        redirect.with(INERTIA_FLASH, json!({ "toast": self }))
    }
}
