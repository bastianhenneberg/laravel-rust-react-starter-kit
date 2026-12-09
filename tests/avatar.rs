use laravel_rust_authentication::sessions;
use std::io::Cursor;
use std::time::{Duration, Instant};

use app::http::handlers::{avatars, profile, users};
use app::models::User;
use app::permissions::MANAGE_USERS;
use app::testing::fresh;
use image::{ImageFormat, RgbImage};
use laravel::http::client::Attachment;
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

// Requests acting as a user see the struct handed over, not the row, so they need a fresh one...

async fn avatar_of(user: &User) -> laravel::Result<Option<String>> {
    Ok(fresh(user).await?.avatar)
}

async fn assert_no_pictures(disk: &FakeDisk) -> laravel::Result<()> {
    let files: Vec<String> = disk.all_files("avatars").try_collect().await?;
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

    upload(&app, &user, Attachment::from_data(png(300, 300)?, "alt.png")).await?;
    let old = avatar_of(&user).await?.expect("the first picture is saved");

    upload(
        &app,
        &fresh(&user).await?,
        Attachment::from_data(png(400, 300)?, "neu.png"),
    )
    .await?;
    let new = avatar_of(&user).await?.expect("the second picture is saved");

    assert_ne!(old, new);
    disk.assert_missing(&format!("avatars/{old}")).await;
    disk.assert_exists(&format!("avatars/{new}")).await;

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

    // There is no way to put a picture on someone else...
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
async fn customer_administrators_cannot_touch_a_super_admins_picture(app: Application) -> laravel::Result<()> {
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

    // A few kilobytes of PNG may unpack to any size, so the limit is on the pixels, not the file...
    for (width, height) in [(4097, 1), (1, 4097)] {
        upload(&app, &user, Attachment::from_data(png(width, height)?, "bombe.png"))
            .await?
            .assert_invalid_messages(&[("avatar", "Das Bild lässt sich nicht lesen. Bitte wähle ein anderes.")]);
    }

    assert_eq!(avatar_of(&user).await?, None);
    assert_no_pictures(&disk).await?;

    Ok(())
}

#[laravel::test]
async fn a_long_thin_picture_is_drawn_quickly(app: Application) -> laravel::Result<()> {
    storage::fake("local")?;
    let user = User::factory().create().await?;

    // Scaled to fill the square before it is cut, a strip of a few hundred bytes grows to millions of pixels...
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
    disk.put("geheim.webp", png(10, 10)?).await?;
    disk.put("avatars/sub/abc.webp", png(10, 10)?).await?;

    for path in [
        "/avatars/..%2Fgeheim.webp",
        "/avatars/%2E%2E%2Fgeheim.webp",
        "/avatars/..%5Cgeheim.webp",
        "/avatars/sub%2Fabc.webp",
        "/avatars/.webp",
        "/avatars/abc.png",
    ] {
        app.get(path).acting_as(&user).await.assert_not_found();
    }

    Ok(())
}
