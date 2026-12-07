//! Profile pictures. An upload is only read for its pixels: they are drawn anew as a small square
//! WebP, so nothing else the file carried, such as where a photo was taken, is ever kept.

use std::io::Cursor;

use image::imageops::FilterType;
use image::{ImageFormat, ImageReader, Limits};
use laravel::model::update;
use laravel::prelude::*;
use laravel::queue::{Queueable, job};
use laravel::{storage, str};
use serde::{Serialize, Serializer};

use crate::http::handlers::avatars;
use crate::models::User;

const SIZE: u32 = 256;

/// Draws the picture to keep from an uploaded image, or `None` when it can't be read as one.
pub async fn render(upload: Vec<u8>) -> laravel::Result<Option<Vec<u8>>> {
    Ok(tokio::task::spawn_blocking(move || draw(&upload)).await?)
}

fn draw(upload: &[u8]) -> Option<Vec<u8>> {
    // A few kilobytes may claim a gigapixel image, so decoding stops long before memory runs out.
    // The browser sends a square of 512 pixels, so anything far beyond that came around it...
    let mut limits = Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(128 * 1024 * 1024);

    let mut reader = ImageReader::new(Cursor::new(upload)).with_guessed_format().ok()?;
    reader.limits(limits);
    let decoded = reader.decode().ok()?;

    // Cut the square first: scaling a thin strip to fill it would grow it to millions of pixels...
    let side = decoded.width().min(decoded.height());
    let picture = decoded
        .crop_imm((decoded.width() - side) / 2, (decoded.height() - side) / 2, side, side)
        .resize_exact(SIZE, SIZE, FilterType::Lanczos3);

    let mut webp = Vec::new();
    picture
        .to_rgba8()
        .write_to(&mut Cursor::new(&mut webp), ImageFormat::WebP)
        .ok()?;

    Some(webp)
}

/// Gives the user a new picture, and only then lets go of the old one.
pub async fn replace(user: &mut User, picture: Vec<u8>) -> laravel::Result<()> {
    let name = format!("{}.webp", str::random(40));
    storage::put(&path(&name), picture).await?;

    let old = user.avatar.clone();
    update!(user { avatar: Some(name) }).await?;

    if let Some(old) = old {
        storage::delete(&path(&old)).await?;
    }

    Ok(())
}

pub async fn remove(user: &mut User) -> laravel::Result<()> {
    if let Some(old) = user.avatar.clone() {
        update!(user { avatar: None::<String> }).await?;
        storage::delete(&path(&old)).await?;
    }

    Ok(())
}

/// Deletes the file of a picture whose account is gone, once the deletion is committed. Deleting a file that is gone
/// already succeeds, so a retry after a failure, or a second run, does no harm.
#[derive(Queueable)]
pub struct DeleteAvatar {
    pub name: String,
}

#[job(name = "avatars.delete", tries = 5, backoff = [10.seconds(), 1.minutes(), 10.minutes()])]
impl DeleteAvatar {
    async fn handle(self) -> laravel::Result<()> {
        storage::delete(&path(&self.name)).await
    }
}

pub fn path(name: &str) -> String {
    format!("avatars/{name}")
}

pub fn url(name: &str) -> laravel::Result<String> {
    route!(avatars::show, name)
}

pub fn serialize_url<S: Serializer>(name: &Option<String>, serializer: S) -> Result<S::Ok, S::Error> {
    name.as_deref()
        .map(url)
        .transpose()
        .map_err(serde::ser::Error::custom)?
        .serialize(serializer)
}
