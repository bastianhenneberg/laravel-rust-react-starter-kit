//! Debug mode shows a failing request's source, configuration and stack to whoever sent it: an installation outside
//! `local` and `testing` doesn't boot with it, and says why.

use laravel::crypt::{Cipher, Encrypter};
use laravel::testing::prelude::*;

fn installed(environment: &str, debug: &str) -> Application {
    app::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_envs([
            ("APP_ENV", environment),
            ("APP_DEBUG", debug),
            ("APP_KEY", &Encrypter::generate_key(Cipher::Aes256Cbc)),
            ("CACHE_STORE", "database"),
            ("SESSION_DRIVER", "database"),
        ])
        .create()
}

#[tokio::test]
async fn only_local_and_testing_boot_in_debug_mode() {
    for environment in ["production", "staging"] {
        let refused = installed(environment, "true").boot().await.unwrap_err().to_string();
        assert!(refused.contains("APP_DEBUG"), "{environment}: {refused}");

        installed(environment, "false").boot().await.unwrap();
    }

    for environment in ["local", "testing"] {
        installed(environment, "true").boot().await.unwrap();
    }
}
