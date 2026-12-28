//! Reading photos again, starting fresh, and going back.

mod common;

use std::path::{Path, PathBuf};

use axum::http::StatusCode;
use common::{ask, send};
use serde_json::{json, Value};
use wayleaf::app::App;
use wayleaf::jobs::{Handle, JobState};
use wayleaf::paths::Paths;

/// An app with its own copy of the sample photos, read.
async fn own_app() -> (App, tempfile::TempDir, PathBuf) {
    let home = tempfile::tempdir().unwrap();
    let photos = home.path().join("Photos");
    let from = common::samples().photos.clone();
    for entry in walkdir::WalkDir::new(&from).into_iter().flatten() {
        let rel = entry.path().strip_prefix(&from).unwrap();
        if entry.file_type().is_file() && !rel.starts_with(".photovault") {
            let to = photos.join(rel);
            std::fs::create_dir_all(to.parent().unwrap()).unwrap();
            std::fs::copy(entry.path(), to).unwrap();
        }
    }
    let app = App::new(Paths::under(home.path()), "test-key".into()).unwrap();
    ask(
        &app,
        "POST",
        "/api/library",
        Some(json!({ "path": photos })),
    )
    .await;
    settled(&app).await;
    (app, home, photos)
}

async fn settled(app: &App) {
    for _ in 0..1200 {
        if !app.jobs.busy() {
            for job in app.jobs.list() {
                assert_ne!(job.state, JobState::Failed, "{job:?}");
            }
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    panic!("still busy: {:?}", app.jobs.list());
}

fn photos_of(trip: &Value) -> Vec<Value> {
    trip["days"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|d| d["photos"].as_array().unwrap().clone())
        .collect()
}

/// The path of the photo with this number in a trip.
fn path_of(trip: &Value, id: &Value) -> String {
    photos_of(trip)
        .iter()
        .find(|p| p["id"] == *id)
        .unwrap_or_else(|| panic!("no {id} in the trip"))["path"]
        .as_str()
        .unwrap()
        .to_string()
}

fn named(app: &App) -> (i64, i64) {
    let library = app.library().unwrap();
    let conn = library.conn();
    let count = |sql: &str| conn.query_row(sql, [], |r| r.get(0)).unwrap();
    (
        count("SELECT COUNT(*) FROM face_clusters WHERE name = 'Dana'"),
        count("SELECT COUNT(*) FROM photos WHERE is_favorite = TRUE"),
    )
}

/// Every photo gets the number after its own, so that reading them anew
/// gives numbers that overlap: 2 is 1 again, and 3 is 2.
fn move_numbers_along(app: &App) {
    let library = app.library().unwrap();
    let conn = library.conn();
    let tables: Vec<String> = conn
        .prepare(
            "SELECT m.name FROM sqlite_master m JOIN pragma_table_info(m.name) c
             WHERE m.type = 'table' AND c.name = 'photo_id'",
        )
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .flatten()
        .collect();
    let mut sql = String::from("PRAGMA foreign_keys = OFF; BEGIN;");
    for (table, id) in tables
        .iter()
        .map(|t| (t.as_str(), "photo_id"))
        .chain([("photos", "id")])
    {
        // By way of numbers nobody has, or two would be the same on the way.
        sql += &format!("UPDATE {table} SET {id} = -({id} + 1); UPDATE {table} SET {id} = -{id};");
    }
    sql += "COMMIT; PRAGMA foreign_keys = ON;";
    conn.execute_batch(&sql).unwrap();
}

fn originals(photos: &Path) -> Vec<(PathBuf, u64, std::time::SystemTime)> {
    common::fingerprint(photos)
}

#[tokio::test(flavor = "multi_thread")]
async fn start_fresh_reads_everything_anew_and_can_be_undone() {
    let (app, home, photos) = own_app().await;
    move_numbers_along(&app);
    let found = ask(&app, "GET", "/api/found", None).await;
    assert_eq!(found.as_array().unwrap().len(), 2);
    let trek = found
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["start"].as_str().unwrap().starts_with("2026-04"))
        .unwrap()["id"]
        .clone();
    let trip = ask(&app, "POST", "/api/trips", Some(json!({ "journey": trek }))).await;
    let id = trip["id"].as_str().unwrap().to_string();
    let uri = format!("/api/trips/{id}");

    // A cover, words of the person's own, and a wrong place as an old version left it.
    let mut ids: Vec<i64> = photos_of(&trip)
        .iter()
        .map(|p| p["id"].as_i64().unwrap())
        .collect();
    ids.sort();
    app.trips
        .change(&id, None, |t| {
            t.title = "Our walk".into();
            t.cover = Some(ids[1]);
            t.photos_mut().next().unwrap().caption = "Before breakfast".into();
            Ok(())
        })
        .unwrap();
    {
        let library = app.library().unwrap();
        let conn = library.conn();
        conn.execute(
            "UPDATE photos SET location_city = 'WrongTown', location_country = 'Lebanon'
             WHERE location_country = 'Israel'",
            [],
        )
        .unwrap();
        conn.execute(
            "UPDATE photos SET is_favorite = TRUE WHERE id = ?1",
            [ids[0]],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO face_clusters (name, face_count, photo_count, is_user_named) VALUES ('Dana', 1, 1, 1)",
            [],
        )
        .unwrap();
    }
    let of = app.library().unwrap().id().to_string();
    let album = ask(
        &app,
        "POST",
        &format!("/api/albums?of={of}"),
        Some(json!({ "name": "Best ones", "photos": [ids[0], ids[1]] })),
    )
    .await;
    let to_cover = format!("/api/albums/{}?of={of}", album["id"]);
    let album = ask(&app, "PUT", &to_cover, Some(json!({ "cover": ids[0] }))).await;
    let before = ask(&app, "GET", &uri, None).await;
    let cover = path_of(&before, &before["cover"]);
    let order: Vec<Value> = photos_of(&before)
        .iter()
        .map(|p| p["path"].clone())
        .collect();
    let files = originals(&photos);
    let old_library = ask(&app, "GET", "/api/state", None).await["library"]["id"].clone();
    assert_eq!(
        ask(&app, "GET", "/api/library/again", None).await["kept"],
        Value::Null
    );

    ask(&app, "POST", "/api/library/fresh", Some(json!({}))).await;
    settled(&app).await;

    assert_eq!(originals(&photos), files, "no photo was touched");
    assert_eq!(named(&app), (0, 0));
    let none = ask(&app, "GET", "/api/albums", None).await;
    assert_eq!(none["albums"], json!([]));
    assert_eq!(none["favourites"]["photos"], 0);
    // A page from before has the old numbers: they are other photos now.
    let heart = json!({ "photos": [ids[0]], "yes": true }).to_string();
    let uri_then = format!("/api/favourites?of={of}");
    let (status, _) = send(&app, "POST", &uri_then, heart.into_bytes()).await;
    assert_eq!(status, StatusCode::CONFLICT);
    let library = app.library().unwrap();
    assert_eq!(library.photo_count() as usize, common::samples().count);
    let wrong: i64 = library
        .conn()
        .query_row(
            "SELECT COUNT(*) FROM photos WHERE location_city = 'WrongTown'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(wrong, 0);
    drop(library);
    let state = ask(&app, "GET", "/api/state", None).await;
    assert_ne!(state["library"]["id"], old_library);

    let check = |after: &Value| {
        assert_eq!(path_of(after, &after["cover"]), cover);
        let paths: Vec<Value> = photos_of(after).iter().map(|p| p["path"].clone()).collect();
        assert_eq!(paths, order);
        assert_eq!(after["title"], "Our walk");
        assert_eq!(after["fits"], before["fits"]);
        assert_eq!(photos_of(after)[0]["caption"], "Before breakfast");
        assert!(photos_of(after).iter().all(|p| p["missing"] == false));
    };
    let after = ask(&app, "GET", &uri, None).await;
    check(&after);
    let new: Vec<i64> = photos_of(&after)
        .iter()
        .map(|p| p["id"].as_i64().unwrap())
        .collect();
    assert!(
        after["cover"] != before["cover"] && new.iter().any(|n| ids.contains(n)),
        "the numbers must overlap for this to say anything"
    );
    assert!(photos_of(&after).iter().all(|p| p["country"] == "Israel"));
    assert_eq!(
        ask(&app, "GET", "/api/found", None)
            .await
            .as_array()
            .unwrap()
            .len(),
        2
    );

    // A page opened before still has the old numbers: it must not save them.
    let mut stale = before.clone();
    stale.as_object_mut().unwrap().retain(|k, _| {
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
    let (status, _) = send(&app, "PUT", &uri, stale.to_string().into_bytes()).await;
    assert_eq!(status, StatusCode::CONFLICT);

    // A second time removes what was kept, so that has to be agreed to.
    let (status, _) = send(&app, "POST", "/api/library/fresh", b"{}".to_vec()).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // A photo that came in between.
    let mut other = std::fs::read(photos.join(&cover)).unwrap();
    other.extend_from_slice(b"another");
    std::fs::create_dir_all(photos.join("2020/01")).unwrap();
    std::fs::write(photos.join("2020/01/a.jpg"), other).unwrap();
    let files = originals(&photos);

    ask(&app, "POST", "/api/library/back", Some(json!({}))).await;
    settled(&app).await;
    assert_eq!(named(&app), (1, 1), "names and favourites are back");
    assert_eq!(
        ask(&app, "GET", "/api/albums", None).await["albums"],
        json!([album]),
        "and albums, with the chosen cover"
    );
    check(&ask(&app, "GET", &uri, None).await);
    assert_eq!(
        app.library().unwrap().photo_count() as usize,
        common::samples().count + 1,
        "and the photo that is new since"
    );
    assert_eq!(
        ask(&app, "GET", "/api/state", None).await["library"]["id"],
        old_library
    );

    ask(
        &app,
        "POST",
        "/api/library/fresh",
        Some(json!({ "replace": true })),
    )
    .await;
    settled(&app).await;
    assert_eq!(wayleaf::again::kept(&photos).len(), 1, "only the last one");
    assert_eq!(originals(&photos), files);
    drop(home);
}

#[tokio::test(flavor = "multi_thread")]
async fn start_fresh_leaves_a_library_that_is_open_elsewhere() {
    let (app, _home, photos) = own_app().await;
    let smriti = smriti::db::Database::open_for_drive(&photos).unwrap();
    let (status, said) = send(&app, "POST", "/api/library/fresh", b"{}".to_vec()).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(said["error"].as_str().unwrap().contains("Smriti"), "{said}");
    assert!(wayleaf::again::kept(&photos).is_empty());
    assert_eq!(
        app.library().unwrap().photo_count() as usize,
        common::samples().count
    );
    drop(smriti);

    // Nor while Wayleaf itself is at work on it.
    let faces = app.jobs.start("faces", None, |job| async move {
        while !job.stopped() {
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
        Ok(None)
    });
    let (status, _) = send(&app, "POST", "/api/library/fresh", b"{}".to_vec()).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(wayleaf::again::kept(&photos).is_empty());
    app.jobs.stop(faces.id);
    settled(&app).await;
    ask(&app, "POST", "/api/library/fresh", Some(json!({}))).await;
    settled(&app).await;
}

/// Place names that arrive while Start fresh is under way start work of their
/// own. That once came before the photos were read, and Start fresh gave up
/// with the old index put aside and nothing in the new one.
#[tokio::test(flavor = "multi_thread")]
async fn place_names_that_arrive_wait_for_start_fresh() {
    let (app, _home, photos) = own_app().await;
    // Each trip is looked at again before the photos are read, which takes time.
    for day in 11..=17 {
        let day = format!("2026-07-{day}");
        let one = json!({ "start": day, "end": day });
        ask(&app, "POST", "/api/trips", Some(one)).await;
    }
    // They arrive as soon as the old index is put aside.
    let arriving = tokio::spawn({
        let (app, photos) = (app.clone(), photos.clone());
        async move {
            while wayleaf::again::kept(&photos).is_empty() {
                tokio::time::sleep(std::time::Duration::from_millis(1)).await;
            }
            app.maybe_backfill_places();
        }
    });
    let fresh = common::send(&app, "POST", "/api/library/fresh", b"{}".to_vec()).await;
    assert!(fresh.0.is_success(), "{}", fresh.1);
    arriving.await.unwrap();
    settled(&app).await;
    let read = app.library().unwrap().photo_count() as usize;
    assert_eq!(read, common::samples().count);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_stopped_fresh_start_gives_trips_back_what_it_read() {
    let (app, _home, _photos) = own_app().await;
    let trip = ask(
        &app,
        "POST",
        "/api/trips",
        Some(json!({ "start": "2026-07-11", "end": "2026-07-17" })),
    )
    .await;
    let uri = format!("/api/trips/{}", trip["id"].as_str().unwrap());
    let job = ask(&app, "POST", "/api/library/fresh", Some(json!({}))).await;
    ask(
        &app,
        "POST",
        &format!("/api/jobs/{}/stop", job["id"]),
        Some(json!({})),
    )
    .await;
    settled(&app).await;
    // Opened while photos are missing: nothing is lost by it.
    let between = ask(&app, "GET", &uri, None).await;
    assert_eq!(photos_of(&between).len(), photos_of(&trip).len());
    ask(&app, "POST", "/api/library/scan", Some(json!({}))).await;
    settled(&app).await;
    let after = ask(&app, "GET", &uri, None).await;
    let paths =
        |t: &Value| -> Vec<Value> { photos_of(t).iter().map(|p| p["path"].clone()).collect() };
    assert_eq!(paths(&after), paths(&trip));
    assert!(photos_of(&after).iter().all(|p| p["missing"] == false));
    assert_eq!(
        path_of(&after, &after["cover"]),
        path_of(&trip, &trip["cover"])
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn reading_dates_again_carries_on_and_remembers_its_version() {
    let (app, _home, _photos) = own_app().await;
    let library = app.library().unwrap();
    let state = |app: &App| {
        let app = app.clone();
        async move {
            let all = ask(&app, "GET", "/api/library/again", None).await["steps"].clone();
            let one = all
                .as_array()
                .unwrap()
                .iter()
                .find(|s| s["id"] == "details")
                .unwrap()
                .clone();
            (one["outdated"] == true, one["unfinished"] == true)
        }
    };
    assert_eq!(
        state(&app).await,
        (false, false),
        "a new library is up to date"
    );

    // As an older version left it, stopped after the first photo.
    {
        let conn = library.conn();
        let set = |key: &str, value: &str| {
            conn.execute(
                "INSERT OR REPLACE INTO library_meta (key, value) VALUES (?1, ?2)",
                [key, value],
            )
            .unwrap();
        };
        set("wayleaf.done.details", "0");
        set(
            "wayleaf.again.details",
            &format!("2026-12-28 08:00:00|{}", wayleaf::again::DETAILS_VERSION),
        );
        conn.execute("UPDATE photos SET date_taken = NULL WHERE id IN (1, 2)", [])
            .unwrap();
        conn.execute(
            "UPDATE photos SET metadata_extracted = FALSE WHERE id = 2",
            [],
        )
        .unwrap();
    }
    assert_eq!(state(&app).await, (true, true));
    library.clone().reread_all(Handle::quiet()).await.unwrap();
    let undated: Vec<i64> = library
        .conn()
        .prepare("SELECT id FROM photos WHERE date_taken IS NULL")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .flatten()
        .collect();
    assert_eq!(undated, [1], "only what was left is read");
    assert_eq!(state(&app).await, (false, false));

    library.clone().reread_all(Handle::quiet()).await.unwrap();
    assert_eq!(library.stats().no_date, 0, "the next one reads them all");
}
