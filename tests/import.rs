//! Manual trip creation, library photo browsing (including "No date"), and
//! safe background copying of new photos into the library folder.

mod common;

use std::io::Cursor;
use std::sync::Arc;

use chrono::NaiveDate;
use image::{ImageBuffer, Rgb};
use wayleaf::app::App;
use wayleaf::engine::Library;
use wayleaf::import::{
    self, detect_layout, extract_capture_date, save_layout, stage_file_from_reader, FolderLayout,
};
use wayleaf::jobs::{Handle, JobState};
use wayleaf::paths::Paths;
use wayleaf::trips::Trip;

/// Make a valid unique JPEG (> 2 KB so Smriti's scanner never skips it as a
/// tiny icon) with no EXIF data.
fn tiny_jpeg(seed: u32) -> Vec<u8> {
    let img = ImageBuffer::from_fn(64, 64, |x, y| {
        let v = seed
            .wrapping_mul(2654435761)
            .wrapping_add(x.wrapping_mul(73856093))
            .wrapping_add(y.wrapping_mul(19349663));
        Rgb([
            (v & 0xff) as u8,
            ((v >> 8) & 0xff) as u8,
            ((v >> 16) & 0xff) as u8,
        ])
    });
    let mut bytes = Vec::new();
    img.write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Jpeg)
        .unwrap();
    bytes
}

async fn wait_job(app: &App, id: u64) -> wayleaf::jobs::Job {
    for _ in 0..3600 {
        let j = app.jobs.get(id).unwrap();
        if j.state != JobState::Running {
            return j;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    let last = app.jobs.get(id);
    panic!("job {id} never finished (last state: {last:?})");
}

#[tokio::test(flavor = "multi_thread")]
async fn manual_named_trip_and_existing_photos_with_undated() {
    let drive = tempfile::tempdir().unwrap();
    common::copy_dir(&common::samples().photos, drive.path());
    let home = tempfile::tempdir().unwrap();
    let app = App::new(
        Paths::under(home.path()),
        "test-key".into(),
        wayleaf::secrets::Secrets::in_memory(),
    )
    .unwrap();
    let library = app.open_library(drive.path()).unwrap();
    library.clone().scan(Handle::quiet()).await.unwrap();

    // Create a named trip with only a name.
    let made: Trip = serde_json::from_value(
        common::ask(
            &app,
            "POST",
            "/api/trips",
            Some(serde_json::json!({ "title": "Weekend in the North" })),
        )
        .await,
    )
    .unwrap();
    assert_eq!(made.title, "Weekend in the North");
    assert!(made.days.is_empty());

    // Make one photo undated and verify the browse endpoints see it.
    let undated_id: i64 = library
        .conn()
        .query_row("SELECT id FROM photos ORDER BY id LIMIT 1", [], |r| {
            r.get(0)
        })
        .unwrap();
    let dated_id: i64 = library
        .conn()
        .query_row(
            "SELECT id FROM photos WHERE id != ?1 AND date_taken IS NOT NULL ORDER BY id LIMIT 1",
            [undated_id],
            |r| r.get(0),
        )
        .unwrap();
    library
        .conn()
        .execute(
            "UPDATE photos SET date_taken = NULL WHERE id = ?1",
            [undated_id],
        )
        .unwrap();

    let months = common::ask(&app, "GET", "/api/library/months", None).await;
    assert_eq!(months["undated"].as_i64(), Some(1));
    assert!(!months["months"].as_array().unwrap().is_empty());

    let undated_page = common::ask(&app, "GET", "/api/library/photos?undated=true", None).await;
    assert_eq!(undated_page["total"].as_i64(), Some(1));
    assert_eq!(undated_page["photos"][0]["id"].as_i64(), Some(undated_id));

    // Add both the dated and undated photo to the manual trip.
    let updated: Trip = serde_json::from_value(
        common::ask(
            &app,
            "POST",
            &format!("/api/trips/{}/add-photos", made.id),
            Some(serde_json::json!({
                "rev": made.rev,
                "photo_ids": [dated_id, undated_id],
                "undated_day": "2026-04-04"
            })),
        )
        .await,
    )
    .unwrap();
    assert_eq!(updated.title, "Weekend in the North");
    assert_eq!(updated.photos().count(), 2);
    let apr4 = NaiveDate::from_ymd_opt(2026, 4, 4).unwrap();
    assert!(
        updated
            .days
            .iter()
            .any(|d| d.date == apr4 && d.photos.iter().any(|p| p.photo.id == undated_id)),
        "expected undated photo on 2026-04-04: {:#?}",
        updated.days
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn folder_layout_detection_numbers_names_and_unclear() {
    // 1. Numeric months (2026/04)
    let d1 = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(d1.path().join("2026/04")).unwrap();
    std::fs::write(d1.path().join("2026/04/a.jpg"), tiny_jpeg(1)).unwrap();
    let lib1 = Arc::new(Library::open(d1.path(), &[]).unwrap());
    lib1.clone().scan(Handle::quiet()).await.unwrap();
    assert_eq!(
        detect_layout(&lib1).effective,
        Some(FolderLayout::YearMonthNumber)
    );

    // 2. Named months (2026/July)
    let d2 = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(d2.path().join("2026/July")).unwrap();
    std::fs::write(d2.path().join("2026/July/a.jpg"), tiny_jpeg(2)).unwrap();
    let lib2 = Arc::new(Library::open(d2.path(), &[]).unwrap());
    lib2.clone().scan(Handle::quiet()).await.unwrap();
    assert_eq!(
        detect_layout(&lib2).effective,
        Some(FolderLayout::YearMonthName)
    );

    // 3. Flat / unclear folder -> asks once, then remembers.
    let d3 = tempfile::tempdir().unwrap();
    std::fs::write(d3.path().join("loose.jpg"), tiny_jpeg(3)).unwrap();
    let lib3 = Arc::new(Library::open(d3.path(), &[]).unwrap());
    lib3.clone().scan(Handle::quiet()).await.unwrap();
    assert_eq!(detect_layout(&lib3).effective, None);
    let lib3_save = lib3.clone();
    tokio::task::spawn_blocking(move || save_layout(&lib3_save, FolderLayout::YearMonthName))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        detect_layout(&lib3).effective,
        Some(FolderLayout::YearMonthName)
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn add_photos_reuses_duplicates_handles_same_names_iphone_heic_and_undated() {
    let drive = tempfile::tempdir().unwrap();
    let existing_dir = drive.path().join("2026/07");
    std::fs::create_dir_all(&existing_dir).unwrap();
    let existing_bytes = tiny_jpeg(10);
    std::fs::write(
        existing_dir.join("IMG_20260715_100000.jpg"),
        &existing_bytes,
    )
    .unwrap();
    let untouched_before = existing_bytes.clone();

    let home = tempfile::tempdir().unwrap();
    let app = App::new(
        Paths::under(home.path()),
        "test-key".into(),
        wayleaf::secrets::Secrets::in_memory(),
    )
    .unwrap();
    let library = app.open_library(drive.path()).unwrap();
    library.clone().scan(Handle::quiet()).await.unwrap();
    assert_eq!(library.photo_count(), 1);
    let existing_id: i64 = library
        .conn()
        .query_row("SELECT id FROM photos LIMIT 1", [], |r| r.get(0))
        .unwrap();

    let trip: Trip = serde_json::from_value(
        common::ask(
            &app,
            "POST",
            "/api/trips",
            Some(serde_json::json!({ "title": "Summer Mix" })),
        )
        .await,
    )
    .unwrap();

    let batch_id = import::create_batch(&app.paths.data).unwrap();
    let data_dir = app.paths.data.clone();
    let batch_stage = batch_id.clone();
    let lib_stage = library.clone();
    let existing_clone = existing_bytes.clone();
    tokio::task::spawn_blocking(move || {
        // 1. Exact duplicate by content hash under a completely different filename -> reused, NOT copied.
        let dup = stage_file_from_reader(
            &data_dir,
            &batch_stage,
            1,
            "totally_different_name.jpg",
            &existing_clone[..],
            &lib_stage,
        )
        .unwrap();
        assert_eq!(dup.duplicate_photo_id, Some(existing_id));
        assert!(dup.stored.is_none());

        // 2. Two new files with the SAME filename as the existing photo, different content -> -2 and -3.
        let clash1 = tiny_jpeg(21);
        let clash2 = tiny_jpeg(22);
        let s2 = stage_file_from_reader(
            &data_dir,
            &batch_stage,
            2,
            "IMG_20260715_100000.jpg",
            &clash1[..],
            &lib_stage,
        )
        .unwrap();
        assert_eq!(s2.date, NaiveDate::from_ymd_opt(2026, 7, 15));
        let s3 = stage_file_from_reader(
            &data_dir,
            &batch_stage,
            3,
            "IMG_20260715_100000.jpg",
            &clash2[..],
            &lib_stage,
        )
        .unwrap();
        assert_eq!(s3.date, NaiveDate::from_ymd_opt(2026, 7, 15));

        // 3. Undated photo (no EXIF, no date in filename) -> capture date is None (not today's mtime).
        let undated_bytes = tiny_jpeg(33);
        let s4 = stage_file_from_reader(
            &data_dir,
            &batch_stage,
            4,
            "polaroid.jpg",
            &undated_bytes[..],
            &lib_stage,
        )
        .unwrap();
        assert_eq!(s4.date, None);

        // 4. iPhone HEIC photo -> accepted, filename date parsed, copied into 2026/07.
        let mut heic_bytes = b"\x00\x00\x00\x18ftypheic\x00\x00\x00\x00mif1heic".to_vec();
        heic_bytes.resize(4096, 0xAB);
        let s5 = stage_file_from_reader(
            &data_dir,
            &batch_stage,
            5,
            "IMG_20260716_091500.HEIC",
            &heic_bytes[..],
            &lib_stage,
        )
        .unwrap();
        assert_eq!(s5.date, NaiveDate::from_ymd_opt(2026, 7, 16));
        assert!(s5.duplicate_photo_id.is_none());

        // Verify extract_capture_date ignores mtime on an undated file on disk.
        let tmp_undated = tempfile::tempdir().unwrap();
        let undated_file = tmp_undated.path().join("random_scan.jpg");
        std::fs::write(&undated_file, &undated_bytes).unwrap();
        assert_eq!(extract_capture_date(&undated_file), None);
    })
    .await
    .unwrap();

    let chosen_undated_day = NaiveDate::from_ymd_opt(2026, 7, 18).unwrap();
    let job = app
        .import_photos(trip.id.clone(), batch_id, None, Some(chosen_undated_day))
        .unwrap();
    let done = wait_job(&app, job.id).await;
    assert_eq!(done.state, JobState::Done, "import failed: {done:?}");
    let res = done.result.unwrap();
    assert_eq!(res["copied"].as_u64(), Some(4));
    assert_eq!(res["reused"].as_u64(), Some(1));

    // Original existing file was NEVER overwritten or modified.
    assert_eq!(
        std::fs::read(existing_dir.join("IMG_20260715_100000.jpg")).unwrap(),
        untouched_before
    );
    // Clashing names became -2 and -3; duplicate was NOT copied; HEIC & undated landed in 2026/07.
    assert!(existing_dir.join("IMG_20260715_100000-2.jpg").is_file());
    assert!(existing_dir.join("IMG_20260715_100000-3.jpg").is_file());
    assert!(existing_dir.join("polaroid.jpg").is_file());
    assert!(existing_dir.join("IMG_20260716_091500.HEIC").is_file());
    assert!(!existing_dir.join("totally_different_name.jpg").exists());

    // Trip has the reused + newly copied photos, with the undated photo placed on 2026-07-18.
    let trip_after = app.trips.load(&trip.id).unwrap();
    assert_eq!(trip_after.title, "Summer Mix");
    assert!(
        trip_after.photos().any(|p| p.photo.id == existing_id),
        "reused photo should be attached"
    );
    assert!(
        trip_after.days.iter().any(|d| d.date == chosen_undated_day
            && d.photos
                .iter()
                .any(|p| p.photo.path.ends_with("polaroid.jpg"))),
        "undated photo should land on chosen day: {:#?}",
        trip_after.days
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn add_500_files_at_once_safely() {
    let drive = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    let app = App::new(
        Paths::under(home.path()),
        "test-key".into(),
        wayleaf::secrets::Secrets::in_memory(),
    )
    .unwrap();
    let library = app.open_library(drive.path()).unwrap();

    let trip: Trip = serde_json::from_value(
        common::ask(
            &app,
            "POST",
            "/api/trips",
            Some(serde_json::json!({ "title": "Big Batch" })),
        )
        .await,
    )
    .unwrap();

    let batch_id = import::create_batch(&app.paths.data).unwrap();
    let data_dir = app.paths.data.clone();
    let batch_stage = batch_id.clone();
    let lib_stage = library.clone();
    tokio::task::spawn_blocking(move || {
        for i in 1..=500u32 {
            let bytes = tiny_jpeg(1000 + i);
            let name = format!(
                "IMG_20260712_{:02}{:02}{:02}.jpg",
                i / 3600,
                (i / 60) % 60,
                i % 60
            );
            stage_file_from_reader(
                &data_dir,
                &batch_stage,
                i as u64,
                &name,
                &bytes[..],
                &lib_stage,
            )
            .unwrap();
        }
    })
    .await
    .unwrap();

    let job = app
        .import_photos(
            trip.id.clone(),
            batch_id.clone(),
            Some(FolderLayout::YearMonthNumber),
            None,
        )
        .unwrap();
    let done = wait_job(&app, job.id).await;
    assert_eq!(
        done.state,
        JobState::Done,
        "500-file import failed: {done:?}"
    );
    let res = done.result.unwrap();
    assert_eq!(res["copied"].as_u64(), Some(500));
    assert_eq!(res["attached"].as_u64(), Some(500));

    let dest_dir = drive.path().join("2026/07");
    let entries: Vec<_> = std::fs::read_dir(&dest_dir)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().to_string())
        .collect();
    assert_eq!(entries.len(), 500);
    assert!(entries.iter().all(|n| !n.ends_with(".part")));
    assert!(!import::staging_root(&app.paths.data)
        .join(&batch_id)
        .exists());

    let trip_after = app.trips.load(&trip.id).unwrap();
    assert_eq!(trip_after.photos().count(), 500);
    assert_eq!(trip_after.days.len(), 1);
}

/// An empty photo folder with one named trip, and a batch to fill.
async fn fresh_trip() -> (
    App,
    Arc<Library>,
    Trip,
    tempfile::TempDir,
    tempfile::TempDir,
) {
    let drive = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    let app = App::new(
        Paths::under(home.path()),
        "test-key".into(),
        wayleaf::secrets::Secrets::in_memory(),
    )
    .unwrap();
    let library = app.open_library(drive.path()).unwrap();
    let name = Some(serde_json::json!({ "title": "Half Way" }));
    let trip = common::ask(&app, "POST", "/api/trips", name).await;
    (
        app,
        library,
        serde_json::from_value(trip).unwrap(),
        drive,
        home,
    )
}

async fn stage(app: &App, library: &Arc<Library>, count: u32) -> String {
    let batch = import::create_batch(&app.paths.data).unwrap();
    let (data, of, library) = (app.paths.data.clone(), batch.clone(), library.clone());
    tokio::task::spawn_blocking(move || {
        for i in 1..=count {
            let name = format!("IMG_20260712_1200{i:02}.jpg");
            let bytes = tiny_jpeg(7000 + i);
            stage_file_from_reader(&data, &of, i as u64, &name, &bytes[..], &library).unwrap();
        }
    })
    .await
    .unwrap();
    batch
}

fn photos_in(dir: &std::path::Path) -> usize {
    std::fs::read_dir(dir).map_or(0, |d| d.flatten().count())
}

#[tokio::test(flavor = "multi_thread")]
async fn one_bad_file_keeps_the_rest_and_adding_again_makes_no_copies() {
    let (app, library, trip, drive, _home) = fresh_trip().await;
    let batch = stage(&app, &library, 6).await;
    // The last one can't be read any more.
    let last = import::batch_dir(&app.paths.data, &batch)
        .unwrap()
        .join("000006/IMG_20260712_120006.jpg");
    std::fs::remove_file(&last).unwrap();
    std::fs::create_dir(&last).unwrap();

    let layout = Some(FolderLayout::YearMonthNumber);
    let job = app
        .import_photos(trip.id.clone(), batch, layout, None)
        .unwrap();
    let done = wait_job(&app, job.id).await;
    assert_eq!(done.state, JobState::Done, "{done:?}");
    let res = done.result.unwrap();
    assert_eq!((&res["copied"], &res["left_out"]), (&5.into(), &1.into()));
    let said = res["message"].as_str().unwrap();
    assert_eq!(
        said,
        "5 photos added, 1 left out. IMG_20260712_120006.jpg could not be copied."
    );
    let folder = drive.path().join("2026/07");
    assert_eq!(photos_in(&folder), 5);
    assert_eq!(app.trips.load(&trip.id).unwrap().photos().count(), 5);

    // All six again: only the missing one is new.
    let batch = stage(&app, &library, 6).await;
    let job = app
        .import_photos(trip.id.clone(), batch, None, None)
        .unwrap();
    let res = wait_job(&app, job.id).await.result.unwrap();
    assert_eq!((&res["copied"], &res["reused"]), (&1.into(), &5.into()));
    assert!(res["message"].is_null());
    assert_eq!(photos_in(&folder), 6);
    assert_eq!(app.trips.load(&trip.id).unwrap().photos().count(), 6);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_copy_left_behind_earlier_is_used_and_not_copied_again() {
    let (app, library, trip, drive, _home) = fresh_trip().await;
    // In the folder, but never read into the library.
    let folder = drive.path().join("2026/07");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("IMG_20260712_120001.jpg"), tiny_jpeg(7001)).unwrap();
    let batch = stage(&app, &library, 2).await;
    let layout = Some(FolderLayout::YearMonthNumber);
    let job = app
        .import_photos(trip.id.clone(), batch, layout, None)
        .unwrap();
    let res = wait_job(&app, job.id).await.result.unwrap();
    assert_eq!((&res["copied"], &res["reused"]), (&1.into(), &1.into()));
    assert_eq!(photos_in(&folder), 2);
    assert_eq!(app.trips.load(&trip.id).unwrap().photos().count(), 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn stopping_keeps_what_was_copied() {
    let (app, library, trip, drive, _home) = fresh_trip().await;
    let batch = stage(&app, &library, 60).await;
    let folder = drive.path().join("2026/07");
    let layout = Some(FolderLayout::YearMonthNumber);
    let mut events = app.jobs.subscribe();
    let job = app
        .import_photos(trip.id.clone(), batch, layout, None)
        .unwrap();
    // Stopped as soon as a few are in.
    loop {
        if let Ok(wayleaf::jobs::Event::Job { job: j }) = events.recv().await {
            if j.done >= 3 {
                app.jobs.stop(job.id);
                break;
            }
        }
    }
    let done = wait_job(&app, job.id).await;
    let res = done.result.expect("what was copied");
    let copied = res["copied"].as_u64().unwrap() as usize;
    assert!((3..60).contains(&copied), "{res}");
    assert_eq!(res["left_out"], 60 - copied);
    assert!(res["message"].as_str().unwrap().starts_with("Stopped. "));
    assert_eq!(photos_in(&folder), copied);
    assert_eq!(app.trips.load(&trip.id).unwrap().photos().count(), copied);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_photo_without_a_date_is_filed_under_the_chosen_day() {
    let (app, library, trip, drive, _home) = fresh_trip().await;
    let at = format!("/api/trips/{}/import", trip.id);
    let started = common::ask(&app, "POST", &format!("{at}/start"), None).await;
    let batch = started["batch_id"].as_str().unwrap();
    let put = format!("{at}/{batch}/file?seq=1&name=scan.jpg&modified=1775300000000");
    let (status, staged) = common::send(&app, "PUT", &put, tiny_jpeg(5)).await;
    assert!(status.is_success(), "{staged}");
    assert!(staged["date"].is_null(), "a file time is no date: {staged}");
    let how = serde_json::json!({ "layout": "year_month_number", "undated_day": "2019-07-05" });
    let job = common::ask(&app, "POST", &format!("{at}/{batch}/commit"), Some(how)).await;
    let done = wait_job(&app, job["id"].as_u64().unwrap()).await;
    assert_eq!(done.state, JobState::Done, "{done:?}");

    assert!(drive.path().join("2019/07/scan.jpg").is_file());
    let day = NaiveDate::from_ymd_opt(2019, 7, 5).unwrap();
    // The library agrees with the trip, also after reading everything again.
    for _ in 0..2 {
        let found = library.photos_between(day, day).unwrap();
        assert_eq!(found.len(), 1);
        library.clone().reread_all(Handle::quiet()).await.unwrap();
    }
    assert_eq!(app.trips.load(&trip.id).unwrap().days[0].date, day);
}
