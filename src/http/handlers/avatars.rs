use laravel::prelude::*;
use laravel::storage;

use crate::avatar;

pub async fn show(Params(name): Params<String>) -> laravel::Result<Response> {
    // Only names this application gave out, never a way into another directory...
    if !name
        .strip_suffix(".webp")
        .is_some_and(|stem| !stem.is_empty() && stem.chars().all(|c| c.is_ascii_alphanumeric()))
    {
        return Err(laravel::abort(404));
    }

    // A new picture gets a new name, so a browser may keep this one for good, but only for its own user...
    Ok(storage::response(&avatar::path(&name))?
        .content_type("image/webp")
        .with_header("cache-control", "private, max-age=31536000, immutable"))
}
