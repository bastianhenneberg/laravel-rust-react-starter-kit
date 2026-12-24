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
use tokio::sync::Semaphore;

use crate::http::handlers::avatars;
use crate::models::User;

const SIZE: u32 = 256;

/// Decoding may take up to `MAX_ALLOC` of memory, so only two pictures are drawn at a time, however many are uploaded.
static DRAWING: Semaphore = Semaphore::const_new(2);

const MAX_ALLOC: u64 = 128 * 1024 * 1024;

/// Draws the picture to keep from an uploaded image, or `None` when it can't be read as one.
pub async fn render(upload: Vec<u8>) -> laravel::Result<Option<Vec<u8>>> {
    let turn = DRAWING.acquire().await?;

    // The turn goes with the drawing: an upload whose request is cancelled stops waiting, but its picture is still
    // being drawn, so the turn is given back only once the drawing ends.
    Ok(tokio::task::spawn_blocking(move || {
        let _turn = turn;
        draw(&upload)
    })
    .await?)
}

fn draw(upload: &[u8]) -> Option<Vec<u8>> {
    // A few kilobytes may claim a gigapixel image, so decoding stops long before memory runs out.
    // The browser sends a square of 512 pixels, so anything far beyond that came around it.
    let mut limits = Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(MAX_ALLOC);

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

#[cfg(test)]
mod tests {
    use std::io::Cursor;
    use std::time::{Duration, Instant};

    use image::{ImageBuffer, ImageFormat, Rgba};

    use super::{DRAWING, SIZE, draw, render};

    /// The largest and deepest kind of picture a browser could send, which takes a while to draw.
    fn deep_picture() -> Vec<u8> {
        let mut deep = Vec::new();
        ImageBuffer::from_pixel(1024, 1024, Rgba([1000_u16, 2000, 3000, 65535]))
            .write_to(&mut Cursor::new(&mut deep), ImageFormat::Png)
            .unwrap();

        deep
    }

    /// The shortest of three runs: the machine's other work only ever adds to one.
    fn time_to_draw(width: u32, height: u32) -> Duration {
        let mut png = Vec::new();
        ImageBuffer::from_pixel(width, height, Rgba([10_u8, 20, 30, 255]))
            .write_to(&mut Cursor::new(&mut png), ImageFormat::Png)
            .unwrap();

        (0..3)
            .map(|_| {
                let started = Instant::now();
                assert!(draw(&png).is_some(), "{width}x{height}");
                started.elapsed()
            })
            .min()
            .unwrap()
    }

    // Scaled to fill the square before it is cut, a strip of a few hundred bytes would grow to 500 times the pixels.
    #[test]
    fn a_long_thin_picture_takes_about_as_long_as_a_square_one() {
        let square = time_to_draw(SIZE, SIZE);

        for (width, height) in [(500, 1), (1, 500)] {
            let strip = time_to_draw(width, height);
            assert!(
                strip < square * 5,
                "{width}x{height} took {strip:?}, a square {square:?}"
            );
        }
    }

    // One test, as every upload of the process shares the turns.
    #[tokio::test(flavor = "multi_thread")]
    async fn two_pictures_are_drawn_at_a_time_and_a_cancelled_upload_keeps_its_turn() {
        let deep = deep_picture();

        let uploads: Vec<_> = (0..8).map(|_| tokio::spawn(render(deep.clone()))).collect();
        tokio::time::timeout(Duration::from_secs(10), async {
            while DRAWING.available_permits() > 0 {
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        })
        .await
        .expect("eight uploads at once take both turns");
        for upload in uploads {
            assert!(
                upload.await.unwrap().unwrap().is_some(),
                "every upload waits for its turn and is drawn"
            );
        }
        assert_eq!(DRAWING.available_permits(), 2, "every turn is given back");

        for _ in 0..8 {
            let cancelled = tokio::time::timeout(Duration::from_millis(2), render(deep.clone())).await;
            assert!(cancelled.is_err(), "drawn within 2 ms, the test needs a slower picture");
        }
        assert_eq!(
            DRAWING.available_permits(),
            0,
            "the two pictures still being drawn hold both turns after their uploads gave up"
        );
    }
}
