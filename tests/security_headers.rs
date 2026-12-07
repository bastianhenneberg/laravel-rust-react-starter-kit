use app::features::MailStatus;
use app::http::handlers::profile;
use app::http::security_headers::{EMPTY_STYLE, SONNER_STYLES};
use app::models::User;
use laravel::testing::prelude::*;
use laravel_rust_authentication::{MagicLink, Methods, sessions};

// ASVS 8.2.1: pages with personal data or a secret shown once (a new MCP token, recovery codes, the two-factor
// secret, a reset link's token) stay out of every cache.
#[laravel::test]
async fn pages_are_kept_by_no_cache(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    app.get(route!(profile::edit)?)
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_header("cache-control", "no-store");
    app.get(route!(sessions::create)?)
        .await
        .assert_header("cache-control", "no-store");
    // ...redirects too, as one may carry a flashed secret on to the next page...
    app.get(route!(profile::edit)?)
        .await
        .assert_redirect()
        .assert_header("cache-control", "no-store");

    Ok(())
}

// Every script and stylesheet of the page carries the nonce of the response's policy, which allows nothing inline
// besides; Sonner's stylesheet is allowed by its hashes.
#[laravel::test]
async fn the_page_carries_the_nonce_of_its_policy(app: Application) -> laravel::Result<()> {
    let response = app.get(route!(sessions::create)?).await;

    let policy = response
        .header("content-security-policy")
        .expect("a Content-Security-Policy")
        .to_owned();
    let start = policy.find("'nonce-").expect("a nonce") + "'nonce-".len();
    let nonce = &policy[start..start + policy[start..].find('\'').expect("the nonce's end")];

    assert!(policy.contains(&format!(
        "style-src 'self' 'nonce-{nonce}' 'sha256-{SONNER_STYLES}' 'sha256-{EMPTY_STYLE}';"
    )));
    // ...and the picture the crop dialog shows from the chosen file, but no image from another origin.
    assert!(policy.contains("img-src 'self' data: blob:;"));
    assert!(policy.contains("report-uri http://localhost/csp-reports"));
    assert!(!policy.contains("unsafe"));
    response
        .assert_ok()
        .assert_see(&format!(r#"<meta property="csp-nonce" nonce="{nonce}">"#))
        .assert_header("x-frame-options", "DENY")
        .assert_header("referrer-policy", "strict-origin-when-cross-origin");
    let html = response.text();
    let scripts: Vec<&str> = html
        .split("<script")
        .skip(1)
        .map(|rest| &rest[..rest.find('>').unwrap_or(rest.len())])
        .collect();
    assert!(scripts.len() >= 2, "the theme script and the page's data: {scripts:?}");
    for tag in scripts {
        assert!(
            tag.contains(&format!(r#"nonce="{nonce}""#)) || tag.contains(r#"type="application/json""#),
            "a script without the nonce: <script{tag}>"
        );
    }

    Ok(())
}

// The super-admin area answers guests with a 404 so they can't tell which pages exist; that page is protected like
// every other one.
#[laravel::test]
async fn the_404_guests_get_for_the_super_admin_area_carries_the_headers(app: Application) -> laravel::Result<()> {
    for path in ["/super-admin/modules", "/super-admin/gibt-es-nicht"] {
        let response = app.get(path).await;

        let policy = response
            .header("content-security-policy")
            .expect("a Content-Security-Policy")
            .to_owned();
        let start = policy.find("'nonce-").expect("a nonce") + "'nonce-".len();
        let nonce = &policy[start..start + policy[start..].find('\'').expect("the nonce's end")];
        response
            .assert_not_found()
            .assert_header("cache-control", "no-store")
            .assert_header("x-frame-options", "DENY")
            .assert_see(&format!(r#"<meta property="csp-nonce" nonce="{nonce}">"#));
    }

    Ok(())
}

// The page of a sign-in link reads the token from the fragment: it sends no referrer and loads nothing from another
// host, so the address with the token leaks nowhere, also not through a script or font of someone else.
#[laravel::test(app = app::testing::working)]
async fn the_sign_in_link_page_sends_no_referrer_and_loads_nothing_from_elsewhere(
    app: Application,
) -> laravel::Result<()> {
    MailStatus::passed_test().await?;
    Methods::current()
        .await?
        .with_magic_link(MagicLink::WithSecondFactor)
        .save_without_sudo()
        .await?;
    let response = app.get("/magic-link").await;

    response.assert_ok().assert_header("referrer-policy", "no-referrer");
    let policy = response
        .header("content-security-policy")
        .unwrap_or_default()
        .to_owned();
    let hosts: Vec<&str> = policy
        .split([' ', ';'])
        .filter(|source| source.contains("://") && !source.starts_with("http://localhost/"))
        .collect();
    assert_eq!(hosts, Vec::<&str>::new(), "{policy}");
    let html = response.text();
    for attribute in ["src=\"http", "href=\"http", "src=\"//", "href=\"//"] {
        assert!(!html.contains(attribute), "{attribute} in {html}");
    }

    Ok(())
}
