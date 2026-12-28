//! Which trips are found, in made-up family folders that are really scanned.

mod common;

use std::sync::Arc;

use chrono::{Duration, NaiveDate, NaiveDateTime};
use image::{ImageBuffer, Rgb};
use smriti::services::journeys::Journey;
use wayleaf::engine::Library;
use wayleaf::jobs::Handle;
use wayleaf::samples::with_camera;

type At = (f64, f64);

const TEL_AVIV: At = (32.08, 34.78);
const JERUSALEM: At = (31.78, 35.22);
/// About 35 km from Tel Aviv, on the way to Jerusalem.
const LATRUN: At = (31.84, 34.98);
const HAIFA: At = (32.80, 35.00);
const EILAT: At = (29.60, 34.95);
const CHANIA: At = (35.51, 24.02);
const ROME: At = (41.89, 12.49);

const DAD: &str = "Phone of Dad";
const MUM: &str = "Phone of Mum";

/// A folder of photos in the making.
struct Folder {
    dir: tempfile::TempDir,
    count: u32,
}

fn on(m: u32, d: u32, hour: u32) -> NaiveDateTime {
    NaiveDate::from_ymd_opt(2025, m, d)
        .unwrap()
        .and_hms_opt(hour, 0, 0)
        .unwrap()
}

impl Folder {
    /// Dad's and Mum's phones at home in Tel Aviv, three days a week from March
    /// to the end of June, but not on the days they are `away`.
    fn with_home(away: &[(&str, std::ops::RangeInclusive<NaiveDateTime>)]) -> Self {
        let mut folder = Self {
            dir: tempfile::tempdir().unwrap(),
            count: 0,
        };
        for camera in [DAD, MUM] {
            for day in (0..120).filter(|d| d % 7 % 2 == 0) {
                let taken = on(3, 1, 19) + Duration::days(day);
                if !away
                    .iter()
                    .any(|(c, days)| *c == camera && days.contains(&taken))
                {
                    folder.photo(camera, taken, Some(TEL_AVIV));
                }
            }
        }
        folder
    }

    fn photo(&mut self, camera: &str, taken: NaiveDateTime, at: Option<At>) {
        self.count += 1;
        let seed = self.count.wrapping_mul(2_654_435_761);
        let image = ImageBuffer::from_fn(64, 64, |x, y| {
            let v = seed
                .wrapping_add(x * 7919 + y * 104_729)
                .wrapping_mul(40_503);
            Rgb([v as u8, (v >> 8) as u8, (v >> 16) as u8])
        });
        let mut jpeg = Vec::new();
        image::codecs::jpeg::JpegEncoder::new(&mut jpeg)
            .encode_image(&image)
            .unwrap();
        let place = at.map(|(lat, lon)| (lat, lon, 10.0));
        let bytes = with_camera(&jpeg, taken, place, 1, camera);
        let name = format!("IMG{:04}.jpg", self.count);
        std::fs::write(self.dir.path().join(name), bytes).unwrap();
    }

    /// `n` photos from the same place, ten minutes apart.
    fn photos(&mut self, n: i64, camera: &str, from: NaiveDateTime, at: Option<At>) {
        for i in 0..n {
            let at = at.map(|(lat, lon)| (lat + i as f64 * 0.001, lon));
            self.photo(camera, from + Duration::minutes(i * 10), at);
        }
    }

    async fn scan(self) -> Found {
        let library = Arc::new(Library::open(self.dir.path(), &[]).unwrap());
        library.clone().scan(Handle::quiet()).await.unwrap();
        assert_eq!(library.photo_count(), i64::from(self.count));
        Found {
            trips: library.journeys(),
            library,
            _dir: self.dir,
        }
    }
}

struct Found {
    trips: Vec<Journey>,
    library: Arc<Library>,
    _dir: tempfile::TempDir,
}

impl Found {
    /// Each trip's first and last day and its photos, oldest first.
    fn spans(&self) -> Vec<(String, String, usize)> {
        let day = |t: NaiveDateTime| t.format("%m-%d").to_string();
        self.trips
            .iter()
            .rev()
            .map(|t| (day(t.start), day(t.end), t.photo_ids.len()))
            .collect()
    }

    fn cameras_of(&self, trip: &Journey) -> Vec<String> {
        let conn = self.library.conn();
        let mut out: Vec<String> = trip
            .photo_ids
            .iter()
            .map(|id| {
                conn.query_row("SELECT camera_model FROM photos WHERE id = ?1", [id], |r| {
                    r.get(0)
                })
                .unwrap()
            })
            .collect();
        out.sort();
        out.dedup();
        out
    }
}

fn span(from: &str, to: &str, photos: usize) -> (String, String, usize) {
    (from.into(), to.into(), photos)
}

#[tokio::test(flavor = "multi_thread")]
async fn photos_without_a_place_need_a_camera_that_was_there() {
    let mut f = Folder::with_home(&[(DAD, on(5, 5, 0)..=on(5, 8, 23))]);
    for day in 5..=7 {
        f.photos(4, DAD, on(5, day, 10), Some(CHANIA));
    }
    // Dad's phone lost its place for an hour in Chania.
    f.photos(3, DAD, on(5, 6, 14), None);
    // A camera nobody saw in Chania, and photos that don't say.
    f.photos(5, "Old camera", on(5, 6, 12), None);
    f.photos(5, "", on(5, 6, 13), None);
    // Back home, and still no place.
    f.photos(1, DAD, on(5, 8, 12), Some(TEL_AVIV));
    f.photos(6, DAD, on(5, 8, 13), None);
    f.photos(6, DAD, on(5, 10, 13), None);
    let found = f.scan().await;
    assert_eq!(found.spans(), [span("05-05", "05-07", 15)]);
    assert_eq!(found.cameras_of(&found.trips[0]), [DAD]);
}

#[tokio::test(flavor = "multi_thread")]
async fn two_empty_days_end_a_trip_and_one_does_not() {
    let gone = on(4, 7, 0)..=on(4, 20, 23);
    let mut f = Folder::with_home(&[(DAD, gone.clone()), (MUM, gone)]);
    // The 9th is empty.
    for day in [7, 8, 10] {
        f.photos(4, DAD, on(4, day, 10), Some(CHANIA));
    }
    // So are the 11th and 12th.
    for day in [13, 14] {
        f.photos(4, DAD, on(4, day, 10), Some(CHANIA));
    }
    let found = f.scan().await;
    assert_eq!(
        found.spans(),
        [span("04-07", "04-10", 12), span("04-13", "04-14", 8)]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_day_out_counts_when_it_has_the_photos() {
    let mut f = Folder::with_home(&[]);
    f.photos(12, DAD, on(4, 9, 8), Some(LATRUN));
    // A few snaps on the way somewhere.
    f.photos(4, DAD, on(4, 23, 8), Some(LATRUN));
    // Farther out takes fewer.
    f.photos(6, MUM, on(5, 7, 8), Some(HAIFA));
    let found = f.scan().await;
    assert_eq!(
        found.spans(),
        [span("04-09", "04-09", 12), span("05-07", "05-07", 6)]
    );
    assert_eq!(found.trips[1].days, 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn two_people_in_two_places_have_two_trips() {
    let mut f = Folder::with_home(&[
        (DAD, on(5, 5, 0)..=on(5, 9, 23)),
        (MUM, on(5, 6, 0)..=on(5, 8, 23)),
    ]);
    for day in 5..=9 {
        f.photos(3, DAD, on(5, day, 9), Some(CHANIA));
    }
    for day in 6..=8 {
        f.photos(3, MUM, on(5, day, 9), Some(ROME));
    }
    let found = f.scan().await;
    assert_eq!(
        found.spans(),
        [span("05-05", "05-09", 15), span("05-06", "05-08", 9)]
    );
    assert_eq!(found.cameras_of(&found.trips[1]), [DAD]);
    assert_eq!(found.cameras_of(&found.trips[0]), [MUM]);

    // Making Dad's trip leaves Mum's, on days that his has too.
    let (app, _home) = common::app_on(found.library.clone());
    let from = serde_json::json!({ "journey": found.trips[1].id });
    let made = common::ask(&app, "POST", "/api/trips", Some(from)).await;
    let listed = common::ask(&app, "GET", "/api/found", None).await;
    assert!(listed[0]["trip"].is_null(), "{listed}");
    assert_eq!(listed[1]["trip"], made["id"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn someone_at_home_does_not_end_the_trip() {
    // Mum stays home and takes photos every day, near enough that one phone
    // could be in both places.
    let mut f = Folder::with_home(&[(DAD, on(6, 2, 0)..=on(6, 5, 23))]);
    for day in 2..=5 {
        for hour in [9, 13, 17] {
            f.photos(2, DAD, on(6, day, hour), Some(HAIFA));
            f.photos(1, MUM, on(6, day, hour + 1), Some(TEL_AVIV));
        }
    }
    let found = f.scan().await;
    assert_eq!(found.spans(), [span("06-02", "06-05", 24)]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_family_on_the_road_has_one_trip() {
    let gone = on(5, 12, 0)..=on(5, 15, 23);
    let mut f = Folder::with_home(&[(DAD, gone.clone()), (MUM, gone)]);
    // Two phones, never at the same minute, from Jerusalem to Eilat and back.
    for (day, at) in [(12, JERUSALEM), (13, EILAT), (14, EILAT), (15, JERUSALEM)] {
        f.photos(3, DAD, on(5, day, 9), Some(at));
        f.photos(3, MUM, on(5, day, 15), Some(at));
    }
    let found = f.scan().await;
    assert_eq!(found.spans(), [span("05-12", "05-15", 24)]);
    assert_eq!(found.cameras_of(&found.trips[0]), [DAD, MUM]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_index_in_the_same_folder_is_looked_through_anew() {
    let folder = |month: u32| {
        let mut f = Folder::with_home(&[]);
        f.photos(6, MUM, on(month, 7, 8), Some(HAIFA));
        f
    };
    let found = folder(5).scan().await;
    assert_eq!(found.spans(), [span("05-07", "05-07", 6)]);
    found.library.close();
    // As many photos, read in as many steps.
    let here = found._dir.path();
    std::fs::rename(here.join(".photovault"), here.join(".photovault-old")).unwrap();
    common::copy_dir(folder(4).dir.path(), here);
    let library = Arc::new(Library::open(here, &[]).unwrap());
    library.clone().scan(Handle::quiet()).await.unwrap();
    let trips = library.journeys();
    assert_eq!(trips.len(), 1);
    assert_eq!(trips[0].start, on(4, 7, 8));
}
