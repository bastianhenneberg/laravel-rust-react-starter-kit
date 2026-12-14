//! What a list the server sorts, filters and pages hands its `DataTable`: the sorting it applied and its pages.
//!
//! Every list keeps the state in the URL, reads it with a `#[laravel::query]` struct, so a stale bookmark such as
//! `?sort=bogus` falls back to the default, and ends its order with the id, so rows keep their page.

use laravel::db::{Decode, Order};
use laravel::model::Column;
use laravel::pagination::Paginator;
use laravel::prelude::*;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Which way a list is sorted, as `direction` in the URL.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Enum, TS)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    #[default]
    Asc,
    Desc,
}

impl Direction {
    /// Orders by `column` this way.
    pub fn order<M, T: Decode>(self, column: Column<M, T>) -> Order {
        match self {
            Direction::Asc => column.asc(),
            Direction::Desc => column.desc(),
        }
    }
}

/// One page of a list, with the links to its neighbors keeping the filters and the sorting.
#[derive(Debug, Serialize, TS)]
pub struct Pages {
    pub current: u64,
    pub last: u64,
    pub total: u64,
    pub previous: Option<String>,
    pub next: Option<String>,
}

impl Pages {
    /// The pages of `found`, which must not lie beyond the last one: such a page is not found.
    pub fn of<T>(found: Paginator<T>) -> laravel::Result<(Self, Vec<T>)> {
        laravel::abort_if(found.current_page() > found.last_page(), 404)?;
        let found = found.with_query_string();
        let pages = Pages {
            current: found.current_page(),
            last: found.last_page(),
            total: found.total(),
            previous: found.previous_page_url(),
            next: found.next_page_url(),
        };

        Ok((pages, found.into_items()))
    }
}
