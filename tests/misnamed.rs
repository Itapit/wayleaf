//! Photos whose name says one kind of file and whose bytes say another. An
//! iPhone set to share "Automatic" hands a computer JPEGs that can still be
//! named HEIC.

#[cfg(feature = "heic")]
use std::path::Path;

use wayleaf::app::App;
use wayleaf::jobs::{Handle, JobState};
use wayleaf::paths::Paths;
use wayleaf::samples::with_exif;
use wayleaf::site;
use wayleaf::story::{self, From};

use crate::common;

/// Lying on its side as phones save it, red where the top right belongs.
fn sideways(format: image::ImageFormat) -> Vec<u8> {
    let picture = image::RgbImage::from_fn(1200, 900, |x, y| {
        if x < 400 && y < 300 {
            image::Rgb([220, 20, 20])
        } else {
            image::Rgb([40, 90, 200])
        }
    });
    let mut out = std::io::Cursor::new(Vec::new());
    picture.write_to(&mut out, format).unwrap();
    out.into_inner()
}

fn is_upright(bytes: &[u8], label: &str) {
    let shown = image::load_from_memory(bytes).unwrap().to_rgb8();
    let (w, h) = shown.dimensions();
    assert!(h > w, "{label}: {w}x{h}");
    let corner = shown.get_pixel(w * 9 / 10, h / 10).0;
    assert!(corner[0] > 170 && corner[2] < 90, "{label}: {corner:?}");
}

async fn get(app: &App, uri: &str) -> (String, Vec<u8>) {
    use http_body_util::BodyExt;
    use tower::ServiceExt;
    let ask = axum::http::Request::builder()
        .uri(uri)
        .header("host", "127.0.0.1:9295")
        .header("cookie", "wayleaf=test-key")
        .body(axum::body::Body::empty())
        .unwrap();
    let answer = wayleaf::server::router(app.clone())
        .oneshot(ask)
        .await
        .unwrap();
    let ok = answer.status().is_success();
    let kind = answer
        .headers()
        .get("content-type")
        .map(|v| v.to_str().unwrap().to_string())
        .unwrap_or_default();
    let bytes = answer.into_body().collect().await.unwrap().to_bytes();
    assert!(ok, "{uri}: {}", String::from_utf8_lossy(&bytes));
    (kind, bytes.to_vec())
}

async fn scan(app: &App) {
    let job = app.scan().unwrap();
    common::until("the scan", || {
        app.jobs.get(job.id).unwrap().state != JobState::Running
    })
    .await;
    assert_eq!(app.jobs.get(job.id).unwrap().state, JobState::Done);
}

fn id_of(library: &wayleaf::engine::Library, end: &str) -> i64 {
    let sql = "SELECT id FROM photos WHERE file_path LIKE '%' || ?1";
    library.conn().query_row(sql, [end], |r| r.get(0)).unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_jpeg_named_heic_shows_everywhere_without_starting_fresh() {
    let drive = tempfile::tempdir().unwrap();
    let folder = drive.path().join("Photos/2026/07/טיול");
    std::fs::create_dir_all(&folder).unwrap();
    let taken = chrono::NaiveDate::from_ymd_opt(2026, 7, 9)
        .unwrap()
        .and_hms_opt(10, 0, 0)
        .unwrap();
    let jpeg = with_exif(&sideways(image::ImageFormat::Jpeg), taken, None, 6);
    std::fs::write(folder.join("IMG_0001.HEIC"), &jpeg).unwrap();
    std::fs::write(
        folder.join("IMG_0002.heic"),
        sideways(image::ImageFormat::Png),
    )
    .unwrap();
    let root = drive.path().join("Photos");
    let before = common::fingerprint(&root);

    let home = tempfile::tempdir().unwrap();
    let app = App::new(Paths::under(home.path()), "test-key".into()).unwrap();
    let library = app.open_library(&root).unwrap();
    scan(&app).await;
    let (id, png) = (
        id_of(&library, "IMG_0001.HEIC"),
        id_of(&library, "IMG_0002.heic"),
    );
    let small_copies: i64 = library
        .conn()
        .query_row("SELECT SUM(thumbnailed) FROM photos", [], |r| r.get(0))
        .unwrap();
    assert_eq!(small_copies, 2, "the scan makes the small copies");

    // As an older version left them: given up on, with no small copies.
    library
        .conn()
        .execute_batch(
            "UPDATE photos SET thumbnailed = FALSE, thumbnail_path = NULL,
                               faces_processed = TRUE, face_attempts = 3;
             DELETE FROM library_meta WHERE key = 'heic.told_by_content';",
        )
        .unwrap();
    let _ = std::fs::remove_dir_all(root.join(".photovault/thumbnails"));
    drop(library);
    app.close();

    let app = App::new(Paths::under(home.path()), "test-key".into()).unwrap();
    let library = app.open_library(&root).unwrap();
    let waiting: i64 = library
        .conn()
        .query_row(
            "SELECT COUNT(*) FROM photos WHERE NOT faces_processed AND face_attempts = 0",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(waiting, 2, "faces are looked for again");
    for size in ["s", "m", "full"] {
        let (kind, bytes) = get(&app, &format!("/api/photos/{id}/{size}")).await;
        assert_eq!(kind, "image/jpeg");
        is_upright(&bytes, size);
    }
    // The browser gets the file itself, and turns it by its own EXIF.
    let (kind, bytes) = get(&app, &format!("/api/photos/{id}/sharpest")).await;
    assert_eq!(kind, "image/jpeg");
    assert_eq!(bytes, jpeg);
    let (kind, _) = get(&app, &format!("/api/photos/{png}/sharpest")).await;
    assert_eq!(kind, "image/png");

    let mut trip = story::make(&library, From::Named("iPhone".into())).unwrap();
    let items: Vec<_> = library
        .photos(&[id])
        .unwrap()
        .into_iter()
        .map(|p| (p, None))
        .collect();
    story::attach_photos(&library, &mut trip, &items, &[]).unwrap();
    let trip = app.trips.add(trip).unwrap();
    let (on, trip_id) = (app.clone(), trip.id.clone());
    tokio::task::spawn_blocking(move || {
        site::build_and_note(&on, &trip_id, &Handle::quiet()).unwrap()
    })
    .await
    .unwrap();
    let on_site = std::fs::read_dir(site::folder(&app.paths.trips, &trip.id).join("img"))
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .find(|p| p.extension().is_some_and(|e| e == "webp"))
        .expect("the photo on the site");
    is_upright(&std::fs::read(on_site).unwrap(), "site");
    assert_eq!(common::fingerprint(&root), before, "a photo changed");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_photo_of_only_zeros_says_so() {
    let drive = tempfile::tempdir().unwrap();
    std::fs::write(drive.path().join("IMG_0003.HEIC"), vec![0; 4096]).unwrap();
    let home = tempfile::tempdir().unwrap();
    let app = App::new(Paths::under(home.path()), "test-key".into()).unwrap();
    let library = app.open_library(drive.path()).unwrap();
    scan(&app).await;
    let id = id_of(&library, "IMG_0003.HEIC");
    let why = common::ask(&app, "GET", &format!("/api/photos/{id}/why"), None).await;
    let details = why["details"].as_str().unwrap();
    assert!(details.contains("\nInside: only zeros\n"), "{details}");
}

#[cfg(feature = "heic")]
#[test]
fn a_heic_named_jpg_opens() {
    let folder = tempfile::tempdir().unwrap();
    let photo = folder.path().join("IMG_0004.JPG");
    std::fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/phone.heic"),
        &photo,
    )
    .unwrap();
    let opened = smriti::services::image_io::open_image(&photo).unwrap();
    assert_eq!((opened.width(), opened.height()), (640, 480));
}
