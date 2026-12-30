//! Which trips are found, in made-up family folders that are really scanned.

use std::sync::Arc;

use crate::common::{self, ask};
use chrono::{Duration, NaiveDate, NaiveDateTime};
use image::{ImageBuffer, Rgb};
use serde_json::{json, Value};
use smriti::services::journeys::Journey;
use wayleaf::app::App;
use wayleaf::engine::Library;
use wayleaf::jobs::Handle;
use wayleaf::paths::Paths;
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
    fn empty() -> Self {
        Self {
            dir: tempfile::tempdir().unwrap(),
            count: 0,
        }
    }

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
        // Without the small copies of the photos, which no trip needs.
        library.clone().read_new(Handle::quiet()).await.unwrap();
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
                conn.query_row(
                    "SELECT COALESCE(camera_model, '') FROM photos WHERE id = ?1",
                    [id],
                    |r| r.get(0),
                )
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

/// The trips on the first page: first and last day, and whether they are
/// "Not a trip", newest first.
async fn listed(app: &App) -> Vec<(String, String, bool)> {
    let found = ask(app, "GET", "/api/found", None).await;
    let day = |f: &Value, key: &str| f[key].as_str().unwrap()[5..10].to_string();
    found
        .as_array()
        .unwrap()
        .iter()
        .map(|f| (day(f, "start"), day(f, "end"), f["not"].as_bool().unwrap()))
        .collect()
}

async fn say(app: &App, nth: usize, what: &str, body: Value) {
    let found = ask(app, "GET", "/api/found", None).await;
    let uri = format!("/api/found/{}/{what}", found[nth]["id"].as_str().unwrap());
    ask(app, "POST", &uri, Some(body)).await;
}

fn trip(from: &str, to: &str, not: bool) -> (String, String, bool) {
    (from.into(), to.into(), not)
}

#[tokio::test(flavor = "multi_thread")]
async fn an_answer_outlives_a_scan_a_restart_and_a_fresh_index() {
    let mut f = Folder::with_home(&[]);
    f.photos(12, DAD, on(4, 9, 8), Some(LATRUN));
    f.photos(6, MUM, on(5, 7, 8), Some(HAIFA));
    let found = f.scan().await;
    let folder = found._dir.path().to_path_buf();
    let home = tempfile::tempdir().unwrap();
    let start = || {
        let paths = Paths::under(home.path());
        App::new(paths, "test-key".into()).unwrap()
    };
    drop(found.library);

    let app = start();
    app.open_library(&folder).unwrap();
    say(&app, 1, "not", json!({})).await;
    let said = [trip("05-07", "05-07", false), trip("04-09", "04-09", true)];
    assert_eq!(listed(&app).await, said);

    // Two more photos of that day, and the app started again.
    let mut more = Folder {
        dir: tempfile::tempdir().unwrap(),
        count: 5000,
    };
    more.photos(2, DAD, on(4, 9, 14), Some(LATRUN));
    common::copy_dir(more.dir.path(), &folder);
    drop(app);
    let app = start();
    let library = app.open_library(&folder).unwrap();
    assert_eq!(library.clone().read_new(Handle::quiet()).await.unwrap(), 2);
    assert_eq!(listed(&app).await, said);
    drop(library);

    // Everything read from the start.
    tokio::task::block_in_place(|| app.start_fresh(false)).unwrap();
    common::until("start fresh", || !app.jobs.busy()).await;
    assert_eq!(listed(&app).await, said);

    say(&app, 1, "yes", json!({})).await;
    assert!(listed(&app).await.iter().all(|f| !f.2));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_trip_is_split_and_put_together_again() {
    let gone = on(4, 7, 0)..=on(4, 20, 23);
    let mut f = Folder::with_home(&[(DAD, gone.clone()), (MUM, gone)]);
    for day in [7, 8, 9, 13, 14] {
        f.photos(4, DAD, on(4, day, 10), Some(CHANIA));
    }
    let found = f.scan().await;
    let (app, _home) = common::app_on(found.library.clone());
    let (first, second) = (trip("04-07", "04-09", false), trip("04-13", "04-14", false));
    assert_eq!(listed(&app).await, [second.clone(), first.clone()]);

    let all = ask(&app, "GET", "/api/found", None).await;
    let with = json!({ "with": all[1]["id"] });
    assert_eq!(all[0]["near"], json!([all[1]["id"]]));
    say(&app, 0, "join", with).await;
    assert_eq!(listed(&app).await, [trip("04-07", "04-14", false)]);
    let one = ask(&app, "GET", "/api/found", None).await;
    assert_eq!(one[0]["photos"], 20);

    let uri = format!("/api/found/{}/days", one[0]["id"].as_str().unwrap());
    let days = ask(&app, "GET", &uri, None).await;
    assert_eq!(days.as_array().unwrap().len(), 5);
    assert_eq!(
        (&days[3]["date"], &days[3]["photos"]),
        (&json!("2025-04-13"), &json!(4))
    );

    // Split in another place, which leaves the rest together.
    say(&app, 0, "split", json!({ "day": "2025-04-09" })).await;
    let other = [trip("04-09", "04-14", false), trip("04-07", "04-08", false)];
    assert_eq!(listed(&app).await, other);
    ask(&app, "POST", "/api/found/undo", Some(json!({}))).await;
    assert_eq!(listed(&app).await, [trip("04-07", "04-14", false)]);
    let (status, _) = common::send(&app, "POST", "/api/found/undo", b"{}".to_vec()).await;
    assert_eq!(status, 400, "only the last answer can be undone");

    // Where they first came apart, and together once more.
    say(&app, 0, "split", json!({ "day": "2025-04-13" })).await;
    assert_eq!(listed(&app).await, [second, first]);
    let all = ask(&app, "GET", "/api/found", None).await;
    say(&app, 1, "join", json!({ "with": all[0]["id"] })).await;
    assert_eq!(listed(&app).await, [trip("04-07", "04-14", false)]);

    // A trip is made of what is shown.
    let one = ask(&app, "GET", "/api/found", None).await;
    let made = json!({ "journey": one[0]["id"] });
    let made = ask(&app, "POST", "/api/trips", Some(made)).await;
    assert_eq!(made["end"], "2025-04-14");

    let first_day = json!({ "day": "2025-04-07" }).to_string().into_bytes();
    let uri = format!("/api/found/{}/split", one[0]["id"].as_str().unwrap());
    let (status, _) = common::send(&app, "POST", &uri, first_day).await;
    assert_eq!(status, 400);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_found_trip_is_named_after_the_towns_it_covers() {
    let gone = on(5, 12, 0)..=on(5, 13, 23);
    let mut f = Folder::with_home(&[(DAD, gone.clone()), (MUM, gone)]);
    f.photos(5, DAD, on(5, 12, 9), Some(CHANIA));
    f.photos(5, DAD, on(5, 13, 9), Some((35.37, 24.47)));
    let found = f.scan().await;
    let (app, _home) = common::app_on(found.library.clone());
    let all = ask(&app, "GET", "/api/found", None).await;
    let title = all[0]["title"].as_str().unwrap();
    assert!(title.contains("Chania and "), "{title}");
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
    library.clone().read_new(Handle::quiet()).await.unwrap();
    let trips = library.journeys();
    assert_eq!(trips.len(), 1);
    assert_eq!(trips[0].start, on(4, 7, 8));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_one_week_folder_with_several_cameras_and_unlocated_photos_is_one_trip() {
    const RETHYMNO: At = (35.37, 24.47);
    const HERAKLION: At = (35.34, 25.13);
    let mut f = Folder::empty();
    // Seven days across three towns in Crete, with two phones, a friend's camera
    // without GPS, and unlocated photos with no camera model at all.
    for day in 5..=6 {
        f.photos(3, DAD, on(5, day, 10), Some(CHANIA));
    }
    for day in 7..=8 {
        f.photos(3, DAD, on(5, day, 10), Some(RETHYMNO));
    }
    for day in 9..=11 {
        f.photos(3, MUM, on(5, day, 10), Some(HERAKLION));
    }
    f.photos(2, MUM, on(5, 9, 15), None);
    f.photos(4, "Friend camera", on(5, 8, 13), None);
    f.photos(3, "", on(5, 10, 14), None);

    let total = f.count as usize;
    let found = f.scan().await;
    assert_eq!(found.spans(), [span("05-05", "05-11", total)]);
    assert!(found.trips[0].origin.is_none());
    assert_eq!(
        found.cameras_of(&found.trips[0]),
        ["", "Friend camera", DAD, MUM]
    );

    let (app, _home) = common::app_on(found.library.clone());
    let all = ask(&app, "GET", "/api/found", None).await;
    assert_eq!(all.as_array().unwrap().len(), 1);
    assert_eq!(all[0]["photos"], total);
    // Without a home country, a three-town holiday abroad still names its country.
    assert_eq!(all[0]["title"], "Greece", "{all}");

    let made = ask(
        &app,
        "POST",
        "/api/trips",
        Some(json!({ "journey": found.trips[0].id })),
    )
    .await;
    let trip: wayleaf::trips::Trip = serde_json::from_value(made).unwrap();
    let material = wayleaf::story::material(&found.library, &trip).unwrap();
    assert_eq!(material.len(), total, "no holiday photos stripped as home");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_one_week_folder_without_any_places_is_one_trip() {
    let mut f = Folder::empty();
    for day in 5..=10 {
        f.photos(2, DAD, on(5, day, 10), None);
        f.photos(1, MUM, on(5, day, 15), None);
    }
    let total = f.count as usize;
    let found = f.scan().await;
    assert_eq!(found.spans(), [span("05-05", "05-10", total)]);
    assert_eq!(found.trips[0].located, 0);
    assert!(found.trips[0].origin.is_none());

    let (app, _home) = common::app_on(found.library.clone());
    let all = ask(&app, "GET", "/api/found", None).await;
    assert_eq!(all.as_array().unwrap().len(), 1);
    assert_eq!(all[0]["photos"], total);
    assert!(!all[0]["cover"].is_null(), "{all}");
    assert!(!all[0]["title"].as_str().unwrap().is_empty(), "{all}");

    let made = ask(
        &app,
        "POST",
        "/api/trips",
        Some(json!({ "journey": found.trips[0].id })),
    )
    .await;
    assert_eq!(made["start"], "2025-05-05");
    assert_eq!(made["end"], "2025-05-10");
}

#[tokio::test(flavor = "multi_thread")]
async fn two_holidays_in_one_folder_are_two_trips() {
    // Different places, months apart, with several cameras and unlocated photos.
    let mut f = Folder::empty();
    for day in 5..=11 {
        f.photos(2, DAD, on(5, day, 10), Some(CHANIA));
    }
    f.photos(2, "Friend camera", on(5, 8, 12), None);
    for day in 10..=16 {
        f.photos(2, MUM, on(8, day, 10), Some(ROME));
    }
    f.photos(2, "", on(8, 12, 12), None);
    let found = f.scan().await;
    assert_eq!(
        found.spans(),
        [span("05-05", "05-11", 16), span("08-10", "08-16", 16)]
    );

    // Different places, only 16 days apart (May 5 to 11 and May 27 to June 2).
    let mut close = Folder::empty();
    for day in 5..=11 {
        close.photos(2, DAD, on(5, day, 10), Some(CHANIA));
    }
    for offset in 0..=6 {
        close.photos(2, DAD, on(5, 27, 10) + Duration::days(offset), Some(ROME));
    }
    let found = close.scan().await;
    assert_eq!(
        found.spans(),
        [span("05-05", "05-11", 14), span("05-27", "06-02", 14)]
    );

    // Two holidays without any GPS, weeks apart.
    let mut unlocated = Folder::empty();
    for day in 5..=11 {
        unlocated.photos(2, DAD, on(5, day, 10), None);
    }
    for offset in 0..=6 {
        unlocated.photos(2, DAD, on(5, 27, 10) + Duration::days(offset), None);
    }
    let found = unlocated.scan().await;
    assert_eq!(
        found.spans(),
        [span("05-05", "05-11", 14), span("05-27", "06-02", 14)]
    );

    // Same place, more than a year apart.
    let mut across_years = Folder::empty();
    for day in 5..=11 {
        let may_2024 = NaiveDate::from_ymd_opt(2024, 5, day)
            .unwrap()
            .and_hms_opt(10, 0, 0)
            .unwrap();
        across_years.photos(2, DAD, may_2024, Some(CHANIA));
        across_years.photos(2, DAD, on(8, day, 10), Some(CHANIA));
    }
    let found = across_years.scan().await;
    assert_eq!(
        found.spans(),
        [span("05-05", "05-11", 14), span("08-05", "08-11", 14)]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_one_day_folder_is_one_trip_and_few_stray_photos_are_not() {
    let mut day_out = Folder::empty();
    day_out.photos(4, DAD, on(5, 10, 9), Some(HAIFA));
    day_out.photos(3, MUM, on(5, 10, 12), Some(HAIFA));
    day_out.photos(3, "Friend camera", on(5, 10, 15), None);
    let found = day_out.scan().await;
    assert_eq!(found.spans(), [span("05-10", "05-10", 10)]);
    assert_eq!(found.trips[0].days, 1);

    let mut stray = Folder::empty();
    stray.photos(3, DAD, on(5, 10, 9), Some(HAIFA));
    let found = stray.scan().await;
    assert!(found.trips.is_empty(), "{:?}", found.spans());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_few_weeks_at_home_is_not_a_trip_while_a_two_week_or_moving_holiday_is() {
    // Four weeks at home, three days a week, two cameras plus unlocated photos.
    let mut four_weeks = Folder::empty();
    for day in (0..28).filter(|d| d % 7 % 2 == 0) {
        four_weeks.photos(2, DAD, on(5, 1, 10) + Duration::days(day), Some(TEL_AVIV));
        four_weeks.photos(1, MUM, on(5, 1, 18) + Duration::days(day), None);
    }
    assert!(four_weeks.scan().await.trips.is_empty());

    // Three weeks at home with daily photos.
    let mut daily = Folder::empty();
    for day in 0..21 {
        daily.photos(2, DAD, on(5, 1, 10) + Duration::days(day), Some(TEL_AVIV));
    }
    assert!(daily.scan().await.trips.is_empty());

    // Four Saturdays at home.
    let mut saturdays = Folder::empty();
    for week in 0..4 {
        saturdays.photos(
            6,
            DAD,
            on(5, 3, 10) + Duration::days(week * 7),
            Some(TEL_AVIV),
        );
    }
    assert!(saturdays.scan().await.trips.is_empty());

    // Four weeks without any GPS at all.
    let mut unlocated = Folder::empty();
    for day in (0..28).step_by(2) {
        unlocated.photos(2, DAD, on(5, 1, 10) + Duration::days(day), None);
    }
    assert!(unlocated.scan().await.trips.is_empty());

    // Contrast: two weeks in one city is one trip.
    let mut two_weeks = Folder::empty();
    for day in 0..14 {
        two_weeks.photos(2, DAD, on(5, 1, 10) + Duration::days(day), Some(ROME));
    }
    assert_eq!(two_weeks.scan().await.spans(), [span("05-01", "05-14", 28)]);

    // Contrast: a three-week moving holiday is one trip.
    const TOKYO: At = (35.68, 139.69);
    const KYOTO: At = (35.01, 135.77);
    const HOKKAIDO: At = (43.06, 141.35);
    let mut moving = Folder::empty();
    for (start_day, place) in [(0, TOKYO), (7, KYOTO), (14, HOKKAIDO)] {
        for offset in 0..7 {
            moving.photos(
                2,
                DAD,
                on(5, 1, 10) + Duration::days(start_day + offset),
                Some(place),
            );
        }
    }
    assert_eq!(moving.scan().await.spans(), [span("05-01", "05-21", 42)]);
}

#[tokio::test(flavor = "multi_thread")]
async fn not_a_trip_is_remembered_for_a_single_holiday_folder() {
    let mut f = Folder::empty();
    for day in 5..=11 {
        f.photos(2, DAD, on(5, day, 10), Some(CHANIA));
    }
    let found = f.scan().await;
    let folder = found._dir.path().to_path_buf();
    let home = tempfile::tempdir().unwrap();
    let start = || {
        let paths = Paths::under(home.path());
        App::new(paths, "test-key".into()).unwrap()
    };
    drop(found.library);

    let app = start();
    app.open_library(&folder).unwrap();
    say(&app, 0, "not", json!({})).await;
    let said = [trip("05-05", "05-11", true)];
    assert_eq!(listed(&app).await, said);

    // Two more photos in the holiday, restart, and scan new photos.
    let mut more = Folder {
        dir: tempfile::tempdir().unwrap(),
        count: 5000,
    };
    more.photos(2, DAD, on(5, 8, 15), Some(CHANIA));
    common::copy_dir(more.dir.path(), &folder);
    drop(app);
    let app = start();
    let library = app.open_library(&folder).unwrap();
    assert_eq!(library.clone().read_new(Handle::quiet()).await.unwrap(), 2);
    assert_eq!(listed(&app).await, said);
    drop(library);

    // Start fresh keeps the answer too.
    tokio::task::block_in_place(|| app.start_fresh(false)).unwrap();
    common::until("start fresh", || !app.jobs.busy()).await;
    assert_eq!(listed(&app).await, said);

    say(&app, 0, "yes", json!({})).await;
    assert_eq!(listed(&app).await, [trip("05-05", "05-11", false)]);
}

#[tokio::test(flavor = "multi_thread")]
async fn evenings_at_home_over_years_without_places_are_not_trips() {
    let evenings = |f: &mut Folder| {
        for i in 0..30 {
            f.photos(8, "Old camera", on(1, 5, 18) + Duration::days(i * 24), None);
        }
    };
    let mut f = Folder::empty();
    evenings(&mut f);
    assert_eq!(f.scan().await.spans(), []);

    // One holiday whose places are known doesn't make trips of the rest.
    let mut f = Folder::empty();
    evenings(&mut f);
    for day in 0..4 {
        f.photos(6, DAD, on(8, 10 + day, 10), Some(CHANIA));
    }
    assert_eq!(f.scan().await.spans().len(), 1);
}
