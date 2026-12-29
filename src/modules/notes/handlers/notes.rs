use laravel::inertia;
use laravel::prelude::*;
use laravel::time::Timestamp;
use laravel_rust_support::text;
use laravel_rust_wayfinder::Page;
use serde::Serialize;
use ts_rs::TS;

use crate::actions::notes::{self, ChangedNote, NoteFilter, WrittenNote};
use crate::http::listing::Pages;
use crate::http::toast::Toast;
use crate::models::{Note, User};

/// The notes, one page of them.
#[derive(Page)]
#[page("notes/Index")]
struct Index {
    notes: Vec<ListedNote>,
    pages: Pages,
    query: NarrowedNotes,
    create: String,
}

#[laravel_rust_wayfinder::typescript]
#[derive(Serialize)]
struct ListedNote {
    title: String,
    /// Who wrote it, while their account exists.
    author: Option<String>,
    updated_at: Timestamp,
    href: String,
}

/// How the list is narrowed, as the URL says.
#[derive(Serialize, TS)]
struct NarrowedNotes {
    search: Option<String>,
}

/// The form for a new note, or one that exists.
#[derive(Page)]
#[page("notes/Form")]
struct Form {
    note: Option<EditedNote>,
    action: String,
    back: String,
}

/// A note as the form edits one.
#[derive(Serialize, TS)]
struct EditedNote {
    title: String,
    body: Option<String>,
    destroy: String,
}

pub async fn index(Query(filter): Query<NoteFilter>) -> laravel::Result<inertia::Page> {
    let (pages, found) = Pages::of(notes::page(&filter).await?)?;

    let mut listed = Vec::new();
    for note in found {
        listed.push(ListedNote {
            author: note.author.as_ref().map(|author| author.name.clone()),
            href: route!(edit, &note)?,
            title: note.title,
            updated_at: note.updated_at,
        });
    }

    Ok(Index {
        notes: listed,
        pages,
        query: NarrowedNotes { search: filter.search },
        create: route!(create)?,
    }
    .render())
}

pub async fn create() -> laravel::Result<inertia::Page> {
    Ok(Form {
        note: None,
        action: route!(store)?,
        back: route!(index)?,
    }
    .render())
}

pub async fn store(
    Authenticated(me): Authenticated<User>,
    Valid(written): Valid<WrittenNote>,
) -> laravel::Result<Redirect> {
    notes::create(Some(me.id), written).await?;

    Toast::success(text!("Note created.")).flash()?;

    Ok(redirect!(index))
}

pub async fn edit(note: Note) -> laravel::Result<inertia::Page> {
    let action = route!(update, &note)?;

    Ok(Form {
        note: Some(EditedNote {
            destroy: route!(destroy, &note)?,
            title: note.title,
            body: note.body,
        }),
        action,
        back: route!(index)?,
    }
    .render())
}

pub async fn update(note: Note, Valid(changes): Valid<ChangedNote>) -> laravel::Result<Redirect> {
    notes::update(&note, changes).await?;

    Toast::success(text!("Note saved.")).flash()?;

    Ok(redirect!(index))
}

pub async fn destroy(note: Note) -> laravel::Result<Redirect> {
    notes::delete(note).await?;

    Toast::success(text!("Note deleted.")).flash()?;

    Ok(redirect!(index))
}
