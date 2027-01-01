//! The finished sites: what is in them, and what must never be.

use std::collections::HashSet;
use std::path::Path;

use crate::common::{self, ask, send};
use axum::http::StatusCode;
use wayleaf::app::App;
use wayleaf::jobs::{Handle, JobState};
use wayleaf::site;
use wayleaf::story::special::{Joke, Special};
use wayleaf::story::{self, From};
use wayleaf::trips::{Crop, MapDetail, Style, Ticket, TicketKind, Trip};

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

fn page(app: &App, id: &str) -> String {
    std::fs::read_to_string(site::folder(&app.paths.trips, id).join("index.html")).unwrap()
}

/// Everything the page and its style sheet name is there, and all of it is
/// the site's own.
fn check_links(dir: &Path) {
    let html = std::fs::read_to_string(dir.join("index.html")).unwrap();
    let mut named = HashSet::new();
    for part in html.split('"').skip(1).step_by(2) {
        for one in part.split(", ") {
            let one = one.split(' ').next().unwrap();
            if one.starts_with("img/") || one.starts_with("assets/") || one == "icon.svg" {
                assert!(dir.join(one).is_file(), "{one} is missing");
                named.insert(one.to_string());
            }
        }
    }
    assert!(named.len() > 5);
    for css in std::fs::read_dir(dir.join("assets")).unwrap().flatten() {
        if css.path().extension().is_some_and(|e| e == "css") {
            let text = std::fs::read_to_string(css.path()).unwrap();
            for font in text.split("url(").skip(1) {
                let font = font.split(')').next().unwrap();
                assert!(dir.join("assets").join(font).is_file(), "{font}");
            }
            assert!(!text.contains("http"));
        }
    }
    for file in std::fs::read_dir(dir.join("img")).unwrap().flatten() {
        let name = format!("img/{}", file.file_name().to_string_lossy());
        assert!(named.contains(&name), "{name} is there for nothing");
    }
    for outside in ["src=\"http", "href=\"http", "url(http"] {
        assert!(!html.contains(outside));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_trek_becomes_a_site() {
    let (app, _home) = common::app().await;
    let photos = app.library().unwrap().root.clone();
    let before = common::fingerprint(&photos);
    let trip = trip(&app, "2026-04-03", "2026-04-06").await;
    let gpx = std::fs::read(&common::samples().gpx).unwrap();
    let uri = format!("/api/trips/{}/tracks?name=way.gpx", trip.id);
    assert_eq!(send(&app, "POST", &uri, gpx).await.0, StatusCode::OK);
    let first = trip.days[0].photos[0].photo.id;
    app.trips
        .change(&trip.id, None, |t| {
            t.title = "Sea to Sea <b>".into();
            t.photo(first).unwrap();
            t.photos_mut().next().unwrap().crop = Some(Crop {
                x: 0.25,
                y: 0.0,
                w: 0.5,
                h: 1.0,
            });
            t.photos_mut().next().unwrap().caption = "The first \"step\"".into();
            t.tickets = vec![
                Ticket {
                    id: "a".into(),
                    kind: TicketKind::Bus,
                    title: String::new(),
                    from: "Haifa".into(),
                    to: "Nahariya".into(),
                    starts: Some("2026-04-03T06:10:00".parse().unwrap()),
                    ends: None,
                    detail: "Line 271".into(),
                    private: "SECRET-REF".into(),
                    file: Some("secret-ticket.pdf".into()),
                    shown: true,
                },
                Ticket {
                    id: "b".into(),
                    kind: TicketKind::Stay,
                    title: "Hidden hostel".into(),
                    from: String::new(),
                    to: String::new(),
                    starts: None,
                    ends: None,
                    detail: String::new(),
                    private: String::new(),
                    file: None,
                    shown: false,
                },
            ];
            Ok(())
        })
        .unwrap();
    let trip = build(&app, &trip.id).await;
    let built = trip.built.clone().unwrap();
    assert_eq!((built.rev, built.photos), (trip.rev, trip.stills().count()));
    assert!(built.bytes < 20_000_000);

    let dir = site::folder(&app.paths.trips, &trip.id);
    check_links(&dir);
    let html = page(&app, &trip.id);
    assert!(html.contains("Sea to Sea &lt;b&gt;") && !html.contains("Sea <b>"));
    assert!(html.contains("class=\"way\"") && html.contains("class=\"spine\""));
    assert_eq!(html.matches("<article").count(), 4);
    assert_eq!(html.matches("class=\"route\"").count(), 4);
    assert!(html.contains("km on foot in 4 days"));
    assert!(html.contains("Haifa to Nahariya") && html.contains("06:10"));
    assert!(html.contains("noindex"));

    // Nothing hidden, nothing private: not in the page, not in a photo.
    let paths: Vec<&str> = trip.photos().map(|p| p.photo.path.as_str()).collect();
    for file in walkdir::WalkDir::new(&dir).into_iter().flatten() {
        if !file.file_type().is_file() {
            continue;
        }
        let bytes = std::fs::read(file.path()).unwrap();
        let has = |what: &str| bytes.windows(what.len()).any(|w| w == what.as_bytes());
        for secret in [
            "SECRET-REF",
            "secret-ticket",
            "Hidden hostel",
            "Exif",
            "EXIF",
            "GPSL",
        ] {
            assert!(!has(secret), "{secret} in {}", file.path().display());
        }
        for path in &paths {
            assert!(!has(path.rsplit('/').next().unwrap()), "{path}");
        }
    }

    // The crop: half as wide as the photo.
    let p = trip.photo(first).unwrap();
    let whole = p.photo.w as f64 / p.photo.h as f64;
    let shown = html
        .split("<a class=\"ph\"")
        .nth(1)
        .and_then(|a| a.split("aspect-ratio:").nth(1)?.split(';').next())
        .and_then(|a| a.split_once('/'))
        .map(|(w, h)| w.parse::<f64>().unwrap() / h.parse::<f64>().unwrap())
        .unwrap();
    assert!(
        (shown / (whole / 2.0) - 1.0).abs() < 0.02,
        "{shown} {whole}"
    );

    // The same trip again makes the same photos, and leaves nothing old.
    let stamp = |dir: &Path| common::fingerprint(&dir.join("img"));
    let was = stamp(&dir);
    std::fs::write(dir.join("old.html"), "x").unwrap();
    build(&app, &trip.id).await;
    assert_eq!(stamp(&dir), was);
    assert!(!dir.join("old.html").exists());
    assert_eq!(common::fingerprint(&photos), before);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_beach_week_is_calm_and_a_rough_map_is_rough() {
    let (app, _home) = common::app().await;
    let made = trip(&app, "2026-07-11", "2026-07-17").await;
    let trip = build(&app, &made.id).await;
    let html = page(&app, &trip.id);
    assert!(html.contains("class=\"diary\"") && !html.contains("class=\"spine\""));
    assert!(html.contains("class=\"map\"") && html.contains("class=\"dot\""));
    check_links(&site::folder(&app.paths.trips, &trip.id));

    app.trips
        .change(&trip.id, None, |t| {
            t.map = MapDetail::Rough;
            Ok(())
        })
        .unwrap();
    build(&app, &trip.id).await;
    let html = page(&app, &trip.id);
    assert!(html.contains("class=\"map\"") && !html.contains("class=\"dot\""));
    app.trips
        .change(&trip.id, None, |t| {
            t.map = MapDetail::Off;
            Ok(())
        })
        .unwrap();
    build(&app, &trip.id).await;
    assert!(!page(&app, &trip.id).contains("class=\"map\""));

    // Each of the other looks builds too.
    for style in [Style::City, Style::Road, Style::Classic] {
        app.trips
            .change(&trip.id, None, |t| {
                t.style = Some(style);
                t.map = MapDetail::Exact;
                Ok(())
            })
            .unwrap();
        build(&app, &trip.id).await;
        check_links(&site::folder(&app.paths.trips, &trip.id));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_small_limit_is_kept() {
    let (app, _home) = common::app().await;
    let made = trip(&app, "2026-07-11", "2026-07-17").await;
    let (library, trips) = (app.library().unwrap(), app.paths.trips.clone());
    let built = tokio::task::spawn_blocking(move || {
        site::build(&library, &trips, &made, 2_300_000, None, &Handle::quiet()).unwrap()
    })
    .await
    .unwrap();
    assert!(built.bytes <= 2_300_000, "{}", built.bytes);
    assert!(built.photos > 10);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_home_site_and_who_can_see_what() {
    let (app, _home) = common::app().await;
    let a = trip(&app, "2026-07-11", "2026-07-13").await;
    let b = trip(&app, "2026-04-03", "2026-04-04").await;
    for id in [&a.id, &b.id] {
        build(&app, id).await;
        assert!(!site::folder(&app.paths.trips, id)
            .join("vercel.json")
            .exists());
    }
    let all = app.trips.all();
    assert_eq!(
        site::build_home(&app.paths.trips, &all, "Our <trips>")
            .unwrap()
            .photos,
        2
    );
    let home_dir = site::home_folder(&app.paths.trips);
    assert!(!home_dir.join("vercel.json").exists());
    let here = std::fs::read_to_string(home_dir.join("index.html")).unwrap();
    assert!(here.contains("Our &lt;trips&gt;"));
    assert!(
        here.contains(&format!("{}/site/index.html", a.id).replace('/', "&#x2f;"))
            || here.contains(&format!("{}/site/index.html", a.id))
    );
    assert!(
        here.contains(&format!("{}/site/index.html", b.id).replace('/', "&#x2f;"))
            || here.contains(&format!("{}/site/index.html", b.id))
    );

    // The preview serves sites and nothing else.
    let get = |path: String| {
        let app = app.clone();
        async move { send(&app, "GET", &path, vec![]).await }
    };
    let (status, body) = get(format!("/site/{}/site/index.html", a.id)).await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.as_str().unwrap().contains("<!doctype html>"));
    for path in [
        format!("/site/{}/trip.json", a.id),
        format!("/site/{}/site/../trip.json", a.id),
        format!("/site/{}/site/..%2ftrip.json", a.id),
        format!("/site/{}/site/%2e%2e/trip.json", a.id),
        "/site/.home/preview/..%5c..%5cx".to_string(),
        "/site/../WayleafData/site/settings.json".to_string(),
    ] {
        let (status, body) = get(path.clone()).await;
        assert!(!body.to_string().contains("\"rev\""), "{path}");
        assert_ne!((status, body.is_object()), (StatusCode::OK, true), "{path}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn built_through_the_app() {
    let (app, _home) = common::app().await;
    let trip = trip(&app, "2026-07-11", "2026-07-12").await;
    let job = ask(&app, "POST", &format!("/api/trips/{}/site", trip.id), None).await;
    let id = job["id"].as_u64().unwrap();
    let state = || app.jobs.get(id).unwrap().state;
    common::until("the site", || state() != JobState::Running).await;
    assert_eq!(state(), JobState::Done);
    assert!(app.trips.load(&trip.id).unwrap().built.is_some());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_hebrew_trip_speaks_hebrew() {
    let (app, _home) = common::app().await;
    let trip = trip(&app, "2026-04-03", "2026-04-06").await;
    let gpx = std::fs::read(&common::samples().gpx).unwrap();
    let uri = format!("/api/trips/{}/tracks?name=way.gpx", trip.id);
    assert_eq!(send(&app, "POST", &uri, gpx).await.0, StatusCode::OK);
    app.trips
        .change(&trip.id, None, |t| {
            t.title = "מים אל ים".into();
            t.subtitle = "ארבעה ימים ברגל".into();
            t.tickets = vec![Ticket {
                kind: TicketKind::Bus,
                from: "חיפה".into(),
                to: "נהריה".into(),
                shown: true,
                id: "a".into(),
                title: String::new(),
                starts: None,
                ends: None,
                detail: String::new(),
                private: String::new(),
                file: None,
            }];
            Ok(())
        })
        .unwrap();
    build(&app, &trip.id).await;
    let html = page(&app, &trip.id);
    for part in [
        "<html lang=\"he\"",
        "aria-label=\"שלבים\"",
        "יום 1, יום שישי, 3 באפריל",
        "3 עד 6 באפריל 2026",
        "ק״מ ברגל ב־4 ימים",
        "אוטובוס",
        "חיפה אל נהריה",
    ] {
        assert!(html.contains(part), "{part}");
    }
    for english in ["Friday", "April", "Day 1", "on foot<", "Bus", "Stages"] {
        assert!(!html.contains(english), "{english}");
    }

    // A Hebrew home title makes the all-trips site Hebrew and right-to-left too.
    let all = app.trips.all();
    site::build_home(&app.paths.trips, &all, "הטיולים שלנו").unwrap();
    let home =
        std::fs::read_to_string(site::home_folder(&app.paths.trips).join("index.html")).unwrap();
    for part in [
        "<html lang=\"he\" dir=\"rtl\"",
        "טיול אחד",
        "תמונות",
        "<h2>איפה</h2>",
    ] {
        assert!(home.contains(part), "{part}");
    }
    for english in ["lang=\"en\"", "trip,", "photos", "<h2>Where</h2>"] {
        assert!(!home.contains(english), "{english}");
    }
    site::build_home(&app.paths.trips, &[], "הטיולים שלנו").unwrap();
    let empty_home =
        std::fs::read_to_string(site::home_folder(&app.paths.trips).join("index.html")).unwrap();
    assert!(empty_home.contains("הטיול הראשון יופיע כאן."));
}

/// As if the model had seen a cat in every other photo, and made a story of it.
fn cats(app: &App, trip: &Trip, many: &str) {
    let folder = app.paths.trips.join(&trip.id);
    let mut special = Special::load(&folder);
    for (i, p) in trip.stills().enumerate() {
        let seen = if i % 2 == 0 { "cat" } else { "umbrella" };
        let things = vec![seen.to_string(), "sand".into()];
        special.things.insert(p.photo.hash.clone(), things);
    }
    special.joke = Some(Joke {
        thing: "cat".into(),
        many: many.into(),
    });
    special.save(&folder).unwrap();
}

/// Each photo of the trip, as often as the page shows it.
fn shown(html: &str) -> Vec<i64> {
    let mut ids: Vec<i64> = html
        .split("data-photo=\"")
        .skip(1)
        .map(|rest| rest.split('"').next().unwrap().parse().unwrap())
        .collect();
    ids.sort_unstable();
    ids
}

fn all_photos(trip: &Trip) -> Vec<i64> {
    let mut ids: Vec<i64> = trip.stills().map(|p| p.photo.id).collect();
    ids.sort_unstable();
    ids
}

#[tokio::test(flavor = "multi_thread")]
async fn every_page_shows_the_whole_trip() {
    let (app, _home) = common::app().await;
    let beach = trip(&app, "2026-07-11", "2026-07-14").await;
    let walk = trip(&app, "2026-04-03", "2026-04-06").await;
    let pages = [(&beach, "diary"), (&beach, "joke"), (&walk, "way")];
    for (made, sign) in pages {
        for title in ["By the sea", "שבוע בים"] {
            let he = title != "By the sea";
            app.trips
                .change(&made.id, None, |t| {
                    t.title = title.into();
                    t.photos_mut().next().unwrap().caption = "A \"first\" <look>".into();
                    Ok(())
                })
                .unwrap();
            if sign == "joke" {
                cats(&app, made, if he { "חתולים" } else { "cats" });
            }
            let built = build(&app, &made.id).await;
            let dir = site::folder(&app.paths.trips, &made.id);
            check_links(&dir);
            let html = page(&app, &made.id);
            assert!(html.contains(&format!("class=\"{sign}\"")), "{sign}");
            // Each photo once, whatever the page.
            assert_eq!(shown(&html), all_photos(&built), "{sign}");
            assert_eq!(html.matches("<article").count(), 4);
            assert!(html.contains("&lt;look&gt;") && !html.contains("<look>"));
            assert_eq!(he, html.contains("dir=\"rtl\" class"), "{sign}");
            if sign == "joke" {
                let (line, end) = if he {
                    ("ואז הגיעו חתולים", "חתולים ב־")
                } else {
                    ("Then came the cats", "Cats in ")
                };
                assert!(html.contains(line) && html.contains(end));
            }
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_line_about_it_is_the_persons() {
    let (app, _home) = common::app().await;
    let trip = trip(&app, "2026-07-11", "2026-07-14").await;
    cats(&app, &trip, "cats");
    for (twist, there) in [("Cats <own> Crete", true), ("", false)] {
        app.trips
            .change(&trip.id, None, |t| {
                t.twist = Some(twist.into());
                Ok(())
            })
            .unwrap();
        build(&app, &trip.id).await;
        let html = page(&app, &trip.id);
        assert!(!html.contains("Then came"));
        assert_eq!(html.contains("Cats &lt;own&gt; Crete"), there);
        assert!(html.contains("class=\"joke\""));
    }
    // Once the cats are gone, so is the joke.
    let things = Special::load(&app.paths.trips.join(&trip.id)).things;
    app.trips
        .change(&trip.id, None, |t| {
            for day in &mut t.days {
                day.photos
                    .retain(|p| things.get(&p.photo.hash).is_some_and(|t| t[0] != "cat"));
            }
            Ok(())
        })
        .unwrap();
    build(&app, &trip.id).await;
    assert!(!page(&app, &trip.id).contains("class=\"joke\""));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_hidden_map_hides_the_way() {
    let (app, _home) = common::app().await;
    let trip = trip(&app, "2026-04-03", "2026-04-06").await;
    build(&app, &trip.id).await;
    assert!(page(&app, &trip.id).contains("class=\"line\""));
    app.trips
        .change(&trip.id, None, |t| {
            t.map = MapDetail::Off;
            Ok(())
        })
        .unwrap();
    build(&app, &trip.id).await;
    let html = page(&app, &trip.id);
    assert!(html.contains("class=\"diary\"") && !html.contains("class=\"line\""));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_trip_keeps_its_look_and_the_next_one_gets_another() {
    let (app, _home) = common::app().await;
    let used = |t: &Trip| Special::load(&app.paths.trips.join(&t.id)).used.unwrap();
    let one = trip(&app, "2026-07-11", "2026-07-13").await;
    build(&app, &one.id).await;
    let first = used(&one);
    let two = trip(&app, "2026-07-14", "2026-07-16").await;
    build(&app, &two.id).await;
    assert_ne!(used(&two).letters, first.letters);
    app.trips
        .change(&one.id, None, |t| {
            t.photos_mut().last().unwrap().caption = "Home again".into();
            Ok(())
        })
        .unwrap();
    build(&app, &one.id).await;
    assert_eq!(used(&one), first);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_day_with_nothing_on_it_is_left_out() {
    let (app, _home) = common::app().await;
    for (from, to) in [("2026-07-11", "2026-07-14"), ("2026-04-03", "2026-04-06")] {
        let trip = trip(&app, from, to).await;
        let days = |html: &str| -> Vec<usize> {
            (1..=4)
                .filter(|n| html.contains(&format!("id=\"day-{n}\"")))
                .collect()
        };
        let change = |change: &dyn Fn(&mut Trip)| {
            app.trips
                .change(&trip.id, None, |t| {
                    change(t);
                    Ok(())
                })
                .unwrap();
        };
        change(&|t| {
            t.days[1].photos.clear();
            t.days[1].text.clear();
            t.days[1].yours = false;
            t.tickets.clear();
        });
        build(&app, &trip.id).await;
        // What Wayleaf wrote by itself doesn't make a day.
        assert_eq!(days(&page(&app, &trip.id)), [1, 3, 4], "{from}");

        change(&|t| {
            t.days[1].text = "It rained.".into();
            t.days[1].yours = true;
        });
        build(&app, &trip.id).await;
        assert_eq!(days(&page(&app, &trip.id)), [1, 2, 3, 4], "{from}");

        change(&|t| {
            t.days[1].text.clear();
            t.days[1].title.clear();
            t.tickets = vec![Ticket {
                id: "ferry".into(),
                kind: TicketKind::Ferry,
                title: "Ferry".into(),
                from: String::new(),
                to: String::new(),
                starts: Some(format!("{}T10:00:00", t.days[1].date).parse().unwrap()),
                ends: None,
                detail: String::new(),
                private: String::new(),
                file: None,
                shown: true,
            }];
        });
        build(&app, &trip.id).await;
        assert_eq!(days(&page(&app, &trip.id)), [1, 2, 3, 4], "{from}");
    }
}

/// Phone photos of 12 megapixels, with fine detail all over.
fn big_photos(root: &Path, count: u32) {
    use rayon::prelude::*;
    let dir = root.join("2026/08");
    std::fs::create_dir_all(&dir).unwrap();
    // Worked out once a row and once a column, not for each of 12 million dots.
    let waves = [(0.004, 0.003, 40.0), (0.09, 0.07, 40.0), (0.6, 0.5, 16.0)];
    let down = waves.map(|(_, b, _)| (0..3000).map(|y| (y as f32 * b).cos()).collect::<Vec<_>>());
    (0..count).into_par_iter().for_each(|n| {
        let across = waves.map(|(a, _, high)| {
            let at = |x| (x as f32 * a + n as f32).sin() * high;
            (0..4000).map(at).collect::<Vec<f32>>()
        });
        let mut buf = vec![0u8; 4000 * 3000 * 3];
        let tint = n as f32 * 5.0;
        for (y, row) in buf.as_chunks_mut::<{ 4000 * 3 }>().0.iter_mut().enumerate() {
            let (d0, d1, d2) = (down[0][y], down[1][y], down[2][y]);
            for (x, px) in row.as_chunks_mut::<3>().0.iter_mut().enumerate() {
                let v = 120.0 + across[0][x] * d0 + across[1][x] * d1 + across[2][x] * d2;
                px[0] = v as u8;
                px[1] = (v * 0.9) as u8;
                px[2] = (v * 0.7 + tint) as u8;
            }
        }
        let image = image::RgbImage::from_raw(4000, 3000, buf).unwrap();
        let mut jpeg = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 90)
            .encode_image(&image)
            .unwrap();
        let taken = format!("2026-08-0{}T10:{:02}:00", 1 + n % 3, n);
        let whole = wayleaf::samples::with_exif(
            &jpeg,
            taken.parse().unwrap(),
            Some((48.2, 16.37, 180.0)),
            1,
        );
        std::fs::write(dir.join(format!("IMG_{n:04}.jpg")), whole).unwrap();
    });
}

#[tokio::test(flavor = "multi_thread")]
async fn big_photos_are_sharp_when_there_is_room() {
    let photos = tempfile::tempdir().unwrap();
    big_photos(photos.path(), 3);
    let library = std::sync::Arc::new(wayleaf::engine::Library::open(photos.path(), &[]).unwrap());
    library.clone().scan(Handle::quiet()).await.unwrap();
    let (app, _home) = common::app_on(library);
    let made = trip(&app, "2026-08-01", "2026-08-03").await;
    let dir = site::folder(&app.paths.trips, &made.id);

    let widest = |end: &str| {
        std::fs::read_dir(dir.join("img"))
            .unwrap()
            .flatten()
            .filter(|f| {
                let name = f.file_name().to_string_lossy().to_string();
                name.contains('-') != end.is_empty() && name.ends_with(&format!("{end}.webp"))
            })
            .map(|f| image::image_dimensions(f.path()).unwrap().0)
            .collect::<HashSet<_>>()
    };
    build(&app, &made.id).await;
    check_links(&dir);
    assert_eq!(widest(""), [2560].into());
    assert_eq!(widest("-m"), [1600].into());
    assert_eq!(widest("-s"), [800].into());
    // The page itself starts from the small copy.
    let html = page(&app, &made.id);
    let mut shown = html.split("class=\"ph\"").skip(1).peekable();
    assert!(shown.peek().is_some());
    assert!(shown.all(|p| p.split("srcset").next().unwrap().contains("-s.webp\"")));

    // Less room: smaller copies, and the middle ones are gone with them.
    let whole = common::fingerprint(&dir).iter().map(|f| f.1).sum::<u64>();
    assert!(whole > 3_000_000, "{whole}");
    let (library, trips) = (app.library().unwrap(), app.paths.trips.clone());
    let built = tokio::task::spawn_blocking(move || {
        site::build(&library, &trips, &made, 1_500_000, None, &Handle::quiet()).unwrap()
    })
    .await
    .unwrap();
    assert!(built.bytes <= 1_500_000, "{}", built.bytes);
    check_links(&dir);
}
