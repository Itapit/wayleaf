//! Trips are shown with the photo folder they came from.

use std::path::{Path, PathBuf};

use axum::http::StatusCode;
use serde_json::{json, Value};
use wayleaf::app::App;
use wayleaf::paths::Paths;

use crate::common::{self, ask, send};

struct Two {
    app: App,
    home: tempfile::TempDir,
    /// Everything, and a folder with only the beach.
    family: PathBuf,
    holiday: PathBuf,
}

impl Two {
    async fn new() -> Self {
        let home = tempfile::tempdir().unwrap();
        let (family, holiday) = (home.path().join("Family"), home.path().join("Holiday"));
        common::scanned_into(&family).await;
        // The same photos as in the family's folder, straight in their own.
        std::fs::create_dir(&holiday).unwrap();
        for (path, ..) in common::fingerprint(&family.join("2026/07")) {
            std::fs::copy(&path, holiday.join(path.file_name().unwrap())).unwrap();
        }
        let app = App::new(Paths::under(home.path()), "test-key".into()).unwrap();
        Self {
            app,
            home,
            family,
            holiday,
        }
    }

    async fn open(&self, folder: &Path) {
        let body = Some(json!({ "path": folder }));
        ask(&self.app, "POST", "/api/library", body).await;
        self.settled().await;
    }

    async fn settled(&self) {
        let still = || !self.app.jobs.busy() && !self.app.making.working();
        common::until("the app", still).await;
    }

    async fn make(&self, nth: usize) -> String {
        let found = ask(&self.app, "GET", "/api/found", None).await;
        let body = Some(json!({ "journey": found[nth]["id"] }));
        let trip = ask(&self.app, "POST", "/api/trips", body).await;
        self.settled().await;
        trip["id"].as_str().unwrap().to_string()
    }

    async fn shown(&self) -> Vec<String> {
        let trips = ask(&self.app, "GET", "/api/trips", None).await;
        let mut ids: Vec<String> = trips
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["id"].as_str().unwrap().to_string())
            .collect();
        ids.sort();
        ids
    }

    fn file(&self, trip: &str) -> PathBuf {
        self.home.path().join("Trips").join(trip).join("trip.json")
    }

    /// As it was written before folders were noted.
    fn age(&self, trip: &str) {
        let mut json: Value =
            serde_json::from_slice(&std::fs::read(self.file(trip)).unwrap()).unwrap();
        json.as_object_mut().unwrap().remove("folder").unwrap();
        std::fs::write(self.file(trip), json.to_string()).unwrap();
    }

    fn missing(&self, trip: &str) -> usize {
        let trip = self.app.trips.load(trip).unwrap();
        trip.photos().filter(|p| p.missing).count()
    }
}

fn sorted(ids: &[&String]) -> Vec<String> {
    let mut ids: Vec<String> = ids.iter().map(|id| id.to_string()).collect();
    ids.sort();
    ids
}

#[tokio::test(flavor = "multi_thread")]
async fn each_folder_shows_its_own_trips_on_every_page() {
    let two = Two::new().await;
    two.open(&two.family).await;
    let (a, b) = (two.make(0).await, two.make(1).await);
    let before = std::fs::read(two.file(&a)).unwrap();

    two.open(&two.holiday).await;
    assert_eq!(two.shown().await, Vec::<String>::new());
    let there = ask(&two.app, "GET", "/api/trips/elsewhere", None).await;
    assert_eq!(there, json!([{ "path": two.family, "trips": 2 }]));
    // Found again here, as nobody made a trip of it in this folder.
    let found = ask(&two.app, "GET", "/api/found", None).await;
    assert_eq!(found[0]["trip"], Value::Null, "{found}");
    // The site with all trips has only this folder's.
    let own = two.make(0).await;
    let home = ask(&two.app, "GET", "/api/home", None).await;
    assert_eq!(home["sites"], 1);
    // A photo's own trip.
    let trip = two.app.trips.load(&own).unwrap();
    let id = trip.photos().next().unwrap().photo.id;
    let about = ask(&two.app, "GET", &format!("/api/photos/{id}/about"), None).await;
    assert_eq!(about["trips"].as_array().unwrap().len(), 1, "{about}");
    assert_eq!(about["trips"][0]["id"], json!(own));

    // An old page can't touch the other folder's trip, and nothing did.
    for (method, at) in [("GET", ""), ("PUT", ""), ("DELETE", ""), ("POST", "/site")] {
        let at = format!("/api/trips/{a}{at}");
        let (status, says) = send(&two.app, method, &at, b"{}".to_vec()).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{method} {at}");
        assert!(says["error"].as_str().unwrap().contains("another folder"));
    }
    assert_eq!(std::fs::read(two.file(&a)).unwrap(), before);

    two.open(&two.family).await;
    assert_eq!(two.shown().await, sorted(&[&a, &b]));
    assert_eq!((two.missing(&a), two.missing(&b)), (0, 0));
}

#[tokio::test(flavor = "multi_thread")]
async fn what_waits_for_another_folder_goes_on_there() {
    let two = Two::new().await;
    two.open(&two.family).await;
    let trip = two.make(0).await;
    two.app.trips.note(&trip, |t| t.built = None).unwrap();
    let whole = two.app.trips.load(&trip).unwrap();

    two.open(&two.holiday).await;
    two.app.make_by_itself(&whole);
    two.settled().await;
    assert!(two.app.trips.load(&trip).unwrap().built.is_none());
    assert_eq!(two.missing(&trip), 0);

    two.open(&two.family).await;
    common::until("its site", || {
        two.app.trips.load(&trip).unwrap().built.is_some()
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_moved_folder_a_fresh_start_and_a_lost_index_keep_their_trips() {
    let mut two = Two::new().await;
    two.open(&two.family).await;
    let trip = two.make(0).await;

    // The drive has another letter.
    let moved = two.home.path().join("Drive E");
    two.open(&two.holiday).await;
    std::fs::rename(&two.family, &moved).unwrap();
    two.family = moved.clone();
    // Not there under its old name, and what is open stays.
    let gone = json!({ "path": two.home.path().join("Family") }).to_string();
    let (status, _) = send(&two.app, "POST", "/api/library", gone.into_bytes()).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(two.shown().await, Vec::<String>::new());
    two.open(&moved).await;
    assert_eq!(two.shown().await, sorted(&[&trip]));
    let folder = two.app.trips.load(&trip).unwrap().folder.unwrap();
    assert_eq!(folder.path, moved.display().to_string());

    // Start fresh, at once and not only when all is read.
    ask(&two.app, "POST", "/api/library/fresh", Some(json!({}))).await;
    assert_eq!(two.shown().await, sorted(&[&trip]));
    two.settled().await;
    ask(&two.app, "POST", "/api/library/back", Some(json!({}))).await;
    assert_eq!(two.shown().await, sorted(&[&trip]));
    two.settled().await;

    // Someone deleted the index: found again by its photos.
    two.open(&two.holiday).await;
    std::fs::remove_dir_all(moved.join(".photovault")).unwrap();
    two.open(&moved).await;
    assert_eq!(two.shown().await, sorted(&[&trip]));
    assert_eq!(two.missing(&trip), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn older_trips_are_shown_until_their_folder_is_known() {
    let two = Two::new().await;
    two.open(&two.family).await;
    let trip = two.make(0).await;
    two.open(&two.holiday).await;
    two.age(&trip);

    // The very same photos are here, but not where the trip has them.
    two.open(&two.holiday).await;
    assert_eq!(two.shown().await, sorted(&[&trip]));
    assert!(two.app.trips.load(&trip).unwrap().folder.is_none());

    // Known once its own folder is open, also right after the app starts.
    two.app.close();
    let app = App::new(Paths::under(two.home.path()), "test-key".into()).unwrap();
    let two = Two { app, ..two };
    two.app
        .change_settings(|s| s.set_library(&two.family))
        .unwrap();
    two.app.reopen();
    assert_eq!(two.shown().await, sorted(&[&trip]));
    two.open(&two.holiday).await;
    assert_eq!(two.shown().await, Vec::<String>::new());
}
