use laravel_rust_authentication::sessions;
use std::io::Cursor;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use app::avatar::DeleteAvatar;
use app::http::handlers::{avatars, profile, users};
use app::models::User;
use app::permissions::MANAGE_USERS;
use app::testing::fresh;
use image::codecs::jpeg::JpegEncoder;
use image::codecs::webp::WebPDecoder;
use image::{ImageDecoder, ImageEncoder, ImageFormat, Rgb, RgbImage};
use laravel::db;
use laravel::http::client::Attachment;
use laravel::queue;
use laravel::storage::{self, FakeDisk};
use laravel::stream::TryStreamExt;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel_rust_permissions::HasPermissions;

fn png(width: u32, height: u32) -> laravel::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    RgbImage::from_pixel(width, height, image::Rgb([200, 40, 90]))
        .write_to(&mut Cursor::new(&mut bytes), ImageFormat::Png)?;

    Ok(bytes)
}

const RED: Rgb<u8> = Rgb([220, 30, 30]);
const BLUE: Rgb<u8> = Rgb([30, 30, 220]);
const GREEN: Rgb<u8> = Rgb([30, 200, 30]);
const YELLOW: Rgb<u8> = Rgb([230, 230, 30]);

/// A photo as a phone stores it: as the sensor saw it, red top left, blue top right, green bottom left and yellow
/// bottom right, with a note in its Exif data how the phone was held (`orientation`), and where and on what it was
/// taken.
fn phone_photo(orientation: u16) -> laravel::Result<Vec<u8>> {
    let sensor = RgbImage::from_fn(300, 200, |x, y| match (x < 150, y < 100) {
        (true, true) => RED,
        (false, true) => BLUE,
        (true, false) => GREEN,
        (false, false) => YELLOW,
    });
    let mut bytes = Vec::new();
    let mut encoder = JpegEncoder::new_with_quality(&mut bytes, 95);
    encoder.set_exif_metadata(exif(orientation))?;
    encoder.write_image(&sensor, 300, 200, image::ExtendedColorType::Rgb8)?;

    Ok(bytes)
}

/// Exif as a little-endian TIFF: the orientation, the camera's model and a pointer to the place it was taken.
fn exif(orientation: u16) -> Vec<u8> {
    let model = b"Camera 4711\0";
    let model_at: u32 = 8 + 2 + 3 * 12 + 4;
    let gps_at = model_at + 12;

    let mut tiff = b"II*\0".to_vec();
    tiff.extend(8_u32.to_le_bytes());
    tiff.extend(3_u16.to_le_bytes());
    for (tag, kind, count, value) in [
        (0x0110_u16, 2_u16, 12_u32, model_at),
        (0x0112, 3, 1, u32::from(orientation)),
        (0x8825, 4, 1, gps_at),
    ] {
        tiff.extend(tag.to_le_bytes());
        tiff.extend(kind.to_le_bytes());
        tiff.extend(count.to_le_bytes());
        tiff.extend(value.to_le_bytes());
    }
    tiff.extend(0_u32.to_le_bytes());
    tiff.extend(model);
    // The place: one entry, latitude north.
    tiff.extend(1_u16.to_le_bytes());
    tiff.extend(1_u16.to_le_bytes());
    tiff.extend(2_u16.to_le_bytes());
    tiff.extend(2_u32.to_le_bytes());
    tiff.extend(*b"N\0\0\0");
    tiff.extend(0_u32.to_le_bytes());

    tiff
}

/// The color a stored picture shows at a point, which a JPEG may shift a little.
fn color_at(picture: &image::RgbImage, x: u32, y: u32) -> &'static str {
    let Rgb([red, green, blue]) = *picture.get_pixel(x, y);
    match (red > 150, green > 150, blue > 150) {
        (true, false, false) => "red",
        (false, false, true) => "blue",
        (false, true, false) => "green",
        (true, true, false) => "yellow",
        _ => "mixed",
    }
}

async fn stored_picture(disk: &FakeDisk, user: &User) -> laravel::Result<Vec<u8>> {
    let name = avatar_of(user).await?.expect("the picture is saved on the user");

    Ok(disk.get(&format!("avatars/{name}")).await?.to_vec())
}

async fn pictures(disk: &FakeDisk) -> laravel::Result<Vec<String>> {
    disk.all_files("avatars").try_collect().await
}

/// Every change of a user's row fails from now on, as when the database goes away midway.
async fn refuse_saving_users() -> laravel::Result<()> {
    db::query!(
        "CREATE FUNCTION refuse() RETURNS trigger LANGUAGE plpgsql AS 'BEGIN RAISE EXCEPTION ''refused''; END';
         CREATE TRIGGER refuse_saving BEFORE UPDATE ON users FOR EACH ROW EXECUTE FUNCTION refuse();"
    )
    .unprepared()
    .await?;

    Ok(())
}

async fn upload(app: &Application, user: &User, file: Attachment) -> laravel::Result<TestResponse> {
    Ok(app
        .post(route!(profile::avatar::store)?)
        .acting_as(user)
        .from(&route!(profile::edit)?)
        .attach("avatar", file)
        .await)
}

async fn upload_in_english(app: &Application, user: &User, file: Attachment) -> laravel::Result<TestResponse> {
    Ok(app
        .post(route!(profile::avatar::store)?)
        .acting_as(user)
        .header("accept-language", "en")
        .attach("avatar", file)
        .await)
}

// Requests acting as a user see the struct handed over, not the row, so they need a fresh one.

async fn avatar_of(user: &User) -> laravel::Result<Option<String>> {
    Ok(fresh(user).await?.avatar)
}

async fn assert_no_pictures(disk: &FakeDisk) -> laravel::Result<()> {
    let files = pictures(disk).await?;
    assert!(files.is_empty(), "no picture is stored, found {files:?}");

    Ok(())
}

#[laravel::test]
async fn guests_neither_upload_nor_remove_nor_see_pictures(app: Application) -> laravel::Result<()> {
    let disk = storage::fake("local")?;

    app.post(route!(profile::avatar::store)?)
        .attach("avatar", Attachment::from_data(png(300, 300)?, "me.png"))
        .await
        .assert_redirect_to(route!(sessions::create)?);

    app.delete(route!(profile::avatar::destroy)?)
        .await
        .assert_redirect_to(route!(sessions::create)?);

    disk.put("avatars/abc123.webp", png(10, 10)?).await?;
    app.get(route!(avatars::show, "abc123.webp")?)
        .await
        .assert_redirect_to(route!(sessions::create)?);

    assert_eq!(disk.all_files("avatars").try_collect::<Vec<_>>().await?.len(), 1);

    Ok(())
}

#[laravel::test]
async fn an_uploaded_picture_is_kept_as_a_small_square_webp(app: Application) -> laravel::Result<()> {
    let disk = storage::fake("local")?;
    let user = User::factory().create().await?;

    app.post(route!(profile::avatar::store)?)
        .acting_as(&user)
        .from(&route!(profile::edit)?)
        .attach("avatar", Attachment::from_data(png(600, 400)?, "urlaub.png"))
        .follow_redirects()
        .await
        .assert_inertia()
        .component("profile/Edit")
        .flash(
            "toast",
            json!({ "type": "success", "message": "app.profile.avatar_saved" }),
        );

    let name = avatar_of(&user).await?.expect("the picture is saved on the user");
    let stored = disk.get(&format!("avatars/{name}")).await?;
    assert_eq!(image::guess_format(&stored)?, ImageFormat::WebP);
    let picture = image::load_from_memory(&stored)?;
    assert_eq!((picture.width(), picture.height()), (256, 256));

    let url = route!(avatars::show, name.as_str())?;
    app.get(route!(profile::edit)?)
        .acting_as(&fresh(&user).await?)
        .await
        .assert_inertia()
        .equals("auth.user.avatar", url.as_str());

    app.get(&url)
        .acting_as(&User::factory().create().await?)
        .await
        .assert_successful()
        .assert_header("content-type", "image/webp")
        .assert_header("cache-control", "private, max-age=31536000, immutable");

    app.get(route!(avatars::show, "unbekannt.webp")?)
        .acting_as(&user)
        .await
        .assert_not_found();

    app.get(route!(avatars::show, "..")?)
        .acting_as(&user)
        .await
        .assert_not_found();

    Ok(())
}

#[laravel::test]
async fn a_new_picture_replaces_the_old_file(app: Application) -> laravel::Result<()> {
    let disk = storage::fake("local")?;
    let user = User::factory().create().await?;

    upload(&app, &user, Attachment::from_data(png(300, 300)?, "old.png")).await?;
    let old = avatar_of(&user).await?.expect("the first picture is saved");

    upload(
        &app,
        &fresh(&user).await?,
        Attachment::from_data(png(400, 300)?, "new.png"),
    )
    .await?;
    let new = avatar_of(&user).await?.expect("the second picture is saved");

    assert_ne!(old, new);
    disk.assert_missing(&format!("avatars/{old}")).await;
    disk.assert_exists(&format!("avatars/{new}")).await;

    Ok(())
}

#[laravel::test]
async fn a_photo_taken_upright_is_kept_upright(app: Application) -> laravel::Result<()> {
    let disk = storage::fake("local")?;
    let user = User::factory().create().await?;

    // The corners top left, top right, bottom left and bottom right as the Exif standard turns and mirrors them.
    for (orientation, corners) in [
        (1, ["red", "blue", "green", "yellow"]),
        (2, ["blue", "red", "yellow", "green"]),
        (3, ["yellow", "green", "blue", "red"]),
        (4, ["green", "yellow", "red", "blue"]),
        (5, ["red", "green", "blue", "yellow"]),
        (6, ["green", "red", "yellow", "blue"]),
        (7, ["yellow", "blue", "green", "red"]),
        (8, ["blue", "yellow", "red", "green"]),
    ] {
        upload(
            &app,
            &fresh(&user).await?,
            Attachment::from_data(phone_photo(orientation)?, "handy.jpg"),
        )
        .await?
        .assert_redirect();
        // An account may upload five pictures a minute, one more every twelve seconds.
        app.travel(12.seconds());

        let picture = image::load_from_memory(&stored_picture(&disk, &user).await?)?.to_rgb8();
        assert_eq!(
            [
                color_at(&picture, 64, 64),
                color_at(&picture, 192, 64),
                color_at(&picture, 64, 192),
                color_at(&picture, 192, 192)
            ],
            corners,
            "the corners of a photo with orientation {orientation}"
        );
    }
    assert_eq!(
        pictures(&disk).await?.len(),
        1,
        "each new photo let go of the one before"
    );

    Ok(())
}

#[laravel::test]
async fn nothing_a_photo_tells_about_itself_is_kept(app: Application) -> laravel::Result<()> {
    let disk = storage::fake("local")?;
    let user = User::factory().create().await?;

    upload(&app, &user, Attachment::from_data(phone_photo(6)?, "handy.jpg"))
        .await?
        .assert_redirect();

    let stored = stored_picture(&disk, &user).await?;
    let mut decoder = WebPDecoder::new(Cursor::new(&stored))?;
    assert_eq!(
        decoder.exif_metadata()?,
        None,
        "no Exif data, so neither place nor orientation"
    );
    assert_eq!(decoder.icc_profile()?, None);
    assert!(
        !stored.windows(6).any(|window| window == b"Camera"),
        "the camera is not named in the file"
    );

    Ok(())
}

#[laravel::test(app = app::testing::in_german)]
async fn only_readable_images_up_to_five_megabytes_are_taken(app: Application) -> laravel::Result<()> {
    let disk = storage::fake("local")?;
    let user = User::factory().create().await?;

    let text = || Attachment::from_data("Ich bin kein Bild.".as_bytes().to_vec(), "foto.jpg");
    let mut huge = png(50, 50)?;
    huge.resize(5 * 1024 * 1024 + 1, 0);
    let mut broken = png(50, 50)?[..40].to_vec();
    broken.extend_from_slice(&[0; 64]);

    upload(&app, &user, text()).await?.assert_invalid_messages(&[(
        "avatar",
        "Das Feld Profilbild muss eine Datei vom Typ: jpg, png, webp sein.",
    )]);
    upload(&app, &user, Attachment::from_data(huge.clone(), "riesig.png"))
        .await?
        .assert_invalid_messages(&[(
            "avatar",
            "Das Feld Profilbild darf nicht größer als 5120 Kilobyte sein.",
        )]);
    upload(&app, &user, Attachment::from_data(broken.clone(), "kaputt.png"))
        .await?
        .assert_invalid_messages(&[("avatar", "Das Bild lässt sich nicht lesen. Bitte wähle ein anderes.")]);

    upload_in_english(&app, &user, text())
        .await?
        .assert_invalid_messages(&[(
            "avatar",
            "The profile picture field must be a file of type: jpg, png, webp.",
        )]);
    upload_in_english(&app, &user, Attachment::from_data(huge, "huge.png"))
        .await?
        .assert_invalid_messages(&[(
            "avatar",
            "The profile picture field must not be greater than 5120 kilobytes.",
        )]);
    upload_in_english(&app, &user, Attachment::from_data(broken, "broken.png"))
        .await?
        .assert_invalid_messages(&[("avatar", "The picture can't be read. Please choose another one.")]);

    assert_eq!(avatar_of(&user).await?, None);
    assert_no_pictures(&disk).await?;

    Ok(())
}

#[laravel::test]
async fn a_picture_that_cannot_be_written_changes_nothing(app: Application) -> laravel::Result<()> {
    let disk = storage::fake("local")?;
    let user = User::factory().create().await?;
    // A file where the folder of pictures belongs: no picture can be written into it.
    disk.put("avatars", b"kein Ordner".to_vec()).await?;

    upload(&app, &user, Attachment::from_data(png(300, 300)?, "ich.png"))
        .await?
        .assert_server_error();

    assert_eq!(avatar_of(&user).await?, None);
    disk.assert_contents("avatars", b"kein Ordner").await;

    Ok(())
}

#[laravel::test]
async fn a_picture_the_database_refuses_leaves_no_file_and_keeps_the_old_one(app: Application) -> laravel::Result<()> {
    let disk = storage::fake("local")?;
    let user = User::factory().create().await?;
    upload(&app, &user, Attachment::from_data(png(300, 300)?, "old.png")).await?;
    let old = avatar_of(&user).await?.expect("the first picture is saved");
    refuse_saving_users().await?;

    upload(
        &app,
        &fresh(&user).await?,
        Attachment::from_data(png(400, 300)?, "new.png"),
    )
    .await?
    .assert_server_error();
    app.delete(route!(profile::avatar::destroy)?)
        .acting_as(&fresh(&user).await?)
        .await
        .assert_server_error();

    assert_eq!(avatar_of(&user).await?.as_deref(), Some(old.as_str()));
    assert_eq!(pictures(&disk).await?, [format!("avatars/{old}")]);

    Ok(())
}

#[laravel::test]
async fn replacing_or_removing_lets_go_of_the_old_file_once(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let user = User::factory().create().await?;
    upload(&app, &user, Attachment::from_data(png(300, 300)?, "old.png")).await?;
    let old = avatar_of(&user).await?.expect("the first picture is saved");
    let jobs = queue::fake().only::<DeleteAvatar>();

    upload(
        &app,
        &fresh(&user).await?,
        Attachment::from_data(png(400, 300)?, "new.png"),
    )
    .await?;
    jobs.assert_pushed_times::<DeleteAvatar>(1);
    jobs.assert_pushed_where::<DeleteAvatar>(|job| job.name == old);

    let new = avatar_of(&user).await?.expect("the second picture is saved");
    app.delete(route!(profile::avatar::destroy)?)
        .acting_as(&fresh(&user).await?)
        .await
        .assert_redirect();
    jobs.assert_pushed_where::<DeleteAvatar>(|job| job.name == new);

    // Without a picture, removing it again changes nothing and lets go of nothing.
    let untouched = fresh(&user).await?.updated_at;
    app.delete(route!(profile::avatar::destroy)?)
        .acting_as(&fresh(&user).await?)
        .await
        .assert_redirect();
    jobs.assert_pushed_times::<DeleteAvatar>(2);
    assert_eq!(fresh(&user).await?.updated_at, untouched);

    Ok(())
}

#[laravel::test]
async fn a_change_locks_the_row_before_it_reads_the_picture_it_replaces(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let user = User::factory().create().await?;
    upload(&app, &user, Attachment::from_data(png(300, 300)?, "old.png")).await?;

    // A test's database runs on one connection, so two changes can't overlap here. The lock is what makes the later
    // of two wait and then read the picture the earlier one put there, instead of the one both would let go of.
    let locked = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&locked);
    db::listen(move |query| {
        if query.sql.ends_with(" for update") {
            seen.lock().expect("the list of locking reads").push(query.sql.clone());
        }
    });

    upload(
        &app,
        &fresh(&user).await?,
        Attachment::from_data(png(400, 300)?, "new.png"),
    )
    .await?
    .assert_redirect();
    app.delete(route!(profile::avatar::destroy)?)
        .acting_as(&fresh(&user).await?)
        .await
        .assert_redirect();

    let locked = locked.lock().expect("the list of locking reads");
    assert_eq!(locked.len(), 2, "{locked:?}");
    assert!(locked.iter().all(|sql| sql.contains("\"users\"")), "{locked:?}");

    Ok(())
}

/// The tests' application with jobs queued in the database, as in production.
fn queued_in_the_database() -> Application {
    app::testing::configure()
        .with_envs([("QUEUE_CONNECTION", "database")])
        .create()
}

#[laravel::test(app = queued_in_the_database)]
async fn a_job_that_cannot_be_queued_neither_undoes_nor_fails_the_change(app: Application) -> laravel::Result<()> {
    let disk = storage::fake("local")?;
    let user = User::factory().create().await?;
    upload(&app, &user, Attachment::from_data(png(300, 300)?, "old.png")).await?;
    db::query!(
        "CREATE FUNCTION refuse() RETURNS trigger LANGUAGE plpgsql AS 'BEGIN RAISE EXCEPTION ''refused''; END';
         CREATE TRIGGER refuse_queueing BEFORE INSERT ON jobs FOR EACH ROW EXECUTE FUNCTION refuse();"
    )
    .unprepared()
    .await?;

    upload(
        &app,
        &fresh(&user).await?,
        Attachment::from_data(png(400, 300)?, "new.png"),
    )
    .await?
    .assert_redirect();

    // The new picture is saved and there; the old file, whose job found no queue, went at once.
    let new = avatar_of(&user).await?.expect("the new picture is saved");
    assert_eq!(pictures(&disk).await?, [format!("avatars/{new}")]);

    app.delete(route!(profile::avatar::destroy)?)
        .acting_as(&fresh(&user).await?)
        .await
        .assert_redirect();
    assert_eq!(avatar_of(&user).await?, None);
    assert_no_pictures(&disk).await?;

    Ok(())
}

#[laravel::test]
async fn an_old_file_that_cannot_be_deleted_leaves_the_new_picture_intact(app: Application) -> laravel::Result<()> {
    let disk = storage::fake("local")?;
    let user = User::factory().create().await?;
    upload(&app, &user, Attachment::from_data(png(300, 300)?, "old.png")).await?;
    let old = avatar_of(&user).await?.expect("the first picture is saved");
    // A folder where the old file was: deleting it fails, in the job and at once.
    disk.delete(&format!("avatars/{old}")).await?;
    disk.put(&format!("avatars/{old}/inhalt"), b"x".to_vec()).await?;

    upload(
        &app,
        &fresh(&user).await?,
        Attachment::from_data(png(400, 300)?, "new.png"),
    )
    .await?
    .assert_redirect();

    let new = avatar_of(&user).await?.expect("the new picture is saved");
    assert_ne!(new, old);
    disk.assert_exists(&format!("avatars/{new}")).await;

    app.delete(route!(profile::avatar::destroy)?)
        .acting_as(&fresh(&user).await?)
        .await
        .assert_redirect();
    assert_eq!(avatar_of(&user).await?, None);

    Ok(())
}

#[laravel::test]
async fn removing_the_picture_deletes_its_file(app: Application) -> laravel::Result<()> {
    let disk = storage::fake("local")?;
    let user = User::factory().create().await?;
    upload(&app, &user, Attachment::from_data(png(300, 300)?, "ich.png")).await?;

    app.delete(route!(profile::avatar::destroy)?)
        .acting_as(&fresh(&user).await?)
        .from(&route!(profile::edit)?)
        .follow_redirects()
        .await
        .assert_inertia()
        .flash(
            "toast",
            json!({ "type": "success", "message": "app.profile.avatar_removed" }),
        );

    assert_eq!(avatar_of(&user).await?, None);
    app.get(route!(profile::edit)?)
        .acting_as(&fresh(&user).await?)
        .await
        .assert_inertia()
        .equals("auth.user.avatar", json!(null));
    assert_no_pictures(&disk).await?;

    Ok(())
}

#[laravel::test]
async fn administrators_may_remove_a_picture_but_never_upload_one(app: Application) -> laravel::Result<()> {
    let disk = storage::fake("local")?;
    let admin = User::factory().create().await?;
    admin.give_permission(&MANAGE_USERS).await?;
    app::testing::with_second_factor(&admin).await?;
    let bob = User::factory().create().await?;
    upload(&app, &bob, Attachment::from_data(png(300, 300)?, "bob.png")).await?;
    let name = avatar_of(&bob).await?.expect("Bob has a picture");
    let url = route!(avatars::show, name.as_str())?;
    let remove = route!(users::avatar::destroy, &bob)?;

    app.get(route!(users::index)?)
        .acting_as(&admin)
        .await
        .assert_inertia()
        .satisfies("users", |users: Vec<serde_json::Value>| {
            users
                .iter()
                .any(|user| user["email"] == bob.email.as_str() && user["avatar"] == url.as_str())
                && users.iter().any(|user| user["avatar"].is_null())
        });

    app.get(route!(users::edit, &bob)?)
        .acting_as(&admin)
        .await
        .assert_inertia()
        .equals("user.avatar.url", url.as_str())
        .equals("user.avatar.remove", remove.as_str());

    // There is no way to put a picture on someone else.
    app.post(&remove)
        .acting_as(&admin)
        .attach("avatar", Attachment::from_data(png(300, 300)?, "fremd.png"))
        .await
        .assert_status(405);
    upload(&app, &admin, Attachment::from_data(png(300, 300)?, "admin.png")).await?;
    assert_eq!(avatar_of(&bob).await?.as_deref(), Some(name.as_str()));

    app.delete(&remove).await.assert_redirect_to(route!(sessions::create)?);
    app.delete(&remove)
        .acting_as(&User::factory().create().await?)
        .await
        .assert_not_found();
    disk.assert_exists(&format!("avatars/{name}")).await;

    app.delete(&remove)
        .acting_as(&admin)
        .from(&route!(users::edit, &bob)?)
        .follow_redirects()
        .await
        .assert_inertia()
        .equals("user.avatar", json!(null))
        .flash(
            "toast",
            json!({ "type": "success", "message": "app.users.avatar_removed" }),
        );

    assert_eq!(avatar_of(&bob).await?, None);
    disk.assert_missing(&format!("avatars/{name}")).await;
    assert!(
        avatar_of(&admin).await?.is_some(),
        "the administrator's own picture stays"
    );

    Ok(())
}

#[laravel::test]
async fn administrators_cannot_touch_a_super_admins_picture(app: Application) -> laravel::Result<()> {
    let disk = storage::fake("local")?;
    let admin = User::factory().create().await?;
    admin.give_permission(&MANAGE_USERS).await?;
    app::testing::with_second_factor(&admin).await?;
    let owner = User::factory().super_admin().create().await?;
    app::testing::with_second_factor(&owner).await?;
    upload(&app, &owner, Attachment::from_data(png(300, 300)?, "owner.png")).await?;
    let name = avatar_of(&owner).await?.expect("the owner has a picture");

    app.delete(route!(users::avatar::destroy, &owner)?)
        .acting_as(&admin)
        .await
        .assert_not_found();

    disk.assert_exists(&format!("avatars/{name}")).await;

    Ok(())
}

#[laravel::test(app = app::testing::in_german)]
async fn pictures_larger_than_the_decoding_limit_are_refused(app: Application) -> laravel::Result<()> {
    let disk = storage::fake("local")?;
    let user = User::factory().create().await?;

    // A few kilobytes of PNG may unpack to any size, so the limit is on the pixels, not the file.
    for (width, height) in [(4097, 1), (1, 4097)] {
        upload(&app, &user, Attachment::from_data(png(width, height)?, "bombe.png"))
            .await?
            .assert_invalid_messages(&[("avatar", "Das Bild lässt sich nicht lesen. Bitte wähle ein anderes.")]);
    }

    assert_eq!(avatar_of(&user).await?, None);
    assert_no_pictures(&disk).await?;

    Ok(())
}

#[laravel::test(app = app::testing::in_german)]
async fn pictures_that_would_need_too_much_memory_are_refused(app: Application) -> laravel::Result<()> {
    let disk = storage::fake("local")?;
    let user = User::factory().create().await?;

    // Within the limit on the sides, but 16-bit RGBA: decoded and copied once, just over 128 MiB.
    let mut deep = Vec::new();
    image::ImageBuffer::from_pixel(4096, 2049, image::Rgba([1000_u16, 2000, 3000, 65535]))
        .write_to(&mut Cursor::new(&mut deep), ImageFormat::Png)?;

    upload(&app, &user, Attachment::from_data(deep, "tief.png"))
        .await?
        .assert_invalid_messages(&[("avatar", "Das Bild lässt sich nicht lesen. Bitte wähle ein anderes.")]);

    assert_eq!(avatar_of(&user).await?, None);
    assert_no_pictures(&disk).await?;

    Ok(())
}

#[laravel::test]
async fn a_long_thin_picture_is_drawn_quickly(app: Application) -> laravel::Result<()> {
    storage::fake("local")?;
    let user = User::factory().create().await?;

    // Scaled to fill the square before it is cut, a strip of a few hundred bytes grows to millions of pixels.
    for (width, height) in [(500, 1), (1, 500)] {
        let started = Instant::now();
        let response = upload(&app, &user, Attachment::from_data(png(width, height)?, "streifen.png")).await?;
        let took = started.elapsed();

        assert!(
            response.status().as_u16() < 500,
            "{width}x{height} is answered without a server error"
        );
        assert!(took < Duration::from_secs(3), "{width}x{height} took {took:?}");
    }

    Ok(())
}

#[laravel::test]
async fn pictures_are_only_served_from_their_own_folder(app: Application) -> laravel::Result<()> {
    let disk = storage::fake("local")?;
    let user = User::factory().create().await?;
    disk.put("secret.webp", png(10, 10)?).await?;
    disk.put("avatars/sub/abc.webp", png(10, 10)?).await?;

    for path in [
        "/avatars/..%2Fsecret.webp",
        "/avatars/%2E%2E%2Fsecret.webp",
        "/avatars/..%5Csecret.webp",
        "/avatars/sub%2Fabc.webp",
        "/avatars/.webp",
        "/avatars/abc.png",
    ] {
        app.get(path).acting_as(&user).await.assert_not_found();
    }

    Ok(())
}

#[laravel::test]
async fn an_account_uploads_at_most_five_pictures_a_minute(app: Application) -> laravel::Result<()> {
    let disk = storage::fake("local")?;
    let user = User::factory().create().await?;
    app.freeze_time();

    for _ in 0..5 {
        upload(
            &app,
            &fresh(&user).await?,
            Attachment::from_data(png(300, 300)?, "me.png"),
        )
        .await?
        .assert_redirect_to(route!(profile::edit)?);
    }
    let fifth = avatar_of(&user).await?.expect("the fifth picture is saved");

    app.post(route!(profile::avatar::store)?)
        .acting_as(&fresh(&user).await?)
        .from(&route!(profile::edit)?)
        .attach("avatar", Attachment::from_data(png(300, 300)?, "sixth.png"))
        .follow_redirects()
        .await
        .assert_inertia()
        .component("profile/Edit")
        .flash(
            "toast",
            json!({ "type": "error", "message": "app.profile.avatar_throttled", "replace": { "seconds": 12 } }),
        );
    assert_eq!(avatar_of(&user).await?, Some(fifth.clone()));
    disk.assert_exists(&format!("avatars/{fifth}")).await;
    assert_eq!(pictures(&disk).await?.len(), 1, "the sixth picture left no file");

    // Every account counts on its own.
    let colleague = User::factory().create().await?;
    upload(&app, &colleague, Attachment::from_data(png(300, 300)?, "me.png")).await?;
    assert!(avatar_of(&colleague).await?.is_some());

    app.travel(12.seconds());
    upload(
        &app,
        &fresh(&user).await?,
        Attachment::from_data(png(300, 300)?, "later.png"),
    )
    .await?;
    assert_ne!(avatar_of(&user).await?, Some(fifth));

    Ok(())
}
