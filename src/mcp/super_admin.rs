//! What the super admin switches for the whole installation.

use laravel::lang;
use laravel::validation::invalid;
use laravel_rust_mcp_access::{
    ARGUMENTS_UNREADABLE, Called, Effect, McpArea, McpRequest, McpSettings, Tool, arguments,
};
use serde_json::{Map, Value, json};

use super::{Actor, Area, object};
use crate::actions::test_mail::{self, Sent};
use laravel_rust_authentication::{LinkLifetime, MagicLink, Methods, TwoFactor};

use crate::features::{Devtools, MailStatus, Theme};
use crate::modules::{self, Module};
#[cfg(feature = "monitor")]
use crate::monitor;

/// A tool of the super admin's area, which a token reaches only when ticked and only while its holder is one.
macro_rules! super_admin_tool {
    ($tool:ident, $name:literal, $description:literal, effect: $effect:ident) => {
        pub struct $tool;

        impl Tool<Actor> for $tool {
            fn name(&self) -> &'static str {
                $name
            }

            fn area(&self) -> Area {
                Area::SuperAdmin
            }

            fn effect(&self) -> Effect {
                Effect::$effect
            }

            fn description(&self, _: &Actor) -> String {
                lang::get!($description)
            }

            fn input_schema(&self) -> Map<String, Value> {
                object($tool::schema())
            }

            fn call<'a>(&'a self, me: &'a Actor, input: Value, _: &'a McpRequest) -> Called<'a> {
                Box::pin($tool::run(me, input))
            }
        }
    };
}

fn no_input() -> Value {
    json!({ "type": "object", "properties": {} })
}

super_admin_tool!(McpSettingsGet, "mcp_settings_get", "mcp.tools.mcp_settings_get", effect: Reads);

impl McpSettingsGet {
    fn schema() -> Value {
        no_input()
    }

    async fn run(_: &Actor, _: Value) -> laravel::Result<Value> {
        let settings = McpSettings::current().await?;
        let areas: Vec<_> = Area::ALL
            .iter()
            .map(|&area| json!({ "name": area.name(), "state": settings.state(area) }))
            .collect();

        Ok(json!({ "enabled": settings.is_enabled(), "areas": areas }))
    }
}

super_admin_tool!(ModulesList, "modules_list", "mcp.tools.modules_list", effect: Reads);

impl ModulesList {
    fn schema() -> Value {
        no_input()
    }

    async fn run(_: &Actor, _: Value) -> laravel::Result<Value> {
        let mut listed = Vec::new();
        for module in modules::ALL {
            listed.push(json!({
                "name": module.name,
                "title": lang::get!(module.title),
                "enabled": module.is_enabled().await?,
            }));
        }

        Ok(json!({ "modules": listed }))
    }
}

#[laravel::input]
struct Switch {
    module: String,
    enabled: bool,
}

super_admin_tool!(ModulesSwitch, "modules_switch", "mcp.tools.modules_switch", effect: Updates);

impl ModulesSwitch {
    fn schema() -> Value {
        let names: Vec<_> = modules::ALL.iter().map(|module| module.name).collect();

        json!({
            "type": "object",
            "properties": {
                "module": { "type": "string", "enum": names },
                "enabled": { "type": "boolean" },
            },
            "required": ["module", "enabled"],
        })
    }

    async fn run(_: &Actor, input: Value) -> laravel::Result<Value> {
        let Switch { module, enabled } = arguments(input).await?;
        // The schema names every module, so only a module removed in the meantime gets here.
        let Some(module) = Module::named(&module) else {
            invalid!(module => lang::get!(ARGUMENTS_UNREADABLE));
        };

        module.switch(enabled).await?;

        Ok(json!({
            "message": lang::get!(if enabled {
                "app.super_admin.modules.enabled"
            } else {
                "app.super_admin.modules.disabled"
            }),
            "module": module,
            "enabled": enabled,
        }))
    }
}

super_admin_tool!(DevtoolsGet, "devtools_get", "mcp.tools.devtools_get", effect: Reads);

impl DevtoolsGet {
    fn schema() -> Value {
        no_input()
    }

    async fn run(_: &Actor, _: Value) -> laravel::Result<Value> {
        Ok(json!({ "shown": Devtools::shown().await? }))
    }
}

#[laravel::input]
struct Shown {
    #[validate(required)]
    shown: Option<bool>,
}

super_admin_tool!(DevtoolsSwitch, "devtools_switch", "mcp.tools.devtools_switch", effect: Updates);

impl DevtoolsSwitch {
    fn schema() -> Value {
        json!({
            "type": "object",
            "properties": { "shown": { "type": "boolean" } },
            "required": ["shown"],
        })
    }

    async fn run(_: &Actor, input: Value) -> laravel::Result<Value> {
        let shown = arguments::<Shown>(input).await?.shown.unwrap_or_default();

        Devtools::show(shown).await?;

        Ok(json!({
            "message": lang::get!(if shown {
                "app.super_admin.devtools.shown"
            } else {
                "app.super_admin.devtools.hidden"
            }),
            "shown": shown,
        }))
    }
}

#[cfg(feature = "monitor")]
super_admin_tool!(MonitoringGet, "monitoring_get", "mcp.tools.monitoring_get", effect: Reads);

#[cfg(feature = "monitor")]
impl MonitoringGet {
    fn schema() -> Value {
        no_input()
    }

    async fn run(_: &Actor, _: Value) -> laravel::Result<Value> {
        Ok(json!({ "recording": laravel_rust_monitor::is_active().await? }))
    }
}

#[cfg(feature = "monitor")]
#[laravel::input]
struct Recording {
    #[validate(required)]
    recording: Option<bool>,
}

#[cfg(feature = "monitor")]
super_admin_tool!(MonitoringSwitch, "monitoring_switch", "mcp.tools.monitoring_switch", effect: Updates);

#[cfg(feature = "monitor")]
impl MonitoringSwitch {
    fn schema() -> Value {
        json!({
            "type": "object",
            "properties": { "recording": { "type": "boolean" } },
            "required": ["recording"],
        })
    }

    async fn run(_: &Actor, input: Value) -> laravel::Result<Value> {
        let recording = arguments::<Recording>(input).await?.recording.unwrap_or_default();

        monitor::switch_recording(recording).await?;

        Ok(json!({
            "message": lang::get!(if recording {
                "app.super_admin.monitoring.on"
            } else {
                "app.super_admin.monitoring.off"
            }),
            "recording": recording,
        }))
    }
}

super_admin_tool!(ThemeGet, "theme_get", "mcp.tools.theme_get", effect: Reads);

impl ThemeGet {
    fn schema() -> Value {
        no_input()
    }

    async fn run(_: &Actor, _: Value) -> laravel::Result<Value> {
        Ok(json!({ "theme": Theme::current().await?, "choices": Theme::ALL }))
    }
}

#[laravel::input]
struct ChosenTheme {
    theme: Theme,
}

super_admin_tool!(ThemeSet, "theme_set", "mcp.tools.theme_set", effect: Updates);

impl ThemeSet {
    fn schema() -> Value {
        json!({
            "type": "object",
            "properties": { "theme": { "type": "string", "enum": Theme::ALL } },
            "required": ["theme"],
        })
    }

    async fn run(_: &Actor, input: Value) -> laravel::Result<Value> {
        let chosen: ChosenTheme = arguments(input).await?;
        chosen.theme.choose().await?;

        Ok(json!({ "message": lang::get!("app.super_admin.theme.saved"), "theme": chosen.theme }))
    }
}

super_admin_tool!(
    AuthenticationGet,
    "authentication_get",
    "mcp.tools.authentication_get",
    effect: Reads
);

impl AuthenticationGet {
    fn schema() -> Value {
        no_input()
    }

    async fn run(_: &Actor, _: Value) -> laravel::Result<Value> {
        Ok(json!({
            "settings": Methods::current().await?,
            // While mail doesn't go out, resetting and registering are off, whatever the settings say.
            "in_effect": Methods::in_effect().await?,
            "mail": {
                "state": MailStatus::current().await?,
                "mailer": laravel::config().mail.default,
                "from": laravel::config().mail.from.email(),
            },
        }))
    }
}

/// The settings an agent changes; one left out stays as it is.
#[laravel::input]
struct ChangedMethods {
    registration: Option<bool>,
    email_verification: Option<bool>,
    password_reset: Option<bool>,
    two_factor: Option<TwoFactor>,
    managers_need_second_factor: Option<bool>,
    magic_link: Option<MagicLink>,
    #[validate(min_value(5), max_value(15))]
    magic_link_minutes: Option<u8>,
    new_device_mail: Option<bool>,
    #[cfg(feature = "passkeys")]
    passkeys: Option<bool>,
}

super_admin_tool!(
    AuthenticationUpdate,
    "authentication_update",
    "mcp.tools.authentication_update",
    effect: Updates
);

// The rules take only literals: should the package move the bounds, this stops the build instead of a stale rule.
const _: () = assert!(LinkLifetime::MIN == 5 && LinkLifetime::MAX == 15);

impl AuthenticationUpdate {
    fn schema() -> Value {
        let switch = json!({ "type": "boolean" });
        let mut properties = json!({
            "registration": switch,
            "email_verification": switch,
            "password_reset": switch,
            "two_factor": { "type": "string", "enum": ["off", "optional", "required"] },
            "managers_need_second_factor": switch,
            "magic_link": { "type": "string", "enum": ["off", "with_second_factor", "everyone"] },
            "magic_link_minutes": { "type": "integer", "minimum": LinkLifetime::MIN, "maximum": LinkLifetime::MAX },
            "new_device_mail": switch,
        });
        if cfg!(feature = "passkeys") {
            properties["passkeys"] = switch;
        }

        json!({ "type": "object", "properties": properties })
    }

    // A change that opens something needs the super admin's confirmation in the browser, which a token has none of:
    // a stolen token must not lower the protection of every account.
    async fn run(_: &Actor, input: Value) -> laravel::Result<Value> {
        let changed: ChangedMethods = arguments(input).await?;
        // Onto the settings as stored once held: another save meanwhile keeps what it changed.
        let settings = Methods::update_without_sudo(|held| changed.applied_to(held)).await?;

        Ok(json!({ "message": lang::get!("auth.settings.saved"), "settings": settings }))
    }
}

impl ChangedMethods {
    /// `methods` with what the call sends, and the rest as they are.
    fn applied_to(self, mut methods: Methods) -> Methods {
        if let Some(open) = self.registration {
            methods = methods.with_registration(open);
        }
        if let Some(on) = self.email_verification {
            methods = methods.with_email_verification(on);
        }
        if let Some(on) = self.password_reset {
            methods = methods.with_password_reset(on);
        }
        if let Some(two_factor) = self.two_factor {
            methods = methods.with_two_factor(two_factor);
        }
        if let Some(needed) = self.managers_need_second_factor {
            methods = methods.with_managers_need_second_factor(needed);
        }
        if let Some(magic_link) = self.magic_link {
            methods = methods.with_magic_link(magic_link);
        }
        if let Some(lifetime) = self.magic_link_minutes.and_then(LinkLifetime::minutes) {
            methods = methods.with_magic_link_minutes(lifetime);
        }
        if let Some(on) = self.new_device_mail {
            methods = methods.with_new_device_mail(on);
        }
        #[cfg(feature = "passkeys")]
        if let Some(on) = self.passkeys {
            methods = methods.with_passkeys(on);
        }

        methods
    }
}

super_admin_tool!(TestMailSend, "test_mail_send", "mcp.tools.test_mail_send", effect: Creates);

impl TestMailSend {
    fn schema() -> Value {
        no_input()
    }

    async fn run(me: &Actor, _: Value) -> laravel::Result<Value> {
        // A refused email is the test's answer, not the tool's failure: as an error, the call would be rolled back
        // and with it the mark that sending email doesn't work, and the attempt against the limit.
        // It goes within the call, not in `db::after_commit`: whether it arrived is the answer. Should the database
        // end the call for a conflict, the server runs it again and a second test email goes, which harms no one.
        let Actor::User(me) = me else {
            invalid!(mail => lang::get!("mcp.test_mail.no_inbox"));
        };
        Ok(match test_mail::send(me).await? {
            Sent::Delivered => json!({ "sent": true, "message": lang::get!("auth.test_mail.sent"), "to": me.email }),
            Sent::Failed(error) => {
                json!({ "sent": false, "message": lang::get!("auth.test_mail.failed"), "error": error })
            }
            Sent::Wait(seconds) => invalid!(mail => lang::get!("auth.test_mail.throttled", seconds = seconds)),
        })
    }
}
