//! Place-name backfill, Israel villages, `Library::find` naming, and safe trip refresh.

mod common;

use std::io::BufReader;
use std::sync::Arc;

use rusqlite::Connection;
use smriti::services::places;
use wayleaf::app::App;
use wayleaf::engine::{names_outdated, naming_version, Library, GEOCODING_VERSION_KEY};
use wayleaf::jobs::Handle;
use wayleaf::paths::Paths;
use wayleaf::story::{self, From};
use wayleaf::trips::{By, Trip};

/// Tests in this file adjust `SMRITI_ASSET_DIR`, so run them one at a time.
static ENV_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn copy_sample_photos(month: &str, into: &std::path::Path, limit: usize) {
    let dest = into.join("Photos").join(month);
    std::fs::create_dir_all(&dest).unwrap();
    let mut files: Vec<_> = std::fs::read_dir(common::samples().photos.join(month))
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "jpg"))
        .collect();
    files.sort();
    for src in files.into_iter().take(limit) {
        std::fs::copy(&src, dest.join(src.file_name().unwrap())).unwrap();
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn backfill_fixes_wrong_names_once_resumes_after_stop_and_uses_israel_villages() {
    let _guard = ENV_LOCK.lock().await;
    let assets = tempfile::tempdir().unwrap();
    std::env::set_var("SMRITI_ASSET_DIR", assets.path());
    std::env::set_var("WAYLEAF_OFFLINE", "1");

    let drive = tempfile::tempdir().unwrap();
    copy_sample_photos("2026/04", drive.path(), 6);
    let library = Arc::new(Library::open(drive.path(), &[]).unwrap());
    library.clone().scan(Handle::quiet()).await.unwrap();
    assert_eq!(library.photo_count(), 6);

    // Simulate an older Smriti library: wrong names, old geocoding.version,
    // plus a favourite and a named person that must never be touched.
    let (first_id, orig_date, lat, lon): (i64, String, f64, f64) = library
        .conn()
        .query_row(
            "SELECT id, date_taken, gps_latitude, gps_longitude FROM photos ORDER BY id LIMIT 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .unwrap();
    {
        let conn = library.conn();
        conn.execute(
            "UPDATE photos SET location_city = 'WrongTown', location_country = 'WrongCountry'",
            [],
        )
        .unwrap();
        conn.execute(
            "UPDATE photos SET is_favorite = TRUE WHERE id = ?1",
            [first_id],
        )
        .unwrap();
        conn.execute(
            "INSERT OR REPLACE INTO library_meta (key, value) VALUES (?1, '1')",
            [GEOCODING_VERSION_KEY],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO face_clusters (name, face_count, photo_count, is_user_named) VALUES ('Dana', 1, 1, 1)",
            [],
        )
        .unwrap();
        let cluster_id = conn.last_insert_rowid();
        conn.execute(
            "INSERT INTO faces (photo_id, bbox_x, bbox_y, bbox_width, bbox_height, embedding, cluster_id, user_confirmed)
             VALUES (?1, 0.2, 0.2, 0.3, 0.3, zeroblob(16), ?2, 1)",
            rusqlite::params![first_id, cluster_id],
        )
        .unwrap();
    }

    assert_eq!(naming_version(), "2");
    assert!(names_outdated(&library.conn(), "2"));
    assert!(library.needs_place_backfill());

    // A stopped run must not record the new version, so the next run carries on.
    let cancelled = Handle::quiet();
    cancelled
        .cancel
        .store(true, std::sync::atomic::Ordering::Relaxed);
    let lib_cancel = library.clone();
    let res = tokio::task::spawn_blocking(move || lib_cancel.backfill_places_if_needed(&cancelled))
        .await
        .unwrap();
    assert!(res.is_err());
    assert!(names_outdated(&library.conn(), "2"));

    // Running to completion fixes names, creates a backup, writes version "2",
    // and leaves dates, coordinates, favourites and named people untouched.
    let lib_run = library.clone();
    let updated =
        tokio::task::spawn_blocking(move || lib_run.backfill_places_if_needed(&Handle::quiet()))
            .await
            .unwrap()
            .unwrap();
    assert_eq!(updated, 6);
    assert!(!names_outdated(&library.conn(), "2"));
    assert!(!library.needs_place_backfill());

    let backups = drive.path().join(".photovault/backups");
    assert!(
        backups.is_dir() && std::fs::read_dir(&backups).unwrap().next().is_some(),
        "expected an index backup in {}",
        backups.display()
    );

    let (city, country, date, got_lat, got_lon, fav, person): (
        String,
        String,
        String,
        f64,
        f64,
        bool,
        String,
    ) = library
        .conn()
        .query_row(
            "SELECT p.location_city, p.location_country, p.date_taken,
                    p.gps_latitude, p.gps_longitude, p.is_favorite, c.name
             FROM photos p
             JOIN faces f ON f.photo_id = p.id
             JOIN face_clusters c ON c.id = f.cluster_id
             WHERE p.id = ?1",
            [first_id],
            |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                    r.get(6)?,
                ))
            },
        )
        .unwrap();
    assert_ne!(city, "WrongTown");
    assert_eq!(country, "Israel");
    assert_eq!(date, orig_date);
    assert!((got_lat - lat).abs() < 1e-6);
    assert!((got_lon - lon).abs() < 1e-6);
    assert!(fav);
    assert_eq!(person, "Dana");

    // Second run does nothing: prove it by marking one row and confirming it stays untouched.
    library
        .conn()
        .execute(
            "UPDATE photos SET location_city = 'KeepOnce' WHERE id = ?1",
            [first_id],
        )
        .unwrap();
    let lib_again = library.clone();
    let again =
        tokio::task::spawn_blocking(move || lib_again.backfill_places_if_needed(&Handle::quiet()))
            .await
            .unwrap()
            .unwrap();
    assert_eq!(again, 0);
    let kept: String = library
        .conn()
        .query_row(
            "SELECT location_city FROM photos WHERE id = ?1",
            [first_id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(kept, "KeepOnce");

    // Once Israel's village list arrives in places.db, naming_version flips to
    // "2+villages" and backfill renames Israeli photos to the finer village once.
    let places_db = places::places_db_path();
    std::fs::create_dir_all(places_db.parent().unwrap()).unwrap();
    let tsv = format!(
        "990001\tKfar Wayleaf\tKfar Wayleaf\t\t{lat:.6}\t{lon:.6}\tP\tPPL\tIL\t\t\t\t\t\t500\t0\t0\tAsia/Jerusalem\t2026-01-01\n"
    );
    {
        let conn = Connection::open(&places_db).unwrap();
        let kept = places::load_country(&conn, "IL", BufReader::new(tsv.as_bytes())).unwrap();
        assert_eq!(kept, 1);
    }
    assert_eq!(naming_version(), "2+villages");
    assert!(library.needs_place_backfill());

    let lib_villages = library.clone();
    let renamed = tokio::task::spawn_blocking(move || {
        lib_villages.backfill_places_if_needed(&Handle::quiet())
    })
    .await
    .unwrap()
    .unwrap();
    assert_eq!(renamed, 6);
    assert!(!names_outdated(&library.conn(), "2+villages"));

    let village_city: String = library
        .conn()
        .query_row(
            "SELECT location_city FROM photos WHERE id = ?1",
            [first_id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(village_city, "Kfar Wayleaf");

    std::env::remove_var("SMRITI_ASSET_DIR");
    std::env::remove_var("WAYLEAF_OFFLINE");
}

#[tokio::test(flavor = "multi_thread")]
async fn library_find_and_trip_refresh_update_places_without_touching_user_words() {
    let _guard = ENV_LOCK.lock().await;
    let assets = tempfile::tempdir().unwrap();
    std::env::set_var("SMRITI_ASSET_DIR", assets.path());
    std::env::set_var("WAYLEAF_OFFLINE", "1");

    let drive = tempfile::tempdir().unwrap();
    copy_sample_photos("2026/04", drive.path(), 12);
    copy_sample_photos("2026/07", drive.path(), 40);
    let library = Arc::new(Library::open(drive.path(), &[]).unwrap());
    library.clone().scan(Handle::quiet()).await.unwrap();

    // Library::find resolves Crete town names just like Library::photos does,
    // even when the index row has no big city.
    let (crete_path, crete_hash): (String, String) = library
        .conn()
        .query_row(
            "SELECT file_path, file_hash FROM photos
             WHERE file_path LIKE '%2026/07%'
               AND gps_latitude IS NOT NULL AND gps_longitude IS NOT NULL
               AND gps_longitude < 30.0
             LIMIT 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    library
        .conn()
        .execute(
            "UPDATE photos SET location_city = NULL, location_country = NULL WHERE file_path = ?1",
            [&crete_path],
        )
        .unwrap();
    let found = library.find(&crete_path, &crete_hash).unwrap();
    assert_eq!(found.country.as_deref(), Some("Greece"));
    assert!(
        found.city.is_some(),
        "expected Crete town from Library::find"
    );

    // Corrupt Israel photos to WrongTown, make two trips: one auto-written,
    // one with custom title/subtitle/day text/caption written by the person.
    library
        .conn()
        .execute(
            "UPDATE photos SET location_city = 'WrongTown', location_country = 'WrongCountry'
             WHERE file_path LIKE '%2026/04%'",
            [],
        )
        .unwrap();
    library
        .conn()
        .execute(
            "INSERT OR REPLACE INTO library_meta (key, value) VALUES (?1, '1')",
            [GEOCODING_VERSION_KEY],
        )
        .unwrap();

    let home = tempfile::tempdir().unwrap();
    let app = App::new(
        Paths::under(home.path()),
        "test-key".into(),
        wayleaf::secrets::Secrets::in_memory(),
    )
    .unwrap();
    *app.library.write().unwrap() = Some(library.clone());

    let start = chrono::NaiveDate::from_ymd_opt(2026, 4, 3).unwrap();
    let end = chrono::NaiveDate::from_ymd_opt(2026, 4, 6).unwrap();
    let auto_trip = app
        .trips
        .add(story::make(&library, From::Dates(start, end)).unwrap())
        .unwrap();
    assert!(
        auto_trip.title.contains("WrongTown"),
        "expected initial auto title to contain WrongTown, got {:?}",
        auto_trip.title
    );

    let mut custom = story::make(&library, From::Dates(start, end)).unwrap();
    custom.title = "Our own Galilee walk".into();
    custom.subtitle = "Spring with friends".into();
    let custom_day_index = custom
        .days
        .iter()
        .position(|d| !d.photos.is_empty())
        .unwrap();
    custom.days[custom_day_index].title = "Morning climb".into();
    custom.days[custom_day_index].text = "We started before sunrise.".into();
    custom.days[custom_day_index].yours = true;
    custom.days[custom_day_index].photos[0].caption = "Coffee at the trailhead".into();
    custom.days[custom_day_index].photos[0].caption_by = Some(By::You);
    let custom_trip = app.trips.add(custom).unwrap();

    // Also make a third trip that will only be refreshed lazily on GET /api/trips/{id}.
    let lazy_trip = app
        .trips
        .add(story::make(&library, From::Dates(start, end)).unwrap())
        .unwrap();

    // Fix the library place names via backfill.
    let lib_fix = library.clone();
    tokio::task::spawn_blocking(move || lib_fix.backfill_places_if_needed(&Handle::quiet()))
        .await
        .unwrap()
        .unwrap();

    // Refresh lazy_trip via GET /api/trips/{id} so opening a trip also triggers relink + tell.
    let lazy_val = common::ask(&app, "GET", &format!("/api/trips/{}", lazy_trip.id), None).await;
    let lazy_after: Trip = serde_json::from_value(lazy_val).unwrap();
    assert!(
        !lazy_after.title.contains("WrongTown"),
        "GET /api/trips should refresh auto-written title: {:?}",
        lazy_after.title
    );
    assert!(lazy_after
        .photos()
        .all(|p| p.photo.city.as_deref() != Some("WrongTown")));

    let app_refresh = app.clone();
    let lib_refresh = library.clone();
    tokio::task::spawn_blocking(move || app_refresh.refresh_trips(&lib_refresh))
        .await
        .unwrap();

    let auto_after = app.trips.load(&auto_trip.id).unwrap();
    assert!(
        !auto_after.title.contains("WrongTown"),
        "auto title should update: {:?}",
        auto_after.title
    );
    assert!(auto_after
        .photos()
        .all(|p| p.photo.country.as_deref() == Some("Israel")));
    assert!(auto_after
        .days
        .iter()
        .all(|d| !d.title.contains("WrongTown")));

    let custom_after = app.trips.load(&custom_trip.id).unwrap();
    assert_eq!(custom_after.title, "Our own Galilee walk");
    assert_eq!(custom_after.subtitle, "Spring with friends");
    assert_eq!(custom_after.days[custom_day_index].title, "Morning climb");
    assert_eq!(
        custom_after.days[custom_day_index].text,
        "We started before sunrise."
    );
    assert!(custom_after.days[custom_day_index].yours);
    assert_eq!(
        custom_after.days[custom_day_index].photos[0].caption,
        "Coffee at the trailhead"
    );
    assert_eq!(
        custom_after.days[custom_day_index].photos[0].caption_by,
        Some(By::You)
    );
    assert!(custom_after
        .photos()
        .all(|p| p.photo.country.as_deref() == Some("Israel")));

    std::env::remove_var("SMRITI_ASSET_DIR");
    std::env::remove_var("WAYLEAF_OFFLINE");
}
