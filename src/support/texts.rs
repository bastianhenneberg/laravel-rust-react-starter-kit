use laravel::lang;

/// The text the app has under `key` in the current language, or in the one it falls back to.
pub fn find(key: &str) -> Option<String> {
    let text = lang::get!(key);

    (text != key).then_some(text)
}
