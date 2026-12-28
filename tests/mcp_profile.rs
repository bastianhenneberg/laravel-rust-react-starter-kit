#![cfg(feature = "mcp")]

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use app::mail::ConfirmNewEmail;
use app::mcp::Area;
use app::models::{Appearance, StoredLocale, User};
use app::permissions::{MANAGE_USERS, USE_MCP};
use app::testing::{count_queries, fresh, mcp, mcp_call, mcp_token, mcp_tools};
use laravel::mail;
use laravel::model::{create, update};
use laravel::storage;
use laravel::testing::prelude::*;
use laravel_rust_authentication::{Methods, TwoFactor};
use laravel_rust_mcp_access::{McpAction, Outcome};
use laravel_rust_permissions::HasPermissions;
use serde_json::Value;

async fn anna(locale: &str) -> laravel::Result<User> {
    let anna =
        create!(User::factory() { name: "Anna", email: "anna@example.com", locale: StoredLocale::stored(locale) })
            .await?;
    anna.give_permission(&USE_MCP).await?;

    Ok(anna)
}

#[laravel::test]
async fn a_token_stops_working_with_whatever_keeps_its_owner_out(app: Application) -> laravel::Result<()> {
    let mut anna = anna("de").await?;
    let token = mcp_token(&anna, &[Area::Profile], false).await?;
    mcp(&app, &token, "ping", json!({})).await.assert_ok();

    anna.revoke_permission(&USE_MCP).await?;
    mcp(&app, &token, "ping", json!({})).await.assert_unauthorized();
    anna.give_permission(&USE_MCP).await?;
    mcp(&app, &token, "ping", json!({})).await.assert_ok();

    // Now everyone has to have a second factor, which Anna lacks.
    Methods::current()
        .await?
        .with_two_factor(TwoFactor::Required)
        .save_without_sudo()
        .await?;
    mcp(&app, &token, "ping", json!({})).await.assert_unauthorized();

    update!(anna { is_active: false }).await?;
    mcp(&app, &token, "ping", json!({})).await.assert_unauthorized();

    Ok(())
}

#[laravel::test]
async fn a_managers_token_works_only_with_their_second_factor(app: Application) -> laravel::Result<()> {
    let anna = anna("de").await?;
    let token = mcp_token(&anna, &[Area::Profile], false).await?;

    // Managing others, she has to set up a second factor first, as in the browser.
    anna.give_permission(&MANAGE_USERS).await?;
    mcp(&app, &token, "ping", json!({})).await.assert_unauthorized();
    app::testing::with_second_factor(&anna).await?;
    mcp(&app, &token, "ping", json!({})).await.assert_ok();

    Ok(())
}

#[laravel::test]
async fn the_profile_tools_speak_the_users_language(app: Application) -> laravel::Result<()> {
    let anna = anna("de").await?;
    let token = mcp_token(&anna, &[Area::Profile], false).await?;

    assert_eq!(
        mcp_tools(&app, &token).await,
        without_passkeys_unless_built([
            "profile_get",
            "profile_update",
            "profile_locale_update",
            "profile_appearance_update",
            "profile_avatar_remove",
            "profile_email_resend",
            "profile_email_discard",
            "security_status",
            "passkeys_list",
            "passkeys_rename",
            "identities_list",
            "identities_unlink",
            "devices_list",
            "security_log_list",
            #[cfg(feature = "oauth")]
            "agents_list",
            #[cfg(feature = "oauth")]
            "agents_disconnect",
        ])
    );
    let tools = mcp(&app, &token, "tools/list", json!({})).await.json();
    assert_eq!(
        tools.pointer("/result/tools/0/description"),
        Some(&json!(
            "Dein Profil: Name, E-Mail-Adresse, Sprache, Darstellung und deine Rechte."
        ))
    );

    let queries = count_queries();
    mcp_tools(&app, &token).await;
    let listing = queries.swap(0, Ordering::SeqCst);
    let profile = mcp_call(&app, &token, "profile_get", json!({})).await;
    let used = queries.swap(0, Ordering::SeqCst);
    mcp_call(
        &app,
        &token,
        "profile_appearance_update",
        json!({ "appearance": "dark" }),
    )
    .await;
    let written = queries.load(Ordering::SeqCst);
    // MCP's switch, token, user, the other switches and the permissions, then the tool's own.
    assert!(listing <= 5, "tools/list: {listing} queries");
    assert!(used <= 5, "profile_get: {used} queries");
    // ...and the audit log's entry of the change, with the beginning and the end of the transaction they share.
    assert!(written <= 12, "profile_appearance_update: {written} queries");
    assert_eq!(
        profile["structuredContent"],
        json!({
            "name": "Anna",
            "email": "anna@example.com",
            "locale": "de",
            "appearance": "system",
            "permissions": ["mcp.use"],
        })
    );

    Ok(())
}

#[laravel::test]
async fn a_read_only_token_reads_and_changes_nothing(app: Application) -> laravel::Result<()> {
    let anna = anna("en").await?;
    let token = mcp_token(&anna, &[Area::Profile], true).await?;

    assert_eq!(
        mcp_tools(&app, &token).await,
        without_passkeys_unless_built([
            "profile_get",
            "security_status",
            "passkeys_list",
            "identities_list",
            "devices_list",
            "security_log_list",
            #[cfg(feature = "oauth")]
            "agents_list",
        ])
    );
    mcp(
        &app,
        &token,
        "tools/call",
        json!({ "name": "profile_update", "arguments": { "name": "Eve" } }),
    )
    .await
    .assert_json(json!({ "error": { "code": -32602, "message": "Unknown tool: profile_update" } }));

    assert_eq!(fresh(&anna).await?.name, "Anna");
    assert_eq!(McpAction::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn the_name_changes_and_an_address_sent_along_is_refused(app: Application) -> laravel::Result<()> {
    let anna = anna("de").await?;
    let token = mcp_token(&anna, &[Area::Profile], false).await?;

    let refused = mcp_call(
        &app,
        &token,
        "profile_update",
        json!({ "name": "Anna Berg", "email": "eve@example.com", "current_password": "secret" }),
    )
    .await;
    assert_eq!(
        refused["structuredContent"]["errors"],
        json!({
            "email": ["Dieses Feld kennt das Werkzeug nicht."],
            "current_password": ["Dieses Feld kennt das Werkzeug nicht."],
        }),
        "the address changes only in the browser, and a client learns that it didn't: {refused}"
    );
    assert_eq!(fresh(&anna).await?.name, "Anna");

    let renamed = mcp_call(&app, &token, "profile_update", json!({ "name": "Anna Berg" })).await;
    assert_eq!(
        renamed["structuredContent"],
        json!({ "message": "Profil gespeichert.", "name": "Anna Berg" })
    );
    let anna = fresh(&anna).await?;
    assert_eq!(
        (anna.name.as_str(), anna.email.as_str()),
        ("Anna Berg", "anna@example.com")
    );
    assert_eq!(anna.pending_email, None);
    let log = McpAction::query().order_by(McpAction::id.asc()).get().await?;
    assert_eq!(
        log.iter()
            .map(|action| (action.tool.as_str(), action.outcome))
            .collect::<Vec<_>>(),
        [("profile_update", Outcome::Invalid), ("profile_update", Outcome::Done)]
    );
    // Only what the tool takes: the address and the password it refused would read as if they had been used.
    assert_eq!(log[0].arguments.0, json!({ "name": "Anna Berg" }));

    Ok(())
}

#[laravel::test]
async fn invalid_input_is_refused_in_the_users_language(app: Application) -> laravel::Result<()> {
    for (locale, name_required, locale_invalid) in [
        (
            "de",
            "Das Feld Name ist erforderlich.",
            "Das ausgewählte Feld Sprache ist ungültig.",
        ),
        ("en", "The name field is required.", "The selected language is invalid."),
    ] {
        let anna = create!(User::factory() { locale: StoredLocale::stored(locale) }).await?;
        anna.give_permission(&USE_MCP).await?;
        let token = mcp_token(&anna, &[Area::Profile], false).await?;

        let refused = mcp_call(&app, &token, "profile_update", json!({ "name": "" })).await;
        assert_eq!(refused["isError"], true);
        assert_eq!(
            refused.pointer("/structuredContent/errors/name/0"),
            Some(&json!(name_required))
        );
        let refused = mcp_call(&app, &token, "profile_locale_update", json!({ "locale": "fr" })).await;
        assert_eq!(
            refused.pointer("/structuredContent/errors/locale/0"),
            Some(&json!(locale_invalid))
        );
        let refused = mcp_call(
            &app,
            &token,
            "profile_appearance_update",
            json!({ "appearance": "pink" }),
        )
        .await;
        assert_eq!(refused["isError"], true);

        let anna = fresh(&anna).await?;
        assert_eq!(anna.locale.as_ref().map(StoredLocale::as_str), Some(locale));
        assert_eq!(anna.appearance, Appearance::System);
    }
    let outcomes: Vec<Outcome> = McpAction::query()
        .get()
        .await?
        .into_iter()
        .map(|action| action.outcome)
        .collect();
    assert_eq!(outcomes, [Outcome::Invalid; 6]);

    Ok(())
}

#[laravel::test]
async fn language_and_appearance_change_as_on_the_profile_page(app: Application) -> laravel::Result<()> {
    let anna = anna("de").await?;
    let token = mcp_token(&anna, &[Area::Profile], false).await?;

    let chosen = mcp_call(&app, &token, "profile_locale_update", json!({ "locale": "en" })).await;
    assert_eq!(chosen["structuredContent"]["locale"], "en");
    let chosen = mcp_call(
        &app,
        &token,
        "profile_appearance_update",
        json!({ "appearance": "dark" }),
    )
    .await;
    assert_eq!(
        chosen["structuredContent"],
        json!({ "message": "Appearance saved.", "appearance": "dark" })
    );
    mcp_call(&app, &token, "profile_locale_update", json!({ "locale": null })).await;

    let anna = fresh(&anna).await?;
    assert_eq!(anna.locale, None);
    assert_eq!(anna.appearance, Appearance::Dark);
    assert_eq!(McpAction::query().count().await?, 3);

    Ok(())
}

#[laravel::test(app = app::testing::racing)]
async fn a_request_stays_within_its_budget_with_the_cache_in_the_database(app: Application) -> laravel::Result<()> {
    let anna = anna("de").await?;
    let token = mcp_token(&anna, &[Area::Profile], false).await?;
    // The first requests note the token's use; what follows is any other request.
    mcp(&app, &token, "ping", json!({})).await.assert_ok();
    mcp(&app, &token, "ping", json!({})).await.assert_ok();

    // Only the request's own queries count: the cache prunes its expired rows about once an hour on a task of its own,
    // which may still be at work. tools/list writes nothing, so no commit runs elsewhere either.
    let queries = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&queries);
    let request = tokio::task::try_id();
    laravel::db::listen(move |_| {
        if tokio::task::try_id() == request {
            counter.fetch_add(1, Ordering::SeqCst);
        }
    });
    mcp_tools(&app, &token).await;
    let listing = queries.load(Ordering::SeqCst);

    // The MCP switches, token, user, their permissions, the two-factor setting, and the two windows of the per-user
    // limit, each read and then swapped in the cache table; and the place per address in the package's bucket of
    // lookups, taken before the token is looked up (its two keys read, their expired rows pruned, the place stored)
    // and given back once it is found.
    assert!(listing <= 14, "tools/list: {listing} queries");

    Ok(())
}

#[laravel::test(app = app::testing::working)]
async fn the_picture_and_a_waiting_address_go_as_on_the_profile_page(app: Application) -> laravel::Result<()> {
    let disk = storage::fake("local")?;
    let mail = mail::fake();
    let mut anna = anna("de").await?;
    let token = mcp_token(&anna, &[Area::Profile], false).await?;

    let nothing_waits = mcp_call(&app, &token, "profile_email_resend", json!({})).await;
    assert_eq!(
        nothing_waits.pointer("/structuredContent/errors/pending_email/0"),
        Some(&json!("Es wartet keine neue Adresse auf Bestätigung."))
    );

    storage::put("avatars/anna.webp", b"bild".to_vec()).await?;
    update!(anna {
        avatar: Some("anna.webp"),
        pending_email: Some("anna.new@example.com")
    })
    .await?;

    let removed = mcp_call(&app, &token, "profile_avatar_remove", json!({})).await;
    assert_eq!(
        removed["structuredContent"],
        json!({ "message": "Profilbild entfernt." })
    );
    disk.assert_missing("avatars/anna.webp").await;

    let resent = mcp_call(&app, &token, "profile_email_resend", json!({})).await;
    assert_eq!(
        resent["structuredContent"],
        json!({ "message": "Ein neuer Link ging an die neue Adresse." })
    );
    let links = mail.queued::<ConfirmNewEmail>();
    assert_eq!(links.len(), 1);
    assert!(links[0].has_to("anna.new@example.com"));

    let discarded = mcp_call(&app, &token, "profile_email_discard", json!({})).await;
    assert_eq!(
        discarded["structuredContent"],
        json!({ "message": "Änderung verworfen. Es bleibt bei der bisherigen Adresse." })
    );
    let anna = fresh(&anna).await?;
    assert_eq!((anna.avatar, anna.pending_email), (None, None));
    assert_eq!(anna.email, "anna@example.com");
    let outcomes: Vec<(String, Outcome)> = McpAction::query()
        .order_by(McpAction::id.asc())
        .get()
        .await?
        .into_iter()
        .map(|action| (action.tool, action.outcome))
        .collect();
    assert_eq!(
        outcomes,
        [
            ("profile_email_resend".to_owned(), Outcome::Invalid),
            ("profile_avatar_remove".to_owned(), Outcome::Done),
            ("profile_email_resend".to_owned(), Outcome::Done),
            ("profile_email_discard".to_owned(), Outcome::Done),
        ]
    );

    Ok(())
}

#[laravel::test(app = app::testing::working)]
async fn the_picture_and_address_tools_answer_in_english_too(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let _mail = mail::fake();
    let mut anna = anna("en").await?;
    let token = mcp_token(&anna, &[Area::Profile], false).await?;

    let nothing_waits = mcp_call(&app, &token, "profile_email_resend", json!({})).await;
    assert_eq!(
        nothing_waits.pointer("/structuredContent/errors/pending_email/0"),
        Some(&json!("No new address is awaiting confirmation."))
    );

    storage::put("avatars/anna.webp", b"picture".to_vec()).await?;
    update!(anna {
        avatar: Some("anna.webp"),
        pending_email: Some("anna.new@example.com")
    })
    .await?;
    let answers = [
        ("profile_avatar_remove", "Profile picture removed."),
        ("profile_email_resend", "A new link went to the new address."),
        ("profile_email_discard", "Change discarded. The current address stays."),
    ];
    for (tool, message) in answers {
        let answer = mcp_call(&app, &token, tool, json!({})).await;
        assert_eq!(answer["structuredContent"], json!({ "message": message }), "{tool}");
    }

    Ok(())
}

/// `tools` without the passkeys' own, in a build without them.
fn without_passkeys_unless_built<const N: usize>(tools: [&'static str; N]) -> Vec<&'static str> {
    tools
        .into_iter()
        .filter(|tool| cfg!(feature = "passkeys") || !tool.starts_with("passkeys_"))
        .collect()
}

// A second link to the waiting address waits a minute through a token too, as on the profile page.
#[laravel::test(app = app::testing::working)]
async fn a_second_link_to_a_waiting_address_waits_a_minute(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let mut anna = anna("en").await?;
    update!(anna {
        pending_email: Some("anna.new@example.com")
    })
    .await?;
    let token = mcp_token(&anna, &[Area::Profile], false).await?;

    let first = mcp_call(&app, &token, "profile_email_resend", json!({})).await;
    assert_eq!(first["isError"], json!(false), "{first}");
    let second = mcp_call(&app, &token, "profile_email_resend", json!({})).await;
    assert_eq!(second["isError"], json!(true), "{second}");
    assert!(
        second
            .pointer("/structuredContent/errors/pending_email/0")
            .and_then(Value::as_str)
            .is_some_and(|text| text.starts_with("Just sent. Please try again in ")),
        "{second}"
    );
    mail.assert_queued_times::<ConfirmNewEmail>(1);

    app.travel(61.seconds());
    let later = mcp_call(&app, &token, "profile_email_resend", json!({})).await;
    assert_eq!(later["isError"], json!(false), "{later}");
    mail.assert_queued_times::<ConfirmNewEmail>(2);

    Ok(())
}
