//! Full-size iPhone HEIC handling and privacy-safe failure reporting.

use crate::common;
use wayleaf::app::App;
use wayleaf::jobs::JobState;
use wayleaf::paths::Paths;

#[tokio::test(flavor = "multi_thread")]
async fn corrupt_heic_in_hebrew_folder_reports_safe_reason_without_leaks() {
    let drive = tempfile::tempdir().unwrap();
    let root = drive.path().join("SecretFolder");
    common::copy_dir(&common::samples().photos, &root);
    let hebrew_dir = root.join("טיול_סודי");
    std::fs::create_dir_all(&hebrew_dir).unwrap();
    std::fs::write(hebrew_dir.join("דנה_אייפון.HEIC"), vec![b'X'; 2048]).unwrap();

    let home = tempfile::tempdir().unwrap();
    let app = App::new(Paths::under(home.path()), "test-key".into()).unwrap();
    let library = app.open_library(&root).unwrap();
    let job = app.scan().unwrap();
    common::until("the scan", || {
        app.jobs.get(job.id).unwrap().state != JobState::Running
    })
    .await;
    assert_eq!(app.jobs.get(job.id).unwrap().state, JobState::Done);

    let bad_id: i64 = library
        .conn()
        .query_row(
            "SELECT id FROM photos WHERE file_path LIKE '%.HEIC'",
            [],
            |r| r.get(0),
        )
        .unwrap();

    let (status, _) = common::send(&app, "GET", &format!("/api/photos/{bad_id}/m"), vec![]).await;
    assert!(!status.is_success(), "corrupt HEIC should fail to open");

    let why = common::ask(&app, "GET", &format!("/api/photos/{bad_id}/why"), None).await;
    let reason = why["reason"].as_str().unwrap();
    let details = why["details"].as_str().unwrap();
    assert!(!reason.is_empty());
    assert!(
        details.contains("Wayleaf photo error (no names or places)"),
        "{details}"
    );
    assert!(details.contains("HEIC support: "), "{details}");
    assert!(details.contains("File type: heic"), "{details}");

    let report = common::ask(&app, "GET", "/api/library/report", None).await;
    let report_text = report["text"].as_str().unwrap();
    assert!(report_text.contains("HEIC support: "), "{report_text}");
    assert!(
        report_text.contains("Could not open: 1 (heic: 1)"),
        "{report_text}"
    );
    assert!(report_text.contains("\n  heic: "), "{report_text}");

    for secret in [
        "SecretFolder",
        "טיול_סודי",
        "דנה_אייפון",
        &drive.path().display().to_string(),
    ] {
        assert!(!reason.contains(secret), "reason leaked {secret}: {reason}");
        assert!(
            !details.contains(secret),
            "details leaked {secret}: {details}"
        );
        assert!(
            !report_text.contains(secret),
            "report leaked {secret}: {report_text}"
        );
    }
}

#[cfg(feature = "heic")]
#[tokio::test(flavor = "multi_thread")]
async fn full_size_iphone_heic_in_hebrew_path_recovers_without_start_fresh_and_builds_upright_site()
{
    use std::path::Path;
    use wayleaf::jobs::Handle;
    use wayleaf::site;
    use wayleaf::story::{self, From};

    fn assert_upright_markers(img: &image::DynamicImage, label: &str) {
        let rgb = img.to_rgb8();
        let (w, h) = rgb.dimensions();
        assert!(h > w, "{label}: expected portrait, got {w}x{h}");
        let tr = rgb.get_pixel(w * 85 / 100, h * 15 / 100).0;
        let br = rgb.get_pixel(w * 85 / 100, h * 85 / 100).0;
        let tl = rgb.get_pixel(w * 15 / 100, h * 15 / 100).0;
        assert!(
            tr[0] > 170 && tr[1] < 90 && tr[2] < 90,
            "{label}: top-right should be red, got {tr:?}"
        );
        assert!(
            br[1] > 140 && br[0] < 100,
            "{label}: bottom-right should be green, got {br:?}"
        );
        assert!(
            !(tl[0] > 170 && tl[1] < 90 && tl[2] < 90),
            "{label}: top-left should not be red, got {tl:?}"
        );
    }

    async fn get_bytes(app: &App, uri: &str) -> (axum::http::StatusCode, Vec<u8>) {
        use http_body_util::BodyExt;
        use tower::ServiceExt;
        let req = axum::http::Request::builder()
            .method("GET")
            .uri(uri)
            .header("host", "127.0.0.1:9295")
            .header("cookie", "wayleaf=test-key")
            .body(axum::body::Body::empty())
            .unwrap();
        let res = wayleaf::server::router(app.clone())
            .oneshot(req)
            .await
            .unwrap();
        let status = res.status();
        let bytes = res.into_body().collect().await.unwrap().to_bytes().to_vec();
        (status, bytes)
    }

    let drive = tempfile::tempdir().unwrap();
    let root = drive.path().join("Photos");
    common::copy_dir(&common::samples().photos, &root);
    let hebrew_dir = root.join("2026/07/טיול");
    std::fs::create_dir_all(&hebrew_dir).unwrap();
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/iphone.heic");
    std::fs::copy(fixture, hebrew_dir.join("אייפון.HEIC")).unwrap();

    let home = tempfile::tempdir().unwrap();
    let app = App::new(Paths::under(home.path()), "test-key".into()).unwrap();
    let library = app.open_library(&root).unwrap();
    let job = app.scan().unwrap();
    common::until("the scan", || {
        app.jobs.get(job.id).unwrap().state != JobState::Running
    })
    .await;
    assert_eq!(app.jobs.get(job.id).unwrap().state, JobState::Done);

    let heic_id: i64 = library
        .conn()
        .query_row(
            "SELECT id FROM photos WHERE file_path LIKE '%אייפון.HEIC'",
            [],
            |r| r.get(0),
        )
        .unwrap();

    let about = common::ask(&app, "GET", &format!("/api/photos/{heic_id}/about"), None).await;
    assert_eq!(about["photo"]["w"], 4284);
    assert_eq!(about["photo"]["h"], 5712);
    assert_eq!(about["photo"]["orientation"], 6);
    assert_eq!(about["camera"], "Apple iPhone 15");

    // Simulate an older beta-2 failure without using "Start fresh".
    {
        let conn = library.conn();
        conn.execute(
            "UPDATE photos SET thumbnailed = FALSE, thumbnail_path = NULL WHERE id = ?1",
            [heic_id],
        )
        .unwrap();
    }
    let _ = std::fs::remove_dir_all(root.join(".photovault/thumbnails"));
    drop(library);
    app.close();

    // Reopen fresh without scanning or starting fresh.
    let reopened = App::new(Paths::under(home.path()), "test-key".into()).unwrap();
    let library = reopened.open_library(&root).unwrap();

    for size in ["s", "m", "sharpest"] {
        let (status, bytes) = get_bytes(&reopened, &format!("/api/photos/{heic_id}/{size}")).await;
        assert_eq!(status, axum::http::StatusCode::OK, "size {size} failed");
        let img = image::load_from_memory(&bytes).expect("valid JPEG response");
        assert_upright_markers(&img, size);
    }

    let healed: bool = library
        .conn()
        .query_row(
            "SELECT thumbnailed FROM photos WHERE id = ?1",
            [heic_id],
            |r| r.get(0),
        )
        .unwrap();
    assert!(
        healed,
        "on-demand Medium load should heal thumbnailed = TRUE"
    );

    // Build a trip site holding only the full-size HEIC and check its WebP output.
    let mut trip = story::make(&library, From::Named("iPhone check".into())).unwrap();
    let items: Vec<_> = library
        .photos(&[heic_id])
        .unwrap()
        .into_iter()
        .map(|p| (p, None))
        .collect();
    story::attach_photos(&library, &mut trip, &items, &[]).unwrap();
    let trip = reopened.trips.add(trip).unwrap();
    let app_clone = reopened.clone();
    let trip_id = trip.id.clone();
    tokio::task::spawn_blocking(move || {
        site::build_and_note(&app_clone, &trip_id, &Handle::quiet()).unwrap()
    })
    .await
    .unwrap();

    let img_dir = site::folder(&reopened.paths.trips, &trip.id).join("img");
    let big_webp = std::fs::read_dir(&img_dir)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .find(|p| {
            let name = p.file_name().unwrap().to_string_lossy();
            name.ends_with(".webp") && !name.ends_with("-s.webp") && !name.ends_with("-m.webp")
        })
        .expect("site big webp");
    let webp_img = image::open(&big_webp).expect("decode site webp");
    assert_upright_markers(&webp_img, "site webp");
}
