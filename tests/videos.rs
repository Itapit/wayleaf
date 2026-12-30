//! Videos beside the photos: found, played in parts, and their pictures kept.

use std::sync::Arc;

use axum::body::Body;
use axum::http::{header, Request, Response, StatusCode};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tower::ServiceExt;
use wayleaf::app::App;
use wayleaf::engine::Library;
use wayleaf::gallery::Which;
use wayleaf::jobs::Handle;

use crate::common::{app_on, ask, fingerprint, scanned_into, send};

/// The samples in a place of their own: these tests change the index.
async fn own() -> (App, Arc<Library>, [tempfile::TempDir; 2]) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Photos");
    scanned_into(&root).await;
    let library = Arc::new(Library::open(&root, &[]).unwrap());
    let (app, home) = app_on(library.clone());
    (app, library, [dir, home])
}

/// Every video in the gallery, by the end of its name.
async fn video(app: &App, name: &str) -> (Value, Value) {
    let days = ask(app, "GET", "/api/gallery", None).await;
    for day in days.as_array().unwrap() {
        for clip in day["videos"].as_array().into_iter().flatten() {
            let about = ask(
                app,
                "GET",
                &format!("/api/photos/{}/about", clip["id"]),
                None,
            )
            .await;
            if about["photo"]["path"].as_str().unwrap().ends_with(name) {
                assert_eq!(about["video"], *clip);
                return (day["day"].clone(), about);
            }
        }
    }
    panic!("no {name} in the gallery");
}

async fn part(app: &App, id: i64, range: Option<&str>) -> Response<Body> {
    let mut request = Request::builder()
        .uri(format!("/api/videos/{id}/file"))
        .header("host", "127.0.0.1:9295")
        .header("cookie", "wayleaf=test-key");
    if let Some(range) = range {
        request = request.header(header::RANGE, range);
    }
    let request = request.body(Body::empty()).unwrap();
    wayleaf::server::router(app.clone())
        .oneshot(request)
        .await
        .unwrap()
}

fn jpeg(w: u32, h: u32) -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    image::DynamicImage::new_rgb8(w, h)
        .write_to(&mut out, image::ImageFormat::Jpeg)
        .unwrap();
    out.into_inner()
}

#[tokio::test]
async fn videos_lie_among_the_photos_of_their_day() {
    let (app, library, _dirs) = own().await;
    for (name, day, time, shape, seconds) in [
        // The clock in Crete, not UTC, which is what the file has inside.
        ("100500.mp4", "2026-07-14", "10:05:00", [640, 360], 8),
        // An iPhone's, held upright.
        ("IMG_0731.MOV", "2026-04-04", "09:52:10", [360, 640], 6),
        ("131500.avi", "2026-07-16", "13:15:00", [320, 240], 4),
    ] {
        let (on, about) = video(&app, name).await;
        assert_eq!(on, day);
        assert_eq!(about["photo"]["taken"], format!("{day}T{time}"));
        assert_eq!(
            json!([about["photo"]["w"], about["photo"]["h"]]),
            json!(shape)
        );
        assert_eq!(about["video"]["seconds"], seconds, "{name}");
        assert_eq!(about["video"]["drawn"], false);
    }
    let stats = library.stats();
    assert_eq!(stats.videos, 3);
    assert_eq!(stats.photos as usize, crate::common::samples().count);
}

#[tokio::test]
async fn a_video_is_read_in_parts() {
    let (app, library, _dirs) = own().await;
    let (_, about) = video(&app, "100500.mp4").await;
    let id = about["photo"]["id"].as_i64().unwrap();
    let whole = std::fs::read(library.video_file(id).unwrap()).unwrap();
    let length = whole.len();

    let all = part(&app, id, None).await;
    assert_eq!(all.status(), StatusCode::OK);
    assert_eq!(all.headers()[header::CONTENT_TYPE], "video/mp4");
    assert_eq!(all.headers()[header::ACCEPT_RANGES], "bytes");
    assert!(all.into_body().collect().await.unwrap().to_bytes() == whole);

    let some = part(&app, id, Some("bytes=1000-1999")).await;
    assert_eq!(some.status(), StatusCode::PARTIAL_CONTENT);
    let range = format!("bytes 1000-1999/{length}");
    assert_eq!(some.headers()[header::CONTENT_RANGE], range);
    assert_eq!(some.headers()[header::CONTENT_LENGTH], "1000");
    assert!(some.into_body().collect().await.unwrap().to_bytes() == whole[1000..2000]);

    let beyond = part(&app, id, Some(&format!("bytes={length}-"))).await;
    assert_eq!(beyond.status(), StatusCode::RANGE_NOT_SATISFIABLE);

    // Only videos, and only those in the folder.
    let photo = library.gallery(Which::All).unwrap()[0].ids[0];
    for id in [photo, 999_999] {
        assert_eq!(part(&app, id, None).await.status(), StatusCode::NOT_FOUND);
    }
    std::fs::remove_file(library.video_file(id).unwrap()).unwrap();
    assert_eq!(part(&app, id, None).await.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn the_picture_a_page_draws_is_kept() {
    let (app, library, _dirs) = own().await;
    let files = fingerprint(&library.root);
    let (_, about) = video(&app, "100500.mp4").await;
    let id = about["photo"]["id"].as_i64().unwrap();
    let small = format!("/api/photos/{id}/s");
    let (status, _) = send(&app, "GET", &small, Vec::new()).await;
    assert!(status.is_client_error(), "nothing is made up");

    let at = |of: &str| format!("/api/videos/{id}/picture?of={of}&ms=9999&w=1&h=1");
    let good = at(library.id());
    for (uri, body) in [
        (&good, b"not a picture".to_vec()),
        (&good, jpeg(2001, 10)),
        (&at("another"), jpeg(640, 360)),
    ] {
        assert!(send(&app, "POST", uri, body).await.0.is_client_error());
    }
    let (status, _) = send(&app, "POST", &good, jpeg(640, 360)).await;
    assert_eq!(status, StatusCode::OK);
    for size in ["s", "m", "sharpest"] {
        let uri = format!("/api/photos/{id}/{size}");
        assert_eq!(send(&app, "GET", &uri, Vec::new()).await.0, StatusCode::OK);
    }
    // What the file says about itself counts for more than what the page saw.
    let (_, about) = video(&app, "100500.mp4").await;
    assert_eq!(
        about["video"],
        json!({ "id": id, "seconds": 8, "drawn": true })
    );
    assert_eq!(about["photo"]["w"], 640);
    assert_eq!(fingerprint(&library.root), files);
}

#[tokio::test]
async fn hearts_and_albums_hold_videos_and_trips_do_not() {
    let (app, library, _dirs) = own().await;
    let (_, about) = video(&app, "100500.mp4").await;
    let id = about["photo"]["id"].as_i64().unwrap();
    let photo = library.gallery(Which::All).unwrap()[0].ids[0];
    let of = library.id();

    let both = json!({ "photos": [photo, id], "yes": true });
    ask(
        &app,
        "POST",
        &format!("/api/favourites?of={of}"),
        Some(both),
    )
    .await;
    let new = json!({ "name": "Sea", "photos": [photo, id] });
    let album = ask(&app, "POST", &format!("/api/albums?of={of}"), Some(new)).await;
    assert_eq!((&album["photos"], &album["videos"]), (&json!(1), &json!(1)));
    assert_eq!(album["cover"], photo);
    let all = ask(&app, "GET", "/api/albums", None).await;
    let hearts = json!({ "photos": 1, "videos": 1, "cover": photo });
    assert_eq!(all["favourites"], hearts);
    assert_eq!(library.gallery(Which::Favourites).unwrap().len(), 2);

    let uri = format!("/api/albums/{}?of={of}", album["id"]);
    let cover = json!({ "cover": id }).to_string().into_bytes();
    assert_eq!(
        send(&app, "PUT", &uri, cover).await.0,
        StatusCode::BAD_REQUEST
    );

    let trip = json!({ "title": "Both", "photo_ids": [photo, id] });
    let trip = ask(&app, "POST", "/api/trips", Some(trip)).await;
    let chosen: usize = trip["days"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["photos"].as_array().unwrap().len())
        .sum();
    assert_eq!(chosen, 1);
}

/// An iPhone saves a short clip beside each live photo.
#[tokio::test]
async fn the_clip_of_a_live_photo_is_not_shown_twice() {
    let dir = tempfile::tempdir().unwrap();
    let put = |name: &str, bytes: &[u8]| std::fs::write(dir.path().join(name), bytes).unwrap();
    let short: &[u8] = include_bytes!("../src/clips/harbour.avi");
    let long: &[u8] = include_bytes!("../src/clips/view.mov");
    // Three seconds instead of six.
    let mut live = long.to_vec();
    let at = live.windows(4).position(|w| w == b"mvhd").unwrap() + 4 + 16;
    let units = u32::from_be_bytes(live[at..at + 4].try_into().unwrap());
    live[at..at + 4].copy_from_slice(&(units / 2).to_be_bytes());

    put("IMG_1.JPG", &jpeg(640, 480));
    put("IMG_1.MOV", &live);
    put("IMG_2.HEIC", &[b'X'; 2048]);
    put("IMG_2.mov", &live);
    put("IMG_3.JPG", &jpeg(640, 480));
    put("IMG_3.MOV", long);
    put("IMG_4.MOV", &live);
    put("IMG_5.jpg", &jpeg(640, 480));
    put("IMG_5.avi", short);

    let library = Arc::new(Library::open(dir.path(), &[]).unwrap());
    library.clone().scan(Handle::quiet()).await.unwrap();
    let mut shown: Vec<String> = library
        .gallery(Which::All)
        .unwrap()
        .iter()
        .flat_map(|d| &d.videos)
        .map(|clip| library.about(clip.id, &[]).unwrap().photo.path)
        .collect();
    shown.sort();
    assert_eq!(shown, ["IMG_3.MOV", "IMG_4.MOV", "IMG_5.avi"]);
    assert_eq!(library.stats().videos, 3);
}

/// An index from before Wayleaf showed videos knows only a date for them.
#[tokio::test]
async fn videos_read_before_are_read_once_more() {
    let (app, library, _dirs) = own().await;
    let (_, about) = video(&app, "100500.mp4").await;
    let id = about["photo"]["id"].as_i64().unwrap();
    let before = || {
        let conn = smriti::db::open_secondary(&smriti::db::db_path_for(&library.root)).unwrap();
        conn.execute(
            "UPDATE photos SET duration_ms = NULL, width = NULL, height = NULL,
                    date_taken = '2026-07-14T07:05:08+00:00' WHERE media_type = 'video'",
            [],
        )
        .unwrap();
    };
    before();
    let anew = library.clone();
    tokio::task::spawn_blocking(move || anew.remove_meta("wayleaf.videos_read"))
        .await
        .unwrap()
        .unwrap();
    library.clone().scan(Handle::quiet()).await.unwrap();
    let (_, about) = video(&app, "100500.mp4").await;
    assert_eq!(about["photo"]["id"], id);
    assert_eq!(about["photo"]["taken"], "2026-07-14T10:05:00");
    assert_eq!(about["video"]["seconds"], 8);
    // Only once.
    before();
    library.clone().scan(Handle::quiet()).await.unwrap();
    let again = library.about(id, &[]).unwrap();
    assert_eq!(again.video.unwrap().seconds, None);
}
