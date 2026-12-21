//! Query budgets: how many queries a page or an MCP call runs of its own, on a second visit.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use laravel::Application;
use laravel::testing::MakesHttpRequests;

use super::count_queries;
#[cfg(feature = "mcp")]
use super::mcp;
use crate::models::User;

/// The queries of a second visit that accepts `accept`: the first stores what a first visit stores, such as a switch's
/// default or the module `me` last used. `me` comes from the database before each visit, as a signed-in visitor's
/// session reads them anew, so the second doesn't write again what the first already stored. The session's own read
/// isn't the page's.
async fn queries_of(
    app: &Application,
    queries: &Arc<AtomicUsize>,
    me: Option<&User>,
    path: &str,
    accept: &str,
) -> usize {
    for _ in 0..2 {
        let fresh = match me {
            Some(me) => User::find(me.id).await.ok().flatten(),
            None => None,
        };
        assert_eq!(
            fresh.is_some(),
            me.is_some(),
            "{path}: the visitor is no longer in the database"
        );
        queries.swap(0, Ordering::SeqCst);
        let request = app.get(path).header("accept", accept);
        let response = match &fresh {
            Some(me) => request.acting_as(me).await,
            None => request.await,
        };
        assert!(response.status().is_success(), "{path}: {}", response.status());
    }

    queries.swap(0, Ordering::SeqCst) - super::SESSION_READ
}

/// Holds each page to its budget, as a second visit by `me` counts it.
///
/// # Panics
///
/// When a page doesn't answer with success, or any is off its budget: naming every such page at once.
pub async fn assert_budgets(app: &Application, me: Option<&User>, budgets: &[(&str, usize)]) {
    assert_budgets_accepting(app, me, "text/html", budgets).await;
}

/// Holds each address to its budget when a script asks it for JSON, which brings no frame.
///
/// # Panics
///
/// As [`assert_budgets`].
pub async fn assert_json_budgets(app: &Application, me: Option<&User>, budgets: &[(&str, usize)]) {
    assert_budgets_accepting(app, me, "application/json", budgets).await;
}

async fn assert_budgets_accepting(app: &Application, me: Option<&User>, accept: &str, budgets: &[(&str, usize)]) {
    let queries = count_queries();
    let mut off = Vec::new();
    for &(path, budget) in budgets {
        let used = queries_of(app, &queries, me, path, accept).await;
        if used != budget {
            off.push(format!("{path}: {used} queries, budget {budget}"));
        }
    }

    assert!(off.is_empty(), "\n{}", off.join("\n"));
}

/// Holds each MCP call to its budget, counted as [`assert_budgets`] counts a page's.
///
/// # Panics
///
/// When a call fails, or any is off its budget: naming every such call at once.
#[cfg(feature = "mcp")]
pub async fn assert_mcp_budgets<const N: usize>(
    app: &Application,
    token: &str,
    budgets: [(&str, serde_json::Value, usize); N],
) {
    let queries = count_queries();
    let mut off = Vec::new();
    for (method, params, budget) in budgets {
        let mut used = 0;
        for _ in 0..2 {
            queries.swap(0, Ordering::SeqCst);
            let answer = mcp(app, token, method, params.clone()).await.json();
            assert!(
                answer.get("error").is_none() && answer["result"]["isError"] != true,
                "{params}: {answer}"
            );
            used = queries.swap(0, Ordering::SeqCst);
        }
        if used != budget {
            off.push(format!("{method} {params}: {used} queries, budget {budget}"));
        }
    }

    assert!(off.is_empty(), "\n{}", off.join("\n"));
}
