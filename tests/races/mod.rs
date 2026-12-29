//! Races on a database of its own, where requests at the same moment run on connections of their own: one side holds a
//! lock until the other side's requests answer or wait as well.

use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};

use laravel::db::{self, AssertSqlSafe};
use laravel::testing::prelude::*;

/// The test application without a copy of the database, whose connection makes and drops each race's own.
pub fn database_server() -> Application {
    app::testing::settings().create()
}

/// Runs `race` with the test application on a database of its own, where requests at the same moment run on
/// connections of their own, and drops it afterwards, whatever the race did.
pub async fn on_fresh_database(
    name: &str,
    race: impl AsyncFnOnce(&Application) -> laravel::Result<()>,
) -> laravel::Result<()> {
    let name = format!("{name}_{}", std::process::id());
    let own = app::testing::on_own_database(&name).await?;
    let raced = own.scope(async || race(&own).await).await;
    app::testing::drop_database(&name).await?;

    raced
}

/// Where a race stands, for its sides to take turns: the first holds a lock and is waited for, then the requests of
/// the second side come.
pub struct Race {
    pub holding: Step,
    pub waited_for: Step,
    /// The second side's requests that haven't answered yet.
    under_way: AtomicI64,
}

impl Race {
    pub fn with_second_side(requests: i64) -> Self {
        Self {
            holding: Step::default(),
            waited_for: Step::default(),
            under_way: AtomicI64::new(requests),
        }
    }

    pub async fn second_side<T>(&self, request: impl Future<Output = T>) -> T {
        let answered = request.await;
        self.under_way.fetch_sub(1, Ordering::SeqCst);

        answered
    }

    /// Whether each of the second side's requests has answered or waits for a lock, besides the first side's one.
    fn is_settled(&self, waiting: i64) -> bool {
        waiting == 1 + self.under_way.load(Ordering::SeqCst)
    }
}

#[derive(Default)]
pub struct Step(AtomicBool);

impl Step {
    pub fn set(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    fn is_done(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }

    /// Fails when the step isn't done within five seconds, rather than waiting for a race that went another way.
    pub async fn wait(&self) -> laravel::Result<()> {
        for _ in 0..250 {
            if self.is_done() {
                return Ok(());
            }
            laravel::task::sleep(20.milliseconds()).await;
        }

        Err(laravel::Error::msg(
            "the other side of the race didn't come within five seconds",
        ))
    }
}

/// Holds what `lock` locks until each request of the race's second side has answered or waits as well. Tells the race
/// once it holds the lock, and once the first statement waits for it; checks every 20 milliseconds and fails when the
/// race doesn't settle within five seconds.
pub async fn hold_until(lock: &str, race: &Race) -> laravel::Result<()> {
    hold_after(
        async || {
            db::default_connection()?
                .query(AssertSqlSafe(lock))
                .unprepared()
                .await?;
            Ok(())
        },
        race,
    )
    .await
}

/// As [`hold_until`], with a `change` made through the app's own code, which takes the locks it takes there.
pub async fn hold_after(change: impl AsyncFnOnce() -> laravel::Result<()>, race: &Race) -> laravel::Result<()> {
    db::transaction(async |_| {
        change().await?;
        race.holding.set();
        for _ in 0..250 {
            let waiting = app::testing::statements_waiting_for_a_lock().await?;
            if waiting > 0 {
                race.waited_for.set();
            }
            if race.waited_for.is_done() && race.is_settled(waiting) {
                return Ok(());
            }
            laravel::task::sleep(20.milliseconds()).await;
        }

        Err(laravel::Error::msg("the race didn't settle within five seconds"))
    })
    .await
}
