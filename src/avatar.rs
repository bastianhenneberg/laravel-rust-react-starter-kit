//! Profile pictures. An upload is only read for its pixels: they are drawn anew as a small square
//! WebP, so nothing else the file carried, such as where a photo was taken, is ever kept.

use std::io::Cursor;

use image::imageops::FilterType;
use image::metadata::Orientation;
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits};
use laravel::db;
use laravel::model::update;
use laravel::prelude::*;
use laravel::queue::{Queueable, job};
use laravel::storage;
use laravel_rust_support::random_token;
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
    // The browser sends a square of 512 pixels, so anything far beyond that came around it.
    let mut limits = Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(128 * 1024 * 1024);

    let mut reader = ImageReader::new(Cursor::new(upload)).with_guessed_format().ok()?;
    reader.limits(limits.clone());
    let mut decoder = reader.into_decoder().ok()?;
    // The decoded picture and one copy of it, turned or cut, are in memory at once.
    limits.reserve(decoder.total_bytes().saturating_mul(2)).ok()?;

    // A phone stores a photo as its sensor saw it and only notes how it was held, so turn it upright before the
    // metadata is left behind.
    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let mut photo = DynamicImage::from_decoder(decoder).ok()?;
    photo.apply_orientation(orientation);

    // Cut the square first: scaling a thin strip to fill it would grow it to millions of pixels.
    let side = photo.width().min(photo.height());
    let picture = photo
        .crop_imm((photo.width() - side) / 2, (photo.height() - side) / 2, side, side)
        .resize_exact(SIZE, SIZE, FilterType::Lanczos3);

    let mut webp = Vec::new();
    picture
        .to_rgba8()
        .write_to(&mut Cursor::new(&mut webp), ImageFormat::WebP)
        .ok()?;

    Some(webp)
}

/// Gives the user a new picture. Should saving it on the user fail, its file goes again and the old picture stays.
pub async fn replace(user: &mut User, picture: Vec<u8>) -> laravel::Result<()> {
    let name = format!("{}.webp", random_token(40)?);
    storage::put(&path(&name), picture).await?;

    let old = match swap(user, Some(name.clone())).await {
        Ok(old) => old,
        Err(error) => {
            if let Err(cleanup) = storage::delete(&path(&name)).await {
                tracing::warn!(%cleanup, %name, "the file of a picture that was never saved stays behind");
            }
            return Err(error);
        }
    };
    let_go_of(old).await;

    Ok(())
}

pub async fn remove(user: &mut User) -> laravel::Result<()> {
    let old = swap(user, None).await?;
    let_go_of(old).await;

    Ok(())
}

/// Puts `new` on the user and returns the picture it replaced. The row stays locked until the change is committed: of
/// two changes at once, the later one sees the picture the earlier one put there, so neither file is left behind.
async fn swap(user: &mut User, new: Option<String>) -> laravel::Result<Option<String>> {
    Box::pin(db::transaction(async |_| {
        let old = User::query()
            .filter(User::id.eq(user.id))
            .lock_for_update()
            .first()
            .await?
            .and_then(|locked| locked.avatar);
        update!(user { avatar: new }).await?;

        Ok(old)
    }))
    .await
}

/// Deletes the file of a picture the user no longer has. The change is committed already, so a failure here doesn't
/// undo it: the job retries, and should it not even be queued, the file goes at once or stays behind with a warning.
async fn let_go_of(old: Option<String>) {
    let Some(name) = old else {
        return;
    };
    let Err(error) = (DeleteAvatar { name: name.clone() }).dispatch().await else {
        return;
    };
    match storage::delete(&path(&name)).await {
        Ok(()) => {
            tracing::warn!(%error, %name, "deleted the file of a replaced picture at once, its job found no queue");
        }
        Err(cleanup) => {
            tracing::warn!(%error, %cleanup, %name, "the file of a replaced picture stays behind");
        }
    }
}

/// Deletes the file of a picture that was replaced or removed, or whose account is gone, once that is committed.
///
/// Deleting a file that is gone already succeeds, so a retry after a failure, or a second run, does no harm.
#[derive(Debug, Queueable)]
pub struct DeleteAvatar {
    pub name: String,
}

#[job(name = "avatars.delete", tries = 5, backoff = [10.seconds(), 1.minutes(), 10.minutes()])]
impl DeleteAvatar {
    async fn handle(self) -> laravel::Result<()> {
        storage::delete(&path(&self.name)).await
    }
}

/// Where a picture's file lies: a tenant's under a folder of its own, as all tenants share the disk.
pub fn path(name: &str) -> String {
    #[cfg(feature = "tenancy")]
    if let Some(tenant) = laravel_rust_multi_tenant::current() {
        return format!("{}/avatars/{name}", crate::tenancy::files_of(tenant.id));
    }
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
