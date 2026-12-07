use laravel::model::{BelongsTo, Faker, IntoCreate, create, factory, model};
use laravel::time::Timestamp;

use crate::models::User;

/// A note of the team, the record of the example module: whoever may keep notes reads and changes all of them.
#[model]
pub struct Note {
    pub id: i64,
    pub title: String,
    pub body: Option<String>,
    /// Who wrote it, while their account exists.
    pub created_by: Option<i64>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to(foreign_key = "created_by")]
    pub author: BelongsTo<Option<User>>,
}

#[factory(Note)]
pub struct NoteFactory;

impl NoteFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Note> {
        create!(Note {
            title: fake.sentence(),
            body: Some(fake.paragraph()),
        })
    }
}
