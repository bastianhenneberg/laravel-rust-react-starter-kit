use laravel_rust_security_headers::{ContentSecurityPolicy, Directive, SecurityHeadersServiceProvider, Source};

/// Sonner 2 adds its stylesheet as a `<style>` without a nonce.
///
/// It appends the element empty and fills it afterwards, so the browser checks it twice: once with no text, once with
/// Sonner's CSS. These two hashes allow exactly those two texts and nothing else;
/// `resources/js/tests/lib/sonner-csp.test.ts` computes them from the installed Sonner and fails when an update changes
/// its CSS.
pub const SONNER_STYLES: &str = "StEaX+se6YS7pqjzrzMIA0KaX9zF/8zAhvQXZAe5epY=";
pub const EMPTY_STYLE: &str = "47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU=";

pub fn provider() -> SecurityHeadersServiceProvider {
    SecurityHeadersServiceProvider::new()
        .content_security_policy(
            ContentSecurityPolicy::strict()
                .allow(Directive::StyleSrc, Source::sha256(SONNER_STYLES))
                .allow(Directive::StyleSrc, Source::sha256(EMPTY_STYLE))
                // The crop dialog shows the chosen picture through `URL.createObjectURL`. Only a script of this page,
                // which the nonce allowed, can make such a URL, so `blob:` lets in nothing from elsewhere; a `data:`
                // URL instead would hold the whole photo a third larger as text.
                .allow(Directive::ImgSrc, Source::Blob),
        )
        .report_violations()
}
