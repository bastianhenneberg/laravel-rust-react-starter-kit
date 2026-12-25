//! The refusals the framework renders outside every page, in the visitor's language: the 404 of an address without a
//! route and, in a build with tenants, the 404 of a host no tenant answers at and the 503 of a suspended tenant. A JSON
//! client keeps the framework's answer, and a page that something rendered passes as it is.

use app::testing::PageTexts;
use laravel::testing::TestRequest;
#[cfg(feature = "tenancy")]
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;

const NOT_FOUND: [(&str, &str); 2] = [("de", "Diese Seite gibt es nicht."), ("en", "This page doesn't exist.")];

/// The same request, once with the language in `Accept-Language` and once in the cookie the language menu sets.
fn in_language(request: impl Fn() -> TestRequest, language: &str) -> [TestRequest; 2] {
    [
        request().header("accept-language", language),
        request()
            .header("accept-language", if language == "de" { "en" } else { "de" })
            .header("cookie", format!("locale={language}")),
    ]
}

/// The page's text, its apostrophes as the template escapes them read as such.
#[cfg(feature = "tenancy")]
fn said(page: &TestResponse) -> String {
    page.text().replace("&#039;", "'")
}

#[laravel::test]
async fn an_address_without_a_route_is_refused_in_the_visitors_language(app: Application) -> laravel::Result<()> {
    for (language, says) in NOT_FOUND {
        for request in in_language(|| app.get("/nothing-here"), language) {
            let refused = request.await;
            refused
                .assert_not_found()
                .assert_inertia()
                .component("Error")
                .equals("locale", language)
                .says("This page doesn't exist.", says);
        }
    }
    app.get("/nothing-here")
        .header("accept", "application/json")
        .header("accept-language", "de")
        .await
        .assert_not_found()
        .assert_json_path("message", json!("Not Found"));
    app.get("/login")
        .header("accept-language", "de")
        .await
        .assert_ok()
        .assert_inertia()
        .component("vendor/authentication/Login");

    Ok(())
}

#[cfg(feature = "tenancy")]
#[laravel::test]
async fn a_host_without_a_tenant_and_a_suspended_tenant_are_refused_in_the_visitors_language(
    app: Application,
) -> laravel::Result<()> {
    use laravel::model::create;
    use laravel::time::Timestamp;
    use laravel_rust_multi_tenant::{DomainKind, Tenant, TenantDomain, TenantStatus};

    let halted = create!(Tenant {
        slug: "halt",
        name: "Halt",
        status: TenantStatus::Suspended,
        database: "no_database_halt",
        db_username: "no_role_halt",
        db_password: "unused",
    })
    .await?;
    create!(TenantDomain {
        tenant_id: halted.id,
        host: "halt.localhost",
        kind: DomainKind::Subdomain,
        is_primary: true,
        verified_at: Some(Timestamp::now()),
    })
    .await?;
    let unavailable = [
        ("de", "Der Dienst ist gerade nicht erreichbar."),
        ("en", "The service is unavailable right now."),
    ];

    for ((language, not_found), (_, unavailable)) in NOT_FOUND.into_iter().zip(unavailable) {
        for request in in_language(|| app.get("/login").header("host", "nobody.localhost"), language) {
            let refused = request.await;
            refused.assert_not_found();
            assert!(said(&refused).contains(not_found), "{language}: {}", refused.text());
        }
        for request in in_language(|| app.get("/login").header("host", "halt.localhost"), language) {
            let refused = request.await;
            refused.assert_status(503);
            assert!(said(&refused).contains(unavailable), "{language}: {}", refused.text());
        }
    }
    for host in ["nobody.localhost", "halt.localhost"] {
        let refused = app
            .get("/login")
            .header("host", host)
            .header("accept", "application/json")
            .header("accept-language", "de")
            .await;
        assert!(refused.json()["message"].is_string(), "{host}: {}", refused.text());
    }

    Ok(())
}
