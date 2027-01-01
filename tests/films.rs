//! Videos on the sites: which are picked, what their small copies hold, and
//! what happens without room, without the program, or with a broken file.
#![cfg(unix)]

use std::path::Path;
use std::process::Command;
use std::sync::Arc;

use crate::common::{self, ask, until};
use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use serde_json::json;
use tower::ServiceExt;
use wayleaf::app::App;
use wayleaf::engine::Library;
use wayleaf::gallery::Which;
use wayleaf::jobs::Handle;
use wayleaf::site;
use wayleaf::story::{self, From};
use wayleaf::trips::{Cut, Trip, TripPhoto, Why};

const SEA: &[u8] = include_bytes!("../src/clips/sea.mp4");

fn ffmpeg() -> Command {
    let tool = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/video-tool/ffmpeg");
    let mut command = Command::new(tool);
    command.args(["-hide_banner", "-nostdin", "-y"]);
    command
}

/// What ffmpeg says about a file.
fn about(file: &Path) -> String {
    let said = ffmpeg().arg("-i").arg(file).output().unwrap().stderr;
    String::from_utf8_lossy(&said).into()
}

fn seconds(file: &Path) -> f64 {
    let about = about(file);
    let time = about.split("Duration: ").nth(1).unwrap();
    let time = time.split(',').next().unwrap();
    time.split(':')
        .fold(0.0, |all, part| all * 60.0 + part.parse::<f64>().unwrap())
}

async fn trip(app: &App, start: &str, end: &str) -> Trip {
    let library = app.library().unwrap();
    let days = From::Dates(start.parse().unwrap(), end.parse().unwrap());
    app.trips.add(story::make(&library, days).unwrap()).unwrap()
}

async fn build(app: &App, id: &str) -> Trip {
    let (app, id) = (app.clone(), id.to_string());
    tokio::task::spawn_blocking(move || site::build_and_note(&app, &id, &Handle::quiet()).unwrap())
        .await
        .unwrap()
}

/// A folder of its own with these files, read, and an app on it.
async fn app_with(files: &[(&str, &[u8])]) -> (App, [tempfile::TempDir; 2]) {
    let dir = tempfile::tempdir().unwrap();
    for (name, bytes) in files {
        let to = dir.path().join(name);
        std::fs::create_dir_all(to.parent().unwrap()).unwrap();
        std::fs::write(to, bytes).unwrap();
    }
    let library = Arc::new(Library::open(dir.path(), &[]).unwrap());
    library.clone().scan(Handle::quiet()).await.unwrap();
    let (app, home) = common::app_on(library);
    common::install_film(&app);
    (app, [dir, home])
}

/// The names in a folder of the site that are of videos.
fn of_videos(app: &App, trip: &Trip, folder: &str) -> Vec<String> {
    let dir = site::folder(&app.paths.trips, &trip.id).join(folder);
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|f| f.file_name().into_string().unwrap())
        .filter(|n| n.starts_with('v'))
        .collect();
    names.sort();
    names
}

fn html(app: &App, trip: &Trip) -> String {
    std::fs::read_to_string(site::folder(&app.paths.trips, &trip.id).join("index.html")).unwrap()
}

fn photo_bytes(app: &App, trip: &Trip) -> Vec<(String, u64)> {
    let dir = site::folder(&app.paths.trips, &trip.id).join("img");
    let mut all: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .flatten()
        .map(|f| {
            let name = f.file_name().into_string().unwrap();
            (name, f.metadata().unwrap().len())
        })
        .filter(|(name, _)| !name.starts_with('v'))
        .collect();
    all.sort();
    all
}

#[tokio::test(flavor = "multi_thread")]
async fn a_trip_picks_its_videos_and_the_site_has_small_copies() {
    let (app, _home) = common::app().await;
    let photos = app.library().unwrap().root.clone();
    let before = common::fingerprint(&photos);
    let trip = trip(&app, "2026-07-11", "2026-07-16").await;
    // One that browsers play and one that they don't.
    let names: Vec<&str> = trip.clips().map(|p| p.photo.path.as_str()).collect();
    assert_eq!(names.len(), 2, "{names:?}");
    assert!(!trip.cover_photo().unwrap().is_video());

    // Without the program the site has the photos, and says what it lacks. Its
    // captions wait for a model that isn't there either.
    app.make_by_itself(&trip);
    let noted = || app.trips.load(&trip.id).unwrap().built;
    until("the site", || noted().is_some() && !app.making.working()).await;
    let bare = noted().unwrap();
    assert_eq!((bare.photos, bare.videos), (trip.stills().count(), 0));
    assert!(bare.without.iter().all(|w| w.why == Why::Tool));
    assert_eq!(bare.without.len(), 2);
    let stills = photo_bytes(&app, &trip);

    common::install_film(&app);
    app.films_can_be_made();
    let done = |app: &App| {
        let t = app.trips.load(&trip.id).unwrap();
        t.built.is_some_and(|b| b.rev == t.rev && b.videos == 2)
    };
    until("the site with its videos", || done(&app)).await;
    until("the line", || !app.making.working()).await;
    assert!(app
        .trips
        .load(&trip.id)
        .unwrap()
        .built
        .unwrap()
        .without
        .is_empty());
    assert_eq!(photo_bytes(&app, &trip), stills, "a photo changed");

    let page = html(&app, &trip);
    let files = of_videos(&app, &trip, "clips");
    assert_eq!(files.len(), 2);
    for file in &files {
        assert!(page.contains(&format!("href=\"clips/{file}\"")));
        let path = site::folder(&app.paths.trips, &trip.id)
            .join("clips")
            .join(file);
        let about = about(&path);
        assert!(about.contains("h264 (High)") && about.contains("yuv420p"));
        // The index comes first, so that it starts before all of it is there.
        let bytes = std::fs::read(&path).unwrap();
        let at = |what: &[u8]| bytes.windows(4).position(|w| w == what).unwrap();
        assert!(at(b"moov") < at(b"mdat"));
    }
    assert_eq!(common::fingerprint(&photos), before, "an original changed");

    // The site serves them in parts, as Safari insists.
    let request = Request::builder()
        .uri(format!("/site/{}/site/clips/{}", trip.id, files[0]))
        .header("host", "127.0.0.1:9295")
        .header("cookie", "wayleaf=test-key")
        .header("range", "bytes=0-1")
        .body(Body::empty())
        .unwrap();
    let answer = wayleaf::server::router(app.clone())
        .oneshot(request)
        .await
        .unwrap();
    assert_eq!(answer.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(answer.headers()["content-type"], "video/mp4");
    assert_eq!(
        answer.into_body().collect().await.unwrap().to_bytes().len(),
        2
    );

    // Taken out again, nothing of them stays.
    app.trips
        .change(&trip.id, None, |t| {
            for day in &mut t.days {
                day.photos.retain(|p| !p.is_video());
            }
            Ok(())
        })
        .unwrap();
    build(&app, &trip.id).await;
    assert!(of_videos(&app, &trip, "img").is_empty());
    assert!(!site::folder(&app.paths.trips, &trip.id)
        .join("clips")
        .exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_small_copy_says_nothing_of_where_when_and_with_what() {
    let made = tempfile::tempdir().unwrap();
    let phone = made.path().join("phone.mov");
    std::fs::write(made.path().join("sea.mp4"), SEA).unwrap();
    let plain = made.path().join("plain.mov");
    let status = ffmpeg()
        .args(["-v", "error", "-i"])
        .arg(made.path().join("sea.mp4"))
        .args(["-t", "3", "-c:v", "libx264", "-preset", "ultrafast"])
        .args(["-c:a", "aac"])
        .arg(&plain)
        .status()
        .unwrap();
    assert!(status.success());
    // As a phone held upright writes it: turned, with a place and a name.
    let status = ffmpeg()
        .args(["-v", "error", "-display_rotation", "90", "-i"])
        .arg(&plain)
        .args(["-map", "0", "-c", "copy"])
        .args(["-movflags", "use_metadata_tags"])
        .args(["-metadata", "location=+35.3387+024.3015/"])
        .args([
            "-metadata",
            "com.apple.quicktime.location.ISO6709=+35.3387+024.3015/",
        ])
        .args(["-metadata", "com.apple.quicktime.model=iPhone 15"])
        .args(["-metadata", "creation_time=2026-08-01T09:00:00Z"])
        .args(["-metadata:s:v", "handler_name=Core Media Video"])
        .arg(&phone)
        .status()
        .unwrap();
    assert!(status.success());
    let phone = std::fs::read(phone).unwrap();
    let secrets = ["+35.3387", "iPhone", "ISO6709", "Core Media", "Lavf"];
    let has = |bytes: &[u8], what: &str| bytes.windows(what.len()).any(|w| w == what.as_bytes());
    for secret in &secrets[..4] {
        assert!(has(&phone, secret), "{secret} isn't there to begin with");
    }

    let (app, _dirs) = app_with(&[("2026/08/20260801_120000.mov", &phone)]).await;
    let trip = trip(&app, "2026-08-01", "2026-08-01").await;
    assert_eq!(trip.clips().count(), 1);
    let trip = build(&app, &trip.id).await;
    let files = of_videos(&app, &trip, "clips");
    let file = site::folder(&app.paths.trips, &trip.id)
        .join("clips")
        .join(&files[0]);
    let copy = std::fs::read(&file).unwrap();
    for secret in &secrets {
        assert!(!has(&copy, secret), "{secret}");
    }
    let about = about(&file);
    assert!(!about.contains("creation_time"), "{about}");
    // Upright by itself, without a note that says to turn it.
    assert!(about.contains("360x640") && !about.contains("rotation"));
    assert!(html(&app, &trip).contains("aspect-ratio:360/640"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_trip_of_only_videos_opens_with_one_and_leaves_out_what_cannot_be_read() {
    let (app, _dirs) = app_with(&[
        ("2026/08/20260801_100000.mp4", SEA),
        (
            "2026/08/20260802_110000.avi",
            include_bytes!("../src/clips/harbour.avi"),
        ),
        ("2026/08/20260801_150000.mp4", &SEA[..3000]),
    ])
    .await;
    let library = app.library().unwrap();
    let ids: Vec<i64> = (library.gallery(Which::All).unwrap().iter())
        .flat_map(|d| d.ids.clone())
        .collect();
    assert_eq!(ids.len(), 3);
    let made = json!({ "title": "Only films", "photo_ids": ids, "undated_day": "2026-08-02" });
    let made = ask(&app, "POST", "/api/trips", Some(made)).await;
    let id = made["id"].as_str().unwrap();
    until("the site", || {
        app.trips.load(id).unwrap().built.is_some() && !app.making.working()
    })
    .await;

    let trip = app.trips.load(id).unwrap();
    let built = trip.built.clone().unwrap();
    assert_eq!((built.photos, built.videos), (0, 2));
    assert_eq!(built.without.len(), 1);
    assert_eq!(built.without[0].why, Why::Unread);
    let page = html(&app, &trip);
    assert_eq!(page.matches("class=\"ph clip\"").count(), 2);
    assert_eq!(page.matches("<article").count(), 2);
    let cover = page.split("fetchpriority").next().unwrap();
    let cover = cover.rsplit("<img src=\"img/").next().unwrap();
    assert!(cover.starts_with('v'), "no cover");
    assert!(!of_videos(&app, &trip, "clips")
        .iter()
        .any(|f| f.ends_with(".part")));

    let cards = ask(&app, "GET", "/api/trips", None).await;
    assert_eq!(
        (&cards[0]["photos"], &cards[0]["videos"]),
        (&json!(0), &json!(3))
    );
    site::build_home(&app.paths.trips, &app.trips.all(), "Ours").unwrap();
    let home = site::home_folder(&app.paths.trips);
    let page = std::fs::read_to_string(home.join("index.html")).unwrap();
    assert!(page.contains("<p>1 trip</p>") && page.contains("<img"));
}

#[tokio::test(flavor = "multi_thread")]
async fn the_photos_come_first_when_there_is_little_room() {
    let (app, _home) = common::app().await;
    common::install_film(&app);
    let trip = trip(&app, "2026-07-11", "2026-07-16").await;
    let root = app.library().unwrap();
    let build = |budget: u64, film: bool| {
        let tool = wayleaf::film::program(&app.paths).filter(|_| film);
        let built = site::build(
            &root,
            &app.paths.trips,
            &trip,
            budget,
            tool.as_deref(),
            &Handle::quiet(),
        )
        .unwrap();
        (built, photo_bytes(&app, &trip))
    };
    tokio::task::block_in_place(|| {
        let (alone, photos) = build(3_000_000, false);
        let (small, beside) = build(3_000_000, true);
        assert_eq!(photos, beside, "a photo was made smaller for a video");
        assert_eq!(small.photos, trip.stills().count());
        assert!(small.bytes <= 3_000_000.max(alone.bytes), "{}", small.bytes);

        // No room at all: the photos stay, and the site says which it lacks.
        let (none, beside) = build(alone.bytes, true);
        assert_eq!(none.photos, trip.stills().count());
        assert_eq!(none.videos + none.without.len(), 2);
        assert!(none.without.iter().all(|w| w.why == Why::Room));
        assert!(!none.without.is_empty());
        assert!(!beside.is_empty());
        assert_eq!(of_videos(&app, &trip, "clips").len(), none.videos);
    });
}

#[tokio::test(flavor = "multi_thread")]
async fn a_part_that_was_chosen_is_what_plays() {
    let (app, _home) = common::app().await;
    common::install_film(&app);
    let trip = trip(&app, "2026-07-14", "2026-07-14").await;
    let trip = build(&app, &trip.id).await;
    let length = |app: &App| {
        let files = of_videos(app, &trip, "clips");
        assert_eq!(files.len(), 1);
        seconds(
            &site::folder(&app.paths.trips, &trip.id)
                .join("clips")
                .join(&files[0]),
        )
    };
    let whole = length(&app);
    assert!((whole - 8.0).abs() < 0.3, "{whole}");

    // As the page sends it.
    let uri = format!("/api/trips/{}", trip.id);
    let mut edit = ask(&app, "GET", &uri, None).await;
    let of = |p: &TripPhoto| (p.is_video(), p.clip);
    for p in edit["days"][0]["photos"].as_array_mut().unwrap() {
        p["clip"] = json!({ "from": 2000, "to": 5000 });
    }
    let edit: serde_json::Map<_, _> = edit
        .as_object()
        .unwrap()
        .iter()
        .filter(|(k, _)| {
            [
                "rev",
                "title",
                "subtitle",
                "intro",
                "cover",
                "days",
                "tickets",
                "map",
                "searchable",
            ]
            .contains(&k.as_str())
        })
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    ask(&app, "PUT", &uri, Some(edit.into())).await;
    let now = app.trips.load(&trip.id).unwrap();
    for p in now.photos() {
        let cut = p.is_video().then_some(Cut {
            from: 2000,
            to: 5000,
        });
        assert_eq!(of(p), (p.is_video(), cut));
    }
    build(&app, &trip.id).await;
    let part = length(&app);
    assert!((part - 3.0).abs() < 0.3, "{part}");
}
