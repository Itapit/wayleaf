//! Making a trip from the samples and editing it, through the app's own
//! web address.

use crate::common::{self, ask, send};
use axum::http::StatusCode;
use serde_json::{json, Value};

/// What the editor sends back for a trip.
fn edit(trip: &Value) -> Value {
    let mut out = trip.clone();
    out.as_object_mut().unwrap().retain(|k, _| {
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
    });
    out
}

async fn make(app: &wayleaf::app::App, which: &str) -> Value {
    let found = ask(app, "GET", "/api/found", None).await;
    let id = found
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["start"].as_str().unwrap().starts_with(which))
        .unwrap()["id"]
        .clone();
    ask(app, "POST", "/api/trips", Some(json!({ "journey": id }))).await
}

#[tokio::test(flavor = "multi_thread")]
async fn a_trek_with_its_track() {
    let (app, home) = common::app().await;
    let trip = make(&app, "2026-04").await;
    let id = trip["id"].as_str().unwrap().to_string();
    assert_eq!(trip["days"].as_array().unwrap().len(), 4);

    let gpx = std::fs::read(&common::samples().gpx).unwrap();
    let uri = format!("/api/trips/{id}/tracks?name=Sea%20to%20Sea.gpx");
    let (status, trip) = send(&app, "POST", &uri, gpx).await;
    assert_eq!(status, StatusCode::OK, "{trip}");
    assert_eq!(trip["fits"], "trek");
    assert_eq!(trip["tracks"][0]["file"], "sea-to-sea.gpx");
    assert!(
        trip["title"].as_str().unwrap().contains(" to "),
        "{}",
        trip["title"]
    );
    assert!(
        trip["subtitle"]
            .as_str()
            .unwrap()
            .contains("km on foot in Israel, April 2026"),
        "{}",
        trip["subtitle"]
    );
    // Each day's title is where it went, and every day has photos.
    for day in trip["days"].as_array().unwrap() {
        assert!(!day["title"].as_str().unwrap().is_empty(), "{day}");
        assert!((3..=12).contains(&day["photos"].as_array().unwrap().len()));
    }
    assert!(home
        .path()
        .join(format!("Trips/{id}/tracks/sea-to-sea.gpx"))
        .is_file());

    let (status, answer) = send(&app, "POST", &uri, b"not a track".to_vec()).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(answer["error"], "That isn't a GPX file");

    let trip = ask(
        &app,
        "DELETE",
        &format!("/api/trips/{id}/tracks/sea-to-sea.gpx"),
        None,
    )
    .await;
    assert!(trip["tracks"].as_array().unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_beach_week_is_edited() {
    let (app, home) = common::app().await;
    let trip = make(&app, "2026-07").await;
    assert_eq!(trip["fits"], "beach", "{}", trip["fits_because"]);
    let id = trip["id"].as_str().unwrap().to_string();
    let uri = format!("/api/trips/{id}");
    assert_eq!(trip["subtitle"], "Seven days by the sea, July 2026");

    // Older trips that saved a style or shape keep both across edits.
    app.trips
        .note(&id, |t| {
            t.style = Some(wayleaf::trips::Style::City);
            t.shape = Some(wayleaf::trips::Shape::Wall);
        })
        .unwrap();

    // Turn a day around, crop, caption, cover, title.
    let mut change = edit(&trip);
    change["title"] = json!("Crete, slowly");
    let photos = change["days"][1]["photos"].as_array_mut().unwrap();
    photos.reverse();
    photos[0]["caption"] = json!("הים בבוקר");
    photos[0]["crop"] = json!({ "x": 0.1, "y": 0.1, "w": 0.5, "h": 0.5 });
    let first = photos[0]["id"].clone();
    change["cover"] = first.clone();
    let saved = ask(&app, "PUT", &uri, Some(change.clone())).await;
    assert_eq!(saved["title"], "Crete, slowly");
    assert_eq!(saved["style"], "city");
    assert_eq!(saved["shape"], "wall");
    assert_eq!(saved["days"][1]["photos"][0]["id"], first);
    assert_eq!(saved["days"][1]["photos"][0]["caption_by"], "you");
    assert_eq!(saved["cover"], first);
    assert_eq!(
        saved["rev"].as_u64().unwrap(),
        trip["rev"].as_u64().unwrap() + 1
    );
    assert_eq!(ask(&app, "GET", &uri, None).await, saved);
    // Reset to automatic beach style so the rest of the test checks beach wording.
    app.trips
        .note(&id, |t| {
            t.style = None;
            t.shape = None;
        })
        .unwrap();
    let saved = ask(&app, "GET", &uri, None).await;

    // The same edit again comes from a page that is behind.
    let (status, answer) = send(&app, "PUT", &uri, change.to_string().into_bytes()).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert!(answer["error"].as_str().unwrap().contains("another window"));

    // Facts from the page aren't believed, and strangers' photos are left out.
    let mut change = edit(&saved);
    change["days"][1]["photos"][0]["path"] = json!("../../etc/passwd");
    change["days"][1]["photos"]
        .as_array_mut()
        .unwrap()
        .push(json!({ "id": 987654 }));
    let again = ask(&app, "PUT", &uri, Some(change)).await;
    assert_eq!(again["days"], saved["days"]);

    // Cut the last two days, then put one back: it gets photos again.
    let dates = |rev: &Value, end: &str| json!({ "rev": rev, "start": "2026-07-11", "end": end });
    let shorter = ask(
        &app,
        "POST",
        &format!("{uri}/dates"),
        Some(dates(&again["rev"], "2026-07-15")),
    )
    .await;
    assert_eq!(shorter["days"].as_array().unwrap().len(), 5);
    assert_eq!(shorter["title"], "Crete, slowly");
    assert_eq!(shorter["subtitle"], "Five days by the sea, July 2026");
    let longer = ask(
        &app,
        "POST",
        &format!("{uri}/dates"),
        Some(dates(&shorter["rev"], "2026-07-16")),
    )
    .await;
    assert!(!longer["days"][5]["photos"].as_array().unwrap().is_empty());
    assert_eq!(longer["days"][1], shorter["days"][1]);
    let backwards = json!({ "rev": longer["rev"], "start": "2026-07-16", "end": "2026-07-11" });
    let (status, _) = send(
        &app,
        "POST",
        &format!("{uri}/dates"),
        backwards.to_string().into_bytes(),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // Deleting puts the folder aside; it comes back whole.
    ask(&app, "DELETE", &uri, None).await;
    assert!(ask(&app, "GET", "/api/trips", None)
        .await
        .as_array()
        .unwrap()
        .is_empty());
    assert!(!home.path().join("Trips").join(&id).exists());
    let back = ask(&app, "POST", &format!("{uri}/restore"), Some(json!({}))).await;
    assert_eq!(back, longer);
}

#[tokio::test(flavor = "multi_thread")]
async fn tickets_keep_their_private_parts() {
    let (app, _home) = common::app().await;
    let trip = make(&app, "2026-07").await;
    let id = trip["id"].as_str().unwrap();
    let mut change = edit(&trip);
    change["tickets"] = json!([{
        "id": "abcd-1234", "kind": "flight", "from": "TLV", "to": "CHQ",
        "starts": "2026-07-11T09:30:00", "detail": "Flight 1", "private": "ref XYZ", "shown": true,
        "file": "../../../secret"
    }]);
    let saved = ask(&app, "PUT", &format!("/api/trips/{id}"), Some(change)).await;
    assert_eq!(saved["tickets"][0]["private"], "ref XYZ");
    assert_eq!(saved["tickets"][0]["file"], Value::Null);

    let uri = format!("/api/trips/{id}/tickets/abcd-1234/file");
    let (status, _) = send(
        &app,
        "PUT",
        &format!("{uri}?name=x.pdf"),
        b"<html>".to_vec(),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (_, saved) = send(
        &app,
        "PUT",
        &format!("{uri}?name=x.pdf"),
        b"%PDF-1.7".to_vec(),
    )
    .await;
    assert_eq!(saved["tickets"][0]["file"], "x.pdf");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_trip_from_dates_and_bad_addresses() {
    let (app, _home) = common::app().await;
    let trip = ask(
        &app,
        "POST",
        "/api/trips",
        Some(json!({ "start": "2026-07-12", "end": "2026-07-13" })),
    )
    .await;
    assert_eq!(trip["days"].as_array().unwrap().len(), 2);
    let second = ask(
        &app,
        "POST",
        "/api/trips",
        Some(json!({ "start": "2026-07-12", "end": "2026-07-13" })),
    )
    .await;
    assert_ne!(trip["id"], second["id"]);
    for uri in [
        "/api/trips/..%2F..%2Fetc",
        "/api/trips/nope",
        "/api/trips/.deleted",
    ] {
        let (status, answer) = send(&app, "GET", uri, Vec::new()).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{uri}");
        assert_eq!(answer["error"], "There's no such trip");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn found_trips_come_newest_first_and_only_once() {
    let (app, _home) = common::app().await;
    let found = ask(&app, "GET", "/api/found", None).await;
    let starts: Vec<&str> = found
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["start"].as_str().unwrap())
        .collect();
    assert!(starts[0].starts_with("2026-07") && starts[1].starts_with("2026-04"));
    assert!(found
        .as_array()
        .unwrap()
        .iter()
        .all(|f| f["trip"].is_null()));

    // A trip made from dates that hold the whole beach week is that week.
    let dates = json!({ "start": "2026-07-10", "end": "2026-07-19" });
    let trip = ask(&app, "POST", "/api/trips", Some(dates)).await;
    let found = ask(&app, "GET", "/api/found", None).await;
    assert_eq!(found[0]["trip"], trip["id"]);
    assert!(found[1]["trip"].is_null());
}
