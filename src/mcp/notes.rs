//! The example module's notes, as their pages keep them. The area reaches them only while the module is switched
//! on, for who holds the right to keep notes.

use laravel::lang;
use laravel::validation::Validate;
use laravel_rust_mcp_access::{Called, Effect, McpRequest, Tool, arguments};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::{Actor, Area, object};
use crate::actions::notes::{self, ChangedNote, NoteFilter, WrittenNote};
use crate::models::Note;

/// Which note a tool works on.
#[derive(Deserialize, Validate)]
struct Chosen {
    #[validate(required)]
    note: Option<i64>,
}

/// The note the tool works on, found before its changes are read: an unknown one is not found, whatever came with it.
async fn chosen(input: &Value) -> laravel::Result<Note> {
    let chosen: Chosen = arguments(input.clone()).await?;

    Note::query()
        .with(Note::author)
        .find(chosen.note.unwrap_or_default())
        .await?
        .ok_or_else(|| laravel::abort(404))
}

fn described(note: &Note) -> Value {
    json!({
        "id": note.id,
        "title": note.title,
        "body": note.body,
        "author": note.author.as_ref().map(|author| author.name.clone()),
        "created_at": note.created_at,
        "updated_at": note.updated_at,
    })
}

fn note_schema() -> Value {
    json!({
        "type": "object",
        "properties": { "note": { "type": "integer" } },
        "required": ["note"],
    })
}

fn written_schema(existing: bool) -> Value {
    let mut schema = json!({
        "type": "object",
        "properties": {
            "title": { "type": "string", "maxLength": 200 },
            "body": { "type": ["string", "null"], "maxLength": 10000 },
        },
        "required": ["title"],
    });
    if existing {
        schema["properties"]["note"] = json!({ "type": "integer" });
        schema["required"] = json!(["note"]);
    }

    schema
}

pub struct List;

impl Tool<Actor> for List {
    fn name(&self) -> &'static str {
        "notes_list"
    }

    fn area(&self) -> Area {
        Area::Notes
    }

    fn effect(&self) -> Effect {
        Effect::Reads
    }

    fn description(&self, _: &Actor) -> String {
        lang::get!(
            "Notes a page at a time (25 per page), the latest change first, with ID, title, text and author. Filter: \
             search in title and text."
        )
    }

    fn input_schema(&self) -> Map<String, Value> {
        object(json!({
            "type": "object",
            "properties": {
                "search": { "type": "string", "maxLength": 255 },
                "page": { "type": "integer", "minimum": 1 },
            },
        }))
    }

    fn call<'a>(&'a self, _: &'a Actor, input: Value, _: &'a McpRequest) -> Called<'a> {
        Box::pin(async move {
            let mut filter: NoteFilter = arguments(input).await?;
            filter.page = Some(filter.page.unwrap_or(1));
            let found = notes::page(&filter).await?;
            let listed: Vec<Value> = found.items().iter().map(described).collect();

            Ok(json!({ "notes": listed, "page": found.current_page(), "last_page": found.last_page() }))
        })
    }
}

pub struct Get;

impl Tool<Actor> for Get {
    fn name(&self) -> &'static str {
        "notes_get"
    }

    fn area(&self) -> Area {
        Area::Notes
    }

    fn effect(&self) -> Effect {
        Effect::Reads
    }

    fn description(&self, _: &Actor) -> String {
        lang::get!("One note by its ID, with title, text, author and when it was written and last changed.")
    }

    fn input_schema(&self) -> Map<String, Value> {
        object(note_schema())
    }

    fn call<'a>(&'a self, _: &'a Actor, input: Value, _: &'a McpRequest) -> Called<'a> {
        Box::pin(async move { Ok(described(&chosen(&input).await?)) })
    }
}

pub struct Create;

impl Tool<Actor> for Create {
    fn name(&self) -> &'static str {
        "notes_create"
    }

    fn area(&self) -> Area {
        Area::Notes
    }

    fn effect(&self) -> Effect {
        Effect::Creates
    }

    fn description(&self, _: &Actor) -> String {
        lang::get!("Writes a note with a title and an optional text.")
    }

    fn input_schema(&self) -> Map<String, Value> {
        object(written_schema(false))
    }

    fn call<'a>(&'a self, me: &'a Actor, input: Value, _: &'a McpRequest) -> Called<'a> {
        Box::pin(async move {
            let author = match me {
                Actor::User(user) => Some(user.id),
                Actor::Service(_) => None,
            };
            let note = notes::create(author, arguments::<WrittenNote>(input).await?).await?;
            let note = chosen(&json!({ "note": note.id })).await?;

            Ok(json!({ "message": lang::get!("Note created."), "note": described(&note) }))
        })
    }
}

pub struct Update;

impl Tool<Actor> for Update {
    fn name(&self) -> &'static str {
        "notes_update"
    }

    fn area(&self) -> Area {
        Area::Notes
    }

    fn effect(&self) -> Effect {
        Effect::Updates
    }

    fn description(&self, _: &Actor) -> String {
        lang::get!("Changes a note's title and text. What you leave out stays as it is; an empty text is removed.")
    }

    fn input_schema(&self) -> Map<String, Value> {
        object(written_schema(true))
    }

    fn call<'a>(&'a self, _: &'a Actor, input: Value, _: &'a McpRequest) -> Called<'a> {
        Box::pin(async move {
            let note = chosen(&input).await?;
            notes::update(&note, arguments::<ChangedNote>(input).await?).await?;
            let note = chosen(&json!({ "note": note.id })).await?;

            Ok(json!({ "message": lang::get!("Note saved."), "note": described(&note) }))
        })
    }
}

pub struct Delete;

impl Tool<Actor> for Delete {
    fn name(&self) -> &'static str {
        "notes_delete"
    }

    fn area(&self) -> Area {
        Area::Notes
    }

    fn effect(&self) -> Effect {
        Effect::Deletes
    }

    fn description(&self, _: &Actor) -> String {
        lang::get!("Deletes a note for everyone.")
    }

    fn input_schema(&self) -> Map<String, Value> {
        object(note_schema())
    }

    fn call<'a>(&'a self, _: &'a Actor, input: Value, _: &'a McpRequest) -> Called<'a> {
        Box::pin(async move {
            notes::delete(chosen(&input).await?).await?;

            Ok(json!({ "message": lang::get!("Note deleted.") }))
        })
    }
}
