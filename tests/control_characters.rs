use app::http::handlers::{profile, users};
use app::mcp::Area;
use app::models::{StoredLocale, User};
use app::permissions::{MANAGE_ROLES, MANAGE_USERS, USE_MCP};
use app::testing::{mcp_call, mcp_token};
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel_rust_permissions::{HasPermissions, Role};

const REFUSED_DE: &str = "Das Feld Name darf keine Steuerzeichen oder unsichtbaren Zeichen enthalten.";

async fn administrator(locale: &str) -> laravel::Result<User> {
    let ada = create!(User::factory() { name: "Ada", locale: StoredLocale::stored(locale) }).await?;
    for permission in [USE_MCP, MANAGE_USERS, MANAGE_ROLES] {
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
    assert_eq!(Role::query().count().await?, 0);

    Ok(())
}
