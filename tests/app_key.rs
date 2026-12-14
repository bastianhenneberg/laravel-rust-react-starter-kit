//! An installation without an `APP_KEY` that works doesn't boot, so `/up`, which a deploy trusts, doesn't vouch for
//! it; a fresh checkout still boots to run `key:generate`.

use laravel::crypt::{Cipher, Encrypter};
use laravel::testing::prelude::*;

/// The app as a server runs it, with nothing the tests change about it but the key, the place of `.env`, and stores
/// production accepts; debug mode off, whatever a local `.env` says.
fn installed(environment: &str, key: &str) -> Application {
    app::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_envs([
            ("APP_ENV", environment),
            ("APP_DEBUG", "false"),
            ("APP_KEY", key),
            ("CACHE_STORE", "database"),
            ("SESSION_DRIVER", "database"),
        ])
        .create()
}

#[tokio::test]
async fn only_a_key_that_works_boots_an_installation() {
    let sixteen_bytes = "base64:AAAAAAAAAAAAAAAAAAAAAA==";
    for (environment, key) in [
        ("production", ""),
        ("production", "base64:"),
        ("production", "short"),
        ("production", sixteen_bytes),
        ("staging", ""),
    ] {
        assert!(
            installed(environment, key).boot().await.is_err(),
            "{environment} with `{key}`"
        );
    }

    let key = Encrypter::generate_key(Cipher::Aes256Cbc);
    installed("production", &key).boot().await.unwrap();
    installed("local", "").boot().await.unwrap();
}
