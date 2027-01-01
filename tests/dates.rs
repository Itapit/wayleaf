//! Photos without a date of their own, found by really scanning files.

use crate::common;
use std::path::Path;
use std::sync::Arc;
use std::time::SystemTime;

use chrono::{NaiveDate, NaiveDateTime};
use image::{ImageBuffer, Rgb};
use wayleaf::engine::Library;
use wayleaf::jobs::Handle;

/// A photo with no date in it, and a file time.
fn undated(at: &Path, seed: u32, time: &str) {
    let noise = |x: u32, y: u32| {
        let v = seed
            .wrapping_add(x * 7919 + y * 104_729)
            .wrapping_mul(2_654_435_761);
        Rgb([v as u8, (v >> 8) as u8, (v >> 16) as u8])
    };
    std::fs::create_dir_all(at.parent().unwrap()).unwrap();
    ImageBuffer::from_fn(64, 64, noise).save(at).unwrap();
    let time = NaiveDateTime::parse_from_str(time, "%Y-%m-%d %H:%M").unwrap();
    let file = std::fs::File::options().write(true).open(at).unwrap();
    file.set_modified(SystemTime::from(time.and_utc())).unwrap();
}

fn day(y: i32, m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, d).unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_time_is_no_date() {
    let drive = tempfile::tempdir().unwrap();
    common::copy_dir(&common::samples().photos, drive.path());
    // Copied to the drive in the middle of the beach week, and just after it.
    undated(
        &drive.path().join("Scans/grandpa.jpg"),
        1,
        "2026-07-13 11:00",
    );
    undated(
        &drive.path().join("Scans/wedding.jpg"),
        2,
        "2026-07-18 09:00",
    );
    // Copied years later, into the folder of its month.
    undated(
        &drive.path().join("2019/07/late.jpg"),
        3,
        "2024-01-02 10:00",
    );
    // Never copied: its file time fits its folder.
    undated(
        &drive.path().join("2019/July/kept.jpg"),
        4,
        "2019-07-05 10:00",
    );

    let library = Arc::new(Library::open(drive.path(), &[]).unwrap());
    library.clone().read_new(Handle::quiet()).await.unwrap();
    let count = common::samples().count as i64 + 4;
    assert_eq!(
        (library.stats().photos, library.stats().no_date),
        (count, 3)
    );

    let months = library.photo_months().unwrap();
    assert_eq!(months.undated, 3);
    assert_eq!(
        months.months.iter().map(|m| m.count).sum::<i64>(),
        count - 3 + wayleaf::samples::CLIPS.len() as i64
    );
    let none = library.undated_photos(0, 10).unwrap();
    assert_eq!(none.total, 3);
    let hint = |name: &str| {
        let photo = none.photos.iter().find(|p| p.path.ends_with(name)).unwrap();
        assert!(photo.taken.is_none());
        photo.folder_month.clone()
    };
    assert_eq!(hint("late.jpg").as_deref(), Some("2019-07"));
    assert_eq!(hint("wedding.jpg"), None);
    let kept = library
        .photos_between(day(2019, 7, 5), day(2019, 7, 5))
        .unwrap();
    assert_eq!(kept.len(), 1);
    assert!(kept[0].path.ends_with("kept.jpg") && kept[0].folder_month.is_none());

    // The two trips are as they were, without the copies.
    let trips = library.journeys();
    assert_eq!(trips.len(), 2, "{trips:#?}");
    assert_eq!(trips[0].start.date(), day(2026, 7, 11));
    assert_eq!(trips[0].end.date(), day(2026, 7, 17));
    for photo in &none.photos {
        assert!(trips.iter().all(|t| !t.photo_ids.contains(&photo.id)));
    }
    let week = library
        .photos_between(day(2026, 7, 11), day(2026, 7, 18))
        .unwrap();
    assert!(week.iter().all(|p| !p.path.contains("Scans")));

    let report = wayleaf::report::build(&library, &Default::default()).unwrap();
    assert_eq!(report.no_date, 3);
    let d = &report.date_sources;
    assert_eq!((d.file_time, d.file_time_in_folder, d.none), (4, 1, 0));
    assert!(report.trips.iter().all(|t| t.file_time == 0));

    // Smriti's own columns keep what it wrote.
    let written: i64 = library
        .conn()
        .query_row(
            "SELECT COUNT(*) FROM photos WHERE date_taken_source = 'mtime' AND date_taken IS NOT NULL",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(written, 4);
}

#[tokio::test(flavor = "multi_thread")]
async fn reading_again_keeps_what_google_takeout_knew() {
    let drive = tempfile::tempdir().unwrap();
    undated(
        &drive.path().join("Google/beach.jpg"),
        5,
        "2026-01-01 10:00",
    );
    undated(
        &drive.path().join("Google/plain.jpg"),
        6,
        "2026-01-01 10:00",
    );
    let library = Arc::new(Library::open(drive.path(), &[]).unwrap());
    library.clone().scan(Handle::quiet()).await.unwrap();
    {
        // As Smriti's Takeout import leaves it.
        let conn = library.conn();
        conn.execute(
            "INSERT INTO google_takeout_items (content_hash, file_path, metadata_json) VALUES ('h', 'Google/beach.jpg', ?1)",
            [r#"{"taken_at_unix":1373010000,"latitude":35.5,"longitude":24.0,"altitude":3.0,"favorited":false}"#],
        )
        .unwrap();
        smriti::services::takeout_import::apply_takeout_metadata_and_albums(&conn).unwrap();
    }
    let beach = || library.find("Google/beach.jpg", "").unwrap();
    let before = beach();
    assert_eq!(before.taken.unwrap().date(), day(2013, 7, 5));
    assert_eq!(before.lat, Some(35.5));

    let read = library.clone().reread_all(Handle::quiet()).await.unwrap();
    assert_eq!(read, 1, "only the other one");
    assert_eq!(beach(), before);
    assert_eq!(library.stats().no_date, 1);
}
