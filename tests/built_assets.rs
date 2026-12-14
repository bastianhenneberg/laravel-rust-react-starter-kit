use std::fs;
use std::path::PathBuf;

use laravel::testing::prelude::*;
use laravel_rust_authentication::sessions;

const IMMUTABLE: &str = "public, max-age=31536000, immutable";

/// A file in `public/build` for one test, gone again when the test ends: `public/build` is the build's output and not
/// in the repository.
struct BuildFile {
    path: PathBuf,
    url: String,
}

impl BuildFile {
    fn create(name: &str) -> Self {
        let path = laravel::config().app.public_path(format!("build/{name}"));
        fs::create_dir_all(path.parent().expect("a directory")).expect("the directory in public/build");
        fs::write(&path, "{}").expect("a file in public/build");

        Self {
            path,
            url: format!("/build/{name}"),
        }
    }
}

impl Drop for BuildFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

#[laravel::test]
async fn built_assets_are_kept_for_a_year(app: Application) -> laravel::Result<()> {
    let asset = BuildFile::create("assets/kept-for-a-year-Bq3xT9aZ.js");

    let response = app.get(&asset.url).await;
    response.assert_ok().assert_header("cache-control", IMMUTABLE);
    let etag = response.header("etag").expect("an ETag").to_owned();

    // ...and a browser that still asks about a file it has learns from the 304 to stop asking.
    app.get(&asset.url)
        .header("if-none-match", &etag)
        .await
        .assert_status(304)
        .assert_header("cache-control", IMMUTABLE);

    Ok(())
}

// The error page keeps its own header: under a name a later build may still write, it can't be kept.
#[laravel::test]
async fn a_missing_built_asset_is_not_kept(app: Application) -> laravel::Result<()> {
    app.get("/build/assets/missing-Zz9Yy8Xx.js")
        .await
        .assert_not_found()
        .assert_header("cache-control", "no-store");

    Ok(())
}

// The build's manifest and the files outside the build keep their names across releases.
#[laravel::test]
async fn other_public_files_are_left_to_revalidate(app: Application) -> laravel::Result<()> {
    let manifest = BuildFile::create("manifest-of-this-test.json");

    app.get(&manifest.url)
        .await
        .assert_ok()
        .assert_header_missing("cache-control");
    for icon in ["/favicon.svg", "/favicon.ico"] {
        app.get(icon).await.assert_ok().assert_header_missing("cache-control");
    }

    Ok(())
}

// A page opened before a deploy runs the assets of the build before: its next visit gets a 409, and Inertia loads the
// page anew with the new assets...
#[laravel::test]
async fn a_visit_from_assets_of_an_earlier_build_reloads_the_page(app: Application) -> laravel::Result<()> {
    let login = route!(sessions::create)?;
    let page = app.get(&login).await.assert_inertia();

    app.get(&login)
        .header("X-Inertia", "true")
        .header("X-Inertia-Version", "an-earlier-build")
        .await
        .assert_status(409)
        .assert_header("x-inertia-location", &login);

    // ...while a visit with the current assets gets the page.
    app.get(&login)
        .header("X-Inertia", "true")
        .header("X-Inertia-Version", &page.page().version)
        .await
        .assert_ok()
        .assert_header("x-inertia", "true");

    Ok(())
}
