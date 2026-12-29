//! Trips that make themselves: the site, the captions, and the line they wait in.
//! The caption model is played by `tests/data/llama-server`, which is started
//! like the real one.
#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use crate::common::{self, ask, until};
use serde_json::{json, Value};
use wayleaf::ai::files::SMALL;
use wayleaf::app::App;
use wayleaf::jobs::Event;
use wayleaf::paths::Paths;
use wayleaf::trips::{By, Trip};

/// Install the stand-in. Every answer takes this many seconds.
fn install(app: &App, pause: f32) {
    let ai = app.paths.ai();
    let dir = ai.join("assistant");
    std::fs::create_dir_all(&dir).unwrap();
    let program = dir.join("llama-server");
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/llama-server");
    std::fs::copy(script, &program).unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    for file in [&SMALL.pen, &SMALL.eyes] {
        std::fs::write(ai.join(file.name), b"").unwrap();
    }
    answers_take(app, pause);
    app.change_settings(|s| s.caption_model = Some(wayleaf::ai::local::Size::Small))
        .unwrap();
}

fn answers_take(app: &App, seconds: f32) {
    let file = app.paths.ai().join("assistant/pause");
    std::fs::write(file, seconds.to_string()).unwrap();
}

/// An app on the samples, with something to say about most photos.
async fn app() -> (App, tempfile::TempDir) {
    let library = common::scanned().await;
    let day = |d| chrono::NaiveDate::from_ymd_opt(2026, 7, d).unwrap();
    let photos = library.photos_between(day(1), day(31)).unwrap();
    let ids: Vec<i64> = photos.iter().map(|p| p.id).collect();
    let own = library.clone();
    tokio::task::spawn_blocking(move || own.set_favourites(&ids, true).unwrap())
        .await
        .unwrap();
    common::app_on(library)
}

async fn beach(app: &App) -> String {
    let days = json!({ "start": "2026-07-11", "end": "2026-07-13" });
    let trip = ask(app, "POST", "/api/trips", Some(days)).await;
    trip["id"].as_str().unwrap().into()
}

fn load(app: &App, id: &str) -> Trip {
    app.trips.load(id).unwrap()
}

fn captions(trip: &Trip) -> Vec<(i64, String)> {
    trip.photos()
        .filter(|p| !p.caption.is_empty())
        .map(|p| (p.photo.id, p.caption.clone()))
        .collect()
}

fn written(app: &App, id: &str) -> usize {
    captions(&load(app, id)).len()
}

async fn still(app: &App) {
    until("the line", || !app.making.working()).await;
}

fn page(app: &App, id: &str) -> String {
    std::fs::read_to_string(app.paths.trips.join(id).join("site/index.html")).unwrap()
}

async fn state(app: &App) -> Value {
    ask(app, "GET", "/api/state", None).await["making"].take()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_trip_makes_its_site_and_captions_and_keeps_what_is_typed_meanwhile() {
    let (app, _home) = app().await;
    install(&app, 0.4);
    let mut events = app.jobs.subscribe();
    let id = beach(&app).await;
    until("the first caption", || written(&app, &id) > 0).await;
    // There was a site to look at before that.
    assert!(load(&app, &id).built.is_some());
    let now = state(&app).await["now"].take();
    assert_eq!(
        (&now["trip"], &now["stage"]),
        (&json!(id), &json!("captions"))
    );

    // The person writes on a photo that Wayleaf hasn't come to, or has.
    let mut trip = ask(&app, "GET", &format!("/api/trips/{id}"), None).await;
    let last = trip["days"].as_array_mut().unwrap().last_mut().unwrap();
    let mine = last["photos"][0]["id"].as_i64().unwrap();
    app.trips
        .change(&id, None, |t| {
            let p = t.photos_mut().find(|p| p.photo.id == mine).unwrap();
            p.caption = "My own words".into();
            p.caption_by = Some(By::You);
            Ok(())
        })
        .unwrap();
    answers_take(&app, 0.0);
    still(&app).await;

    let done = load(&app, &id);
    assert!(captions(&done).len() > 3, "{:?}", captions(&done));
    assert!(captions(&done).contains(&(mine, "My own words".into())));
    assert_eq!(done.built.as_ref().unwrap().rev, done.rev);
    for (_, caption) in captions(&done) {
        assert!(page(&app, &id).contains(&caption), "{caption}");
    }
    let made = std::iter::from_fn(|| events.try_recv().ok())
        .filter(|e| matches!(e, Event::Made { trip, .. } if *trip == id))
        .count();
    assert_eq!(made, 1);
    let line = state(&app).await;
    assert_eq!(line, json!({ "now": null, "waiting": [], "stopped": [] }));
}

#[tokio::test(flavor = "multi_thread")]
async fn closing_the_app_keeps_the_line_and_stopping_keeps_the_place() {
    let (first, home) = app().await;
    install(&first, 0.3);
    let (a, b) = (beach(&first).await, beach(&first).await);
    until("a caption", || written(&first, &a) > 0).await;
    // Every trip has a site before the first captions.
    assert!(load(&first, &b).built.is_some());
    let library = first.library().unwrap();
    std::mem::forget(first.hold_making());
    still(&first).await;
    let before = captions(&load(&first, &a));
    assert_eq!(written(&first, &b), 0);

    // The next start goes on where this one ended.
    let next = App::new(Paths::under(home.path()), "test-key".into()).unwrap();
    *next.library.write().unwrap() = Some(library);
    next.follow_line();
    until("the second trip", || written(&next, &b) > 0).await;
    let after = captions(&load(&next, &a));
    assert!(before.iter().all(|c| after.contains(c)));
    assert!(after.len() > before.len());

    // Stopped by the person, it stays stopped, and says so.
    let line = ask(&next, "POST", "/api/making/stop", Some(json!({}))).await;
    assert_eq!(line["now"]["stopping"], true);
    still(&next).await;
    assert_eq!(state(&next).await["stopped"], json!([b]));
    let some = captions(&load(&next, &b));
    next.wake_line();
    still(&next).await;
    assert_eq!(captions(&load(&next, &b)), some);

    let uri = format!("/api/trips/{b}/captions");
    ask(&next, "POST", &uri, Some(json!({ "with": "local" }))).await;
    answers_take(&next, 0.0);
    still(&next).await;
    let all = captions(&load(&next, &b));
    assert!(all.len() > some.len() && some.iter().all(|c| all.contains(c)));
    assert_eq!(all.len(), after.len());
}

#[tokio::test(flavor = "multi_thread")]
async fn without_the_model_the_site_is_made_and_captions_follow_when_it_comes() {
    let (app, _home) = app().await;
    let mut events = app.jobs.subscribe();
    let id = beach(&app).await;
    still(&app).await;
    let trip = load(&app, &id);
    assert_eq!(trip.built.unwrap().rev, trip.rev);
    assert!(std::iter::from_fn(|| events.try_recv().ok()).any(|e| matches!(e, Event::Made { .. })));
    // Nothing that waits for a model is shown as work.
    let line = state(&app).await;
    assert_eq!(line, json!({ "now": null, "waiting": [], "stopped": [] }));

    install(&app, 0.0);
    app.wake_line();
    still(&app).await;
    assert!(written(&app, &id) > 3);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_photo_asked_for_goes_before_other_trips_and_a_deleted_trip_leaves_the_line() {
    let (app, _home) = app().await;
    install(&app, 0.5);
    let (a, b, c) = (beach(&app).await, beach(&app).await, beach(&app).await);
    until("a caption", || written(&app, &a) > 0).await;
    let photo = load(&app, &b).photos().nth(1).unwrap().photo.id;
    let uri = format!("/api/trips/{b}/captions");
    let body = json!({ "with": "local", "photo": photo });
    let line = ask(&app, "POST", &uri, Some(body)).await;
    assert_eq!(line["waiting"].as_array().unwrap().len(), 3, "{line}");
    until("the photo", || written(&app, &b) > 0).await;
    assert_eq!(captions(&load(&app, &b))[0].0, photo);
    assert_eq!(written(&app, &c), 0);

    ask(&app, "DELETE", &format!("/api/trips/{b}"), None).await;
    until("the deleted trip to leave the line", || {
        let line = serde_json::to_string(&app.making.status()).unwrap();
        !line.contains(&format!("{b}\""))
    })
    .await;
    assert!(!app.paths.trips.join(&b).exists());

    ask(
        &app,
        "POST",
        "/api/making/stop",
        Some(json!({ "all": true })),
    )
    .await;
    still(&app).await;
    let mut stopped = state(&app).await["stopped"].take();
    stopped
        .as_array_mut()
        .unwrap()
        .sort_by_key(|t| t.to_string());
    let mut both = vec![a, c];
    both.sort();
    // The first may have been done by then.
    assert!(
        stopped == json!(both) || stopped == json!([both[1]]),
        "{stopped}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn photos_added_by_hand_start_it_and_an_empty_trip_waits_for_them() {
    let (app, _home) = app().await;
    install(&app, 0.0);
    let trip = ask(
        &app,
        "POST",
        "/api/trips",
        Some(json!({ "title": "By hand" })),
    )
    .await;
    let id = trip["id"].as_str().unwrap();
    still(&app).await;
    assert!(load(&app, id).built.is_none());

    let day = chrono::NaiveDate::from_ymd_opt(2026, 7, 11).unwrap();
    let photos = app.library().unwrap().photos_between(day, day).unwrap();
    let ids: Vec<i64> = photos.iter().take(6).map(|p| p.id).collect();
    let uri = format!("/api/trips/{id}/add-photos");
    ask(&app, "POST", &uri, Some(json!({ "photo_ids": ids }))).await;
    still(&app).await;
    let made = load(&app, id);
    assert_eq!(captions(&made).len(), 2);
    assert_eq!(made.built.unwrap().rev, made.rev);
}

#[tokio::test(flavor = "multi_thread")]
async fn starting_fresh_goes_first_and_the_line_goes_on_after_it() {
    let home = tempfile::tempdir().unwrap();
    let photos = home.path().join("Photos");
    common::scanned_into(&photos).await;
    let app = App::new(Paths::under(home.path()), "test-key".into()).unwrap();
    app.follow_line();
    let open = json!({ "path": photos });
    ask(&app, "POST", "/api/library", Some(open)).await;
    until("reading", || !app.jobs.busy()).await;
    install(&app, 1.0);
    let id = beach(&app).await;
    until("captions", || app.jobs.running("captions")).await;
    let place = |t: &Trip| t.photos().map(|p| p.photo.path.clone()).collect::<Vec<_>>();
    let before = place(&load(&app, &id));

    ask(&app, "POST", "/api/library/fresh", Some(json!({}))).await;
    answers_take(&app, 0.0);
    until("the captions", || {
        !app.jobs.busy() && !app.making.working() && written(&app, &id) > 0
    })
    .await;
    let after = load(&app, &id);
    assert_eq!(place(&after), before);
    assert!(after.photos().all(|p| !p.missing));
    assert_eq!(after.built.unwrap().photos, before.len());
}
