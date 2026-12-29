//! Notes, written, changed and deleted the same way by their pages and their MCP tools.
//!
//! Each change and its entry in the audit log are one transaction: neither stays without the other.

use laravel::db;
use laravel::model::{create, update};
use laravel::pagination::Paginator;
use laravel::validation::Sometimes;

use crate::models::Note;
use crate::support::printable::{Printable, PrintableLines};

/// Notes on one page of the list.
pub const PER_PAGE: u64 = 25;

/// A new note, as its form and its MCP tool write one.
#[laravel::input]
#[validate(authenticated)]
#[derive(Debug)]
pub struct WrittenNote {
    #[validate(required, max_length(200), Printable)]
    pub title: String,
    #[validate(max_length(10000), PrintableLines)]
    pub body: Option<String>,
}

/// What changes about a note. The form sends only what its user changed, so whatever someone else changed while it was
/// open stays as they left it.
#[laravel::input]
#[validate(authenticated)]
#[derive(Debug)]
pub struct ChangedNote {
    /// Left out, the title stays as it is.
    #[validate(required, max_length(200), Printable)]
    pub title: Sometimes<String>,
    /// Left out, the text stays as it is; sent empty, it goes.
    #[validate(max_length(10000), PrintableLines)]
    pub body: Sometimes<Option<String>>,
}

#[laravel::query]
#[derive(Debug, Default)]
pub struct NoteFilter {
    #[validate(max_length(255), Printable)]
    pub search: Option<String>,
    #[validate(min_value(1))]
    pub page: Option<u64>,
}

/// One page of the notes, the latest change first, narrowed to those whose title or text holds `filter`'s search.
pub async fn page(filter: &NoteFilter) -> laravel::Result<Paginator<Note>> {
    let mut query = Note::query().with(Note::author);
    if let Some(term) = filter.search.as_deref().map(str::trim).filter(|term| !term.is_empty()) {
        query = query.filter(Note::title.contains(term) | Note::body.contains(term));
    }

    query
        .order_by(Note::updated_at.desc())
        .order_by(Note::id.desc())
        .paginate(PER_PAGE)
        .page(filter.page)
        .await
}

/// Writes the note, by `author` when a user writes it rather than a service account.
pub async fn create(author: Option<i64>, written: WrittenNote) -> laravel::Result<Note> {
    db::transaction(async |_| {
        create!(Note {
            title: written.title,
            body: text(written.body),
            created_by: author,
        })
        .await
    })
    .await
}

/// Saves `changes` to `note` as it stands by now, not as the request read it: of two saves at once, the later one keeps
/// what the earlier one changed.
pub async fn update(note: &Note, changes: ChangedNote) -> laravel::Result<()> {
    db::transaction(async |_| {
        let mut held = Note::query()
            .filter(Note::id.eq(note.id))
            .lock_for_update()
            .first_or_fail()
            .await?;
        let title = match changes.title {
            Sometimes::Present(title) => title,
            Sometimes::Missing => held.title.clone(),
        };
        let body = match changes.body {
            Sometimes::Present(body) => text(body),
            Sometimes::Missing => held.body.clone(),
        };

        update!(held { title, body }).await
    })
    .await
}

pub async fn delete(note: Note) -> laravel::Result<()> {
    db::transaction(async |_| note.delete().await).await
}

// An emptied text field means no text, not an empty one.
fn text(body: Option<String>) -> Option<String> {
    body.filter(|body| !body.trim().is_empty())
}
