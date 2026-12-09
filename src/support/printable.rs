use laravel::validation::{Field, RuleError, ValidationRule};
use unicode_general_category::{GeneralCategory, get_general_category};

/// The error of [`Printable`]. Translate it by this text.
pub const CONTROL_CHARACTERS: &str = "The :attribute field can't contain control or invisible characters.";

/// Text without control characters, such as NUL or a line break, which nobody types into a name or an address and
/// which the database partly refuses, nor format characters, such as a right-to-left override or a zero width space,
/// which turn a name around or hide in it on an administrator's page. Refused as a field error rather than failing on
/// the way into the database.
pub struct Printable;

impl ValidationRule for Printable {
    fn validate(&self, field: &Field<'_>) -> impl Future<Output = Result<(), RuleError>> {
        std::future::ready(match field.value.and_then(|value| value.as_str()) {
            Some(text) if text.chars().any(is_unprintable) => Err(field.reject(CONTROL_CHARACTERS)),
            _ => Ok(()),
        })
    }
}

/// Text of several lines, such as a note or a description: [`Printable`], except for the line breaks and tabs such a
/// text is made of.
pub struct PrintableLines;

impl ValidationRule for PrintableLines {
    fn validate(&self, field: &Field<'_>) -> impl Future<Output = Result<(), RuleError>> {
        std::future::ready(match field.value.and_then(|value| value.as_str()) {
            Some(text)
                if text
                    .chars()
                    .any(|character| is_unprintable(character) && !is_layout(character)) =>
            {
                Err(field.reject(CONTROL_CHARACTERS))
            }
            _ => Ok(()),
        })
    }
}

fn is_layout(character: char) -> bool {
    matches!(character, '\n' | '\r' | '\t')
}

// The zero width joiner and non-joiner are format characters too, yet Persian and Indic names and emoji need them, as
// Unicode's identifiers (UAX #31) allow them...
fn is_unprintable(character: char) -> bool {
    character.is_control()
        || (get_general_category(character) == GeneralCategory::Format && !matches!(character, '\u{200C}' | '\u{200D}'))
}
