//! The English texts the app names in one place and says in another, such as a menu entry's title or a toast.

use laravel::lang;
use serde::Serialize;

/// An English text of the app, which is the key of its translation; a page gets it as it is and translates it.
///
/// Only [`text!`] makes one, so `resources/js/tests/translations.test.ts` finds each where it is spelled, however many
/// functions hand it on from there.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct Text(&'static str);

impl Text {
    /// What [`text!`] expands to; call the macro instead.
    #[doc(hidden)]
    pub const fn spelled(english: &'static str) -> Self {
        assert!(
            !is_dotted_key(english),
            "a text is spelled in English, not named by a key"
        );

        Self(english)
    }

    pub const fn english(self) -> &'static str {
        self.0
    }

    /// The text in the language of the request.
    pub fn translated(self) -> String {
        lang::get!(self.english())
    }
}

/// Spells a [`Text`] in English: `text!("Profile")`. A key such as `app.profile.title` doesn't compile.
macro_rules! text {
    ($english:literal) => {{
        // Named, because `cargo check` leaves the assertion in a `const { ... }` block to the build.
        const TEXT: $crate::text::Text = $crate::text::Text::spelled($english);
        TEXT
    }};
}
pub(crate) use text;

/// Whether `text` has the form of a key by name, `app.profile.title`: words of lowercase letters, digits, `_` and `-`
/// with dots between them.
const fn is_dotted_key(text: &str) -> bool {
    let bytes = text.as_bytes();
    let mut has_dot = false;
    let mut at = 0;
    while at < bytes.len() {
        match bytes[at] {
            b'.' => has_dot = true,
            b'a'..=b'z' | b'0'..=b'9' | b'_' | b'-' => {}
            _ => return false,
        }
        at += 1;
    }

    has_dot
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_by_name_is_told_from_a_text() {
        for key in ["app.profile.title", "mcp-access.tokens.write", "a.b_2"] {
            assert!(is_dotted_key(key), "{key}");
        }
        for text in ["Profile", "hidden account", "Theme saved.", "email", ""] {
            assert!(!is_dotted_key(text), "{text}");
        }
    }
}
