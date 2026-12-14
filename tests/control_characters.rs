#[cfg(feature = "mcp")]
mod common;

#[cfg(feature = "mcp")]
use app::http::handlers::service_accounts;
use app::http::handlers::{profile, users};
#[cfg(feature = "mcp")]
use app::mcp::Area;
#[cfg(feature = "notes")]
use app::models::Note;
#[cfg(feature = "mcp")]
use app::models::ServiceAccount;
use app::models::{StoredLocale, User};
#[cfg(feature = "notes")]
use app::modules::notes::handlers::notes;
#[cfg(feature = "notes")]
use app::permissions::MANAGE_NOTES;
#[cfg(feature = "mcp")]
use app::permissions::{MANAGE_MCP, MANAGE_SERVICE_ACCOUNTS, USE_MCP};
use app::permissions::{MANAGE_ROLES, MANAGE_USERS};
#[cfg(feature = "mcp")]
use app::testing::{mcp_call, mcp_token};
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel_rust_permissions::HasPermissions;
#[cfg(feature = "mcp")]
use laravel_rust_permissions::Role;

const REFUSED_DE: &str = "Das Feld Name darf keine Steuerzeichen oder unsichtbaren Zeichen enthalten.";
const PASSWORD: &str = "a-long-enough-password";

async fn administrator(locale: &str) -> laravel::Result<User> {
    let ada = create!(User::factory() { name: "Ada", locale: StoredLocale::stored(locale) }).await?;
    for permission in [
        #[cfg(feature = "mcp")]
        USE_MCP,
        MANAGE_USERS,
        MANAGE_ROLES,
    ] {
        ada.give_permission(&permission).await?;
    }
    app::testing::with_second_factor(&ada).await?;

    Ok(ada)
}

// A NUL in a name used to reach the database, which refused it with an error page or an internal error...
#[laravel::test]
async fn names_with_control_characters_are_refused_on_the_pages(app: Application) -> laravel::Result<()> {
    let ada = administrator("de").await?;

    app.post(route!(users::store)?)
        .acting_as(&ada)
        .form([
            ("name", "E\0ve"),
            ("email", "eve@example.com"),
            ("password", "a-long-enough-password"),
        ])
        .await
        .assert_invalid_messages(&[("name", REFUSED_DE)]);
    app.assert_database_missing("users", json!({ "email": "eve@example.com" }))
        .await;

    let anna = create!(User::factory() { name: "Anna", locale: StoredLocale::stored("en") }).await?;
    app.put(route!(profile::update)?)
        .acting_as(&anna)
        .form([("name", "Anna\u{1b}[31m"), ("email", anna.email.as_str())])
        .await
        .assert_invalid_messages(&[("name", "The name field can't contain control or invisible characters.")]);
    assert_eq!(User::find_or_fail(anna.id).await?.name, "Anna");

    // Nor may a name turn around or hide in the list of an administrator, while the joiners some scripts need stay...
    for hidden in ["Anna\u{202E}nimdA", "An\u{200B}na", "Anna\u{2066}", "\u{FEFF}Anna"] {
        app.put(route!(profile::update)?)
            .acting_as(&anna)
            .form([("name", hidden), ("email", anna.email.as_str())])
            .await
            .assert_invalid(&["name"]);
    }
    app.put(route!(profile::update)?)
        .acting_as(&anna)
        .form([
            (
                "name",
                "\u{645}\u{6CC}\u{200C}\u{62E}\u{648}\u{627}\u{647}\u{645} \u{1F469}\u{200D}\u{1F4BB}",
            ),
            ("email", anna.email.as_str()),
        ])
        .await
        .assert_redirect();
    assert_eq!(
        User::find_or_fail(anna.id).await?.name,
        "\u{645}\u{6CC}\u{200C}\u{62E}\u{648}\u{627}\u{647}\u{645} \u{1F469}\u{200D}\u{1F4BB}"
    );

    Ok(())
}

#[cfg(feature = "mcp")]
#[laravel::test]
async fn names_with_control_characters_are_refused_by_the_tools(app: Application) -> laravel::Result<()> {
    let ada = administrator("de").await?;
    let token = mcp_token(&ada, &[Area::Profile, Area::Users, Area::Roles], false).await?;
    let bob = create!(User::factory() { name: "Bob" }).await?;
    let refused = json!({ "name": [REFUSED_DE] });

    for (tool, arguments) in [
        (
            "users_create",
            json!({ "name": "a\u{0}b", "email": "eve@example.com", "password": "ein-langes-passwort" }),
        ),
        (
            "users_update",
            json!({ "user": bob.id, "name": "a\u{0}b", "is_active": true }),
        ),
        ("profile_update", json!({ "name": "a\u{0}b" })),
        ("roles_create", json!({ "name": "a\u{0}b", "permissions": [] })),
        ("roles_create", json!({ "name": "Admin\u{202E}", "permissions": [] })),
        ("profile_update", json!({ "name": "A\u{200B}da" })),
    ] {
        let answer = mcp_call(&app, &token, tool, arguments).await;
        assert_eq!(answer["structuredContent"]["errors"], refused, "{tool}: {answer}");
    }

    assert_eq!(User::find_or_fail(bob.id).await?.name, "Bob");
    assert_eq!(User::find_or_fail(ada.id).await?.name, "Ada");
    // Only the role every installation has.
    let roles: Vec<String> = Role::query().get().await?.into_iter().map(|role| role.name).collect();
    assert_eq!(roles, ["Administrator"]);

    Ok(())
}

/// Someone who keeps the service accounts, and the notes in a build with them, and oversees MCP, in `locale`.
async fn note_and_account_manager(locale: &str) -> laravel::Result<User> {
    #[cfg(feature = "notes")]
    app::testing::with_notes().await?;
    let olga =
        create!(User::factory() { name: "Olga", locale: StoredLocale::stored(locale), password: PASSWORD }).await?;
    for permission in [
        #[cfg(feature = "mcp")]
        USE_MCP,
        MANAGE_USERS,
        #[cfg(feature = "notes")]
        MANAGE_NOTES,
        #[cfg(feature = "mcp")]
        MANAGE_SERVICE_ACCOUNTS,
        #[cfg(feature = "mcp")]
        MANAGE_MCP,
    ] {
        olga.give_permission(&permission).await?;
    }
    app::testing::with_second_factor(&olga).await?;

    Ok(olga)
}

// A NUL in a note's text or an account's description used to reach the database, which refused it with an internal
// error and an alarm mail to every super admin. Their lines, indents and joiners stay...
#[cfg(feature = "notes")]
#[laravel::test]
async fn a_notes_text_keeps_its_lines_but_no_control_characters(app: Application) -> laravel::Result<()> {
    let olga = note_and_account_manager("en").await?;
    let refused = "The text field can't contain control or invisible characters.";

    for body in ["a\0b", "Milk\u{1b}[31m", "Milk\u{202E}"] {
        app.post(route!(notes::store)?)
            .acting_as(&olga)
            .form([("title", "Shopping"), ("body", body)])
            .await
            .assert_invalid_messages(&[("body", refused)]);
    }
    app.assert_database_count("notes", 0).await;

    app.post(route!(notes::store)?)
        .acting_as(&olga)
        .form([
            ("title", "Shopping"),
            ("body", "Milk\r\n\tEggs\n\u{1F469}\u{200D}\u{1F373}"),
        ])
        .await
        .assert_redirect();
    let note = Note::query().first_or_fail().await?;
    assert_eq!(note.body.as_deref(), Some("Milk\r\n\tEggs\n\u{1F469}\u{200D}\u{1F373}"));

    app.put(route!(notes::update, &note)?)
        .acting_as(&olga)
        .form([("title", "Shopping"), ("body", "a\0b")])
        .await
        .assert_invalid_messages(&[("body", refused)]);
    assert_eq!(Note::find_or_fail(note.id).await?.body, note.body);

    Ok(())
}

#[cfg(feature = "mcp")]
#[laravel::test]
async fn texts_of_several_lines_keep_their_lines_but_no_control_characters(app: Application) -> laravel::Result<()> {
    let erik = note_and_account_manager("de").await?;
    let sudo = common::with_sudo(&app, &erik, PASSWORD).await;
    let refused = "Das Feld Beschreibung darf keine Steuerzeichen oder unsichtbaren Zeichen enthalten.";
    app.post(route!(service_accounts::store)?)
        .with_cookies_from(&sudo)
        .acting_as(&erik)
        .form([("name", "Import"), ("description", "a\0b")])
        .await
        .assert_invalid_messages(&[("description", refused)]);
    app.assert_database_count("service_accounts", 0).await;

    let import = create!(ServiceAccount::factory() { name: "Import", description: "Reads\nthe stock" }).await?;
    app.put(route!(service_accounts::update, &import)?)
        .with_cookies_from(&sudo)
        .acting_as(&erik)
        .form([("name", "Import"), ("description", "a\0b")])
        .await
        .assert_invalid_messages(&[("description", refused)]);
    assert_eq!(
        ServiceAccount::find_or_fail(import.id).await?.description.as_deref(),
        Some("Reads\nthe stock")
    );

    Ok(())
}

// A link with a NUL in its search ended in an internal error; now the list drops the search, as it does an unknown
// filter of an old bookmark...
#[laravel::test]
async fn a_search_with_control_characters_shows_the_whole_list(app: Application) -> laravel::Result<()> {
    let olga = note_and_account_manager("en").await?;
    #[cfg(feature = "notes")]
    Note::factory().count(2).create().await?;
    #[cfg(feature = "mcp")]
    ServiceAccount::factory().count(2).create().await?;

    for (list, component, prop, count) in [
        #[cfg(feature = "notes")]
        (route!(notes::index)?, "notes/Index", "notes", 2),
        (route!(users::index)?, "users/Index", "users", 1),
        #[cfg(feature = "mcp")]
        (
            route!(service_accounts::index)?,
            "service-accounts/Index",
            "accounts",
            2,
        ),
    ] {
        app.get(format!("{list}?search=a%00b"))
            .acting_as(&olga)
            .await
            .assert_inertia()
            .component(component)
            .has_count(prop, count);
    }

    Ok(())
}

#[cfg(feature = "mcp")]
fn refused(field: &str, name: &str) -> serde_json::Value {
    json!({ field: [format!("Das Feld {name} darf keine Steuerzeichen oder unsichtbaren Zeichen enthalten.")] })
}

#[cfg(all(feature = "mcp", feature = "notes"))]
#[laravel::test]
async fn texts_and_searches_of_notes_with_control_characters_are_refused_by_the_tools(
    app: Application,
) -> laravel::Result<()> {
    let olga = note_and_account_manager("de").await?;
    let token = mcp_token(&olga, &[Area::Notes], false).await?;
    let note = create!(Note::factory() { body: "Milch" }).await?;

    for (tool, arguments, field, name) in [
        (
            "notes_create",
            json!({ "title": "Einkauf", "body": "a\u{0}b" }),
            "body",
            "Text",
        ),
        (
            "notes_update",
            json!({ "note": note.id, "title": "Einkauf", "body": "a\u{0}b" }),
            "body",
            "Text",
        ),
        ("notes_list", json!({ "search": "a\u{0}b" }), "search", "Suche"),
    ] {
        let answer = mcp_call(&app, &token, tool, arguments).await;
        assert_eq!(
            answer["structuredContent"]["errors"],
            refused(field, name),
            "{tool}: {answer}"
        );
    }

    assert_eq!(Note::query().count().await?, 1);
    assert_eq!(Note::find_or_fail(note.id).await?.body.as_deref(), Some("Milch"));

    Ok(())
}

#[cfg(feature = "mcp")]
#[laravel::test]
async fn texts_and_searches_with_control_characters_are_refused_by_the_tools(app: Application) -> laravel::Result<()> {
    let olga = note_and_account_manager("de").await?;
    let token = mcp_token(&olga, &[Area::ServiceAccounts, Area::Mcp], false).await?;
    let import = create!(ServiceAccount::factory() { description: "Liest" }).await?;

    for (tool, arguments, field, name) in [
        (
            "service_accounts_create",
            json!({ "name": "Export", "description": "a\u{0}b" }),
            "description",
            "Beschreibung",
        ),
        (
            "service_accounts_update",
            json!({ "service_account": import.id, "name": "Import", "description": "a\u{0}b" }),
            "description",
            "Beschreibung",
        ),
        (
            "service_accounts_list",
            json!({ "search": "a\u{0}b" }),
            "search",
            "Suche",
        ),
        #[cfg(feature = "oauth")]
        (
            "service_account_clients_delete",
            json!({ "service_account": import.id, "client": "a\u{0}b" }),
            "client",
            "Client",
        ),
        ("mcp_actions_list", json!({ "tool": "a\u{0}b" }), "tool", "Werkzeug"),
    ] {
        let answer = mcp_call(&app, &token, tool, arguments).await;
        assert_eq!(
            answer["structuredContent"]["errors"],
            refused(field, name),
            "{tool}: {answer}"
        );
    }

    assert_eq!(ServiceAccount::query().count().await?, 1);
    assert_eq!(
        ServiceAccount::find_or_fail(import.id).await?.description.as_deref(),
        Some("Liest")
    );

    Ok(())
}
