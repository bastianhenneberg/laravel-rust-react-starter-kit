use std::fmt;
use std::str::FromStr;

use laravel::config::session::{Driver, Session};
use laravel::config::{self, Env};

/// Signing an account out on every device finds its sessions in the database, and a new MCP token or new recovery
/// codes wait in the session for the page that shows them. So sessions live in the database, encrypted: unset, that
/// is what they get, and any other setting refuses to start the app rather than fail at the first sign-out or leave
/// a token readable in the `sessions` table. Only a build for the test suite may keep them in memory.
#[config::section]
fn session(env: &Env) -> Session {
    let mut session = Session::from_env(env);

    if !kept_in_memory_for_tests(env, &session) {
        let _: Option<InDatabase> = env.get("SESSION_DRIVER");
        session.driver = Driver::Database;
    }
    let _: Option<Encrypted> = env.get("SESSION_ENCRYPT");
    session.encrypt = true;

    session
}

/// The test suite keeps sessions in memory, which stores nothing. The program that ships doesn't know that exception:
/// there, signing out on every device would quietly do nothing.
#[cfg(feature = "testing")]
fn kept_in_memory_for_tests(env: &Env, session: &Session) -> bool {
    use laravel::config::app::Environment;

    env.get::<Environment>("APP_ENV") == Some(Environment::Testing) && session.driver == Driver::Memory
}

#[cfg(not(feature = "testing"))]
fn kept_in_memory_for_tests(_: &Env, _: &Session) -> bool {
    false
}

/// `SESSION_DRIVER` as this app takes it: `database` only.
struct InDatabase;

impl FromStr for InDatabase {
    type Err = Refused;

    fn from_str(driver: &str) -> Result<Self, Self::Err> {
        match driver.parse::<Driver>() {
            Ok(Driver::Database) => Ok(Self),
            _ => Err(Refused(
                "this app needs `database`, as signing an account out on every device finds its sessions there",
            )),
        }
    }
}

/// `SESSION_ENCRYPT` as this app takes it: on only.
struct Encrypted;

impl FromStr for Encrypted {
    type Err = Refused;

    fn from_str(encrypt: &str) -> Result<Self, Self::Err> {
        match encrypt {
            "true" => Ok(Self),
            _ => Err(Refused(
                "this app needs `true`, as a new MCP token or new recovery codes wait in the session until shown",
            )),
        }
    }
}

struct Refused(&'static str);

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(vars: &[(&str, &str)]) -> (Session, Result<(), String>) {
        let env = Env::from_iter(vars.iter().copied());
        let session = session(&env);

        (session, env.validate().map_err(|error| error.to_string()))
    }

    #[test]
    fn unset_sessions_live_in_the_database_encrypted() {
        let (session, valid) = read(&[]);

        assert_eq!(session.driver, Driver::Database);
        assert!(session.encrypt);
        assert_eq!(valid, Ok(()));
    }

    #[test]
    fn the_settings_the_app_needs_are_taken_however_they_are_spelled() {
        let (session, valid) = read(&[("SESSION_DRIVER", "Database"), ("SESSION_ENCRYPT", "yes")]);

        assert_eq!(session.driver, Driver::Database);
        assert_eq!(valid, Ok(()));
    }

    #[test]
    fn another_driver_refuses_to_start_and_says_which_variable() {
        for driver in ["cookie", "file", "redis", "memory"] {
            let (_, valid) = read(&[("SESSION_DRIVER", driver)]);

            let error = valid.unwrap_err();
            assert!(
                error.contains(&format!(
                    "`SESSION_DRIVER` is set to `{driver}`, which is invalid: this app needs `database`"
                )),
                "{error}"
            );
        }
    }

    #[test]
    fn unencrypted_sessions_refuse_to_start_and_say_which_variable() {
        let (_, valid) = read(&[("SESSION_ENCRYPT", "false")]);

        let error = valid.unwrap_err();
        assert!(
            error.contains("`SESSION_ENCRYPT` is set to `false`, which is invalid: this app needs `true`"),
            "{error}"
        );
    }

    #[test]
    fn the_test_suite_may_keep_sessions_in_memory() {
        let (session, valid) = read(&[("APP_ENV", "testing"), ("SESSION_DRIVER", "memory")]);

        assert_eq!(session.driver, Driver::Memory);
        assert_eq!(valid, Ok(()));
    }
}
