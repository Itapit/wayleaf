//! Captions: which photos get one, who they name, and what is left alone.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use crate::common::{self, ask, send};
use axum::http::StatusCode;
use rusqlite::params;
use serde_json::{json, Value};
use wayleaf::ai::captions::Writer;
use wayleaf::ai::local::Local;
use wayleaf::app::App;
use wayleaf::engine::Library;
use wayleaf::jobs::Handle;
use wayleaf::trips::{By, Trip};

/// Faces in the beach photos: every first photo has Dana, every second Tal,
/// every third somebody nobody named. Rina is named, but in none of them.
fn people(library: &Library) {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let day = |d| chrono::NaiveDate::from_ymd_opt(2026, 7, d).unwrap();
        let photos = library.photos_between(day(11), day(13)).unwrap();
        let conn = library.conn();
        for (id, name) in [(901, "Dana"), (902, "Tal"), (904, "Rina")] {
            conn.execute(
                "INSERT INTO face_clusters (id, name) VALUES (?1, ?2)",
                params![id, name],
            )
            .unwrap();
        }
        for (i, photo) in photos.iter().enumerate() {
            let who = [Some(901), Some(902), None][i % 3];
            conn.execute(
                "INSERT INTO faces (photo_id, bbox_x, bbox_y, bbox_width, bbox_height, confidence,
                                    embedding, cluster_id)
                 VALUES (?1, 0.1, 0.2, 0.2, 0.3, 0.95, ?2, ?3)",
                params![photo.id, vec![0u8; 2048], who],
            )
            .unwrap();
        }
    });
}

async fn beach(app: &App) -> Value {
    people(&app.library().unwrap());
    ask(
        app,
        "POST",
        "/api/trips",
        Some(json!({ "start": "2026-07-11", "end": "2026-07-13" })),
    )
    .await
}

fn writer(app: &App, trip: &Value) -> Writer {
    Writer {
        app: app.clone(),
        trip: trip["id"].as_str().unwrap().into(),
        language: "English".into(),
        photo: None,
        rewrite: false,
    }
}

/// Who the model was told is in the photo.
fn told(prompt: &str) -> Option<String> {
    let rest = prompt.split("n it: ").nth(1)?;
    Some(rest.split([' ', '.']).next()?.to_string())
}

/// A caption that passes, another one each time.
fn line(prompt: &str, n: usize) -> String {
    let what = [
        "jumps over a wave",
        "eats an orange ice cream",
        "builds a castle with shells",
        "sleeps under a striped umbrella",
        "throws a red ball",
        "reads the paper by candles",
        "feeds two thin cats",
        "climbs an old wall",
        "pours lemonade for everyone",
        "ties a blue boat",
        "paints a wooden door",
        "waves from the balcony",
    ];
    let who = told(prompt).unwrap_or("A small dog".into());
    format!("{who} {}", what[n % what.len()])
}

struct Asked {
    /// Every question with a photo.
    looks: Mutex<Vec<String>>,
    /// Every question for lines, about a day's photos together.
    lines: Mutex<Vec<String>>,
    /// How many photos those were about.
    written: Mutex<usize>,
    translations: Mutex<usize>,
}

impl Asked {
    fn photos(&self) -> usize {
        self.looks.lock().unwrap().len()
    }

    fn rounds(&self) -> usize {
        self.lines.lock().unwrap().len()
    }
}

fn in_hebrew(name: &str) -> Option<&'static str> {
    match name {
        "Dana" => Some("דנה"),
        "Tal" => Some("טל"),
        _ => None,
    }
}

/// A stand-in for llama.cpp's server that remembers what it was asked. `caption`
/// gets what was said about one photo, and how many it was asked for so far.
async fn model(
    caption: impl Fn(&str, usize) -> String + Send + Sync + 'static,
    translate: impl Fn(&str, usize) -> String + Send + Sync + 'static,
) -> (Local, Arc<Asked>) {
    let asked = Arc::new(Asked {
        looks: Mutex::default(),
        lines: Mutex::default(),
        written: Mutex::new(0),
        translations: Mutex::new(0),
    });
    let kept = asked.clone();
    let fns = Arc::new((caption, translate));
    let answer = move |axum::Json(body): axum::Json<Value>| {
        let (kept, fns) = (kept.clone(), fns.clone());
        async move {
            // A photo comes as a list with a picture, a translation as words.
            let content = &body["messages"][0]["content"];
            let picture = content.as_array();
            let words = match picture {
                Some(parts) => parts.iter().find_map(|c| c["text"].as_str()).unwrap(),
                None => content.as_str().unwrap(),
            }
            .to_string();
            let text = if picture.is_some() {
                kept.looks.lock().unwrap().push(words);
                "Someone is by the sea.".into()
            } else if words.contains("Write three lines for each photo") {
                kept.lines.lock().unwrap().push(words.clone());
                let mut n = kept.written.lock().unwrap();
                let photos = words.lines().filter(|l| l.starts_with("Photo "));
                let lines = photos.enumerate().map(|(i, photo)| {
                    *n += 1;
                    let line = fns.0(photo, *n);
                    format!("{0}a. {line}\n{0}b. {line}\n", i + 1)
                });
                lines.collect()
            } else if let Some(name) = in_hebrew(words.lines().last().unwrap()) {
                // A name alone, asked once for all the captions.
                name.into()
            } else {
                let mut n = kept.translations.lock().unwrap();
                *n += 1;
                fns.1(&words, *n)
            };
            axum::Json(
                json!({ "choices": [{ "finish_reason": "stop", "message": { "content": text } }] }),
            )
        }
    };
    let router = axum::Router::new().route("/v1/chat/completions", axum::routing::post(answer));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await });
    (Local::at(&url, "k"), asked)
}

/// Write with this model, in a language that needs no translator.
async fn write(writer: &Writer, pen: Local) -> anyhow::Result<usize> {
    writer
        .with_local(
            &writer.app.library().unwrap(),
            async || Ok(pen),
            async || panic!("this needs no translator"),
            &Handle::quiet(),
        )
        .await
}

fn load(app: &App, trip: &Value) -> Trip {
    app.trips.load(trip["id"].as_str().unwrap()).unwrap()
}

fn captions(trip: &Trip) -> BTreeMap<i64, String> {
    trip.photos()
        .filter(|p| !p.caption.is_empty())
        .map(|p| (p.photo.id, p.caption.clone()))
        .collect()
}

/// Who is in each photo, as the library has it.
fn who(app: &App, photo: i64) -> Option<String> {
    let library = app.library().unwrap();
    let conn = library.conn();
    conn.query_row(
        "SELECT c.name FROM faces f JOIN face_clusters c ON c.id = f.cluster_id WHERE f.photo_id = ?1",
        [photo],
        |r| r.get(0),
    )
    .ok()
}

fn at_most_a_few(trip: &Trip) {
    for day in &trip.days {
        let n = day.photos.iter().filter(|p| !p.caption.is_empty()).count();
        let most = day.photos.len().div_ceil(3).min(3);
        assert!(
            n <= most,
            "{n} captions on a day with {} photos",
            day.photos.len()
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_few_captions_a_day_with_the_right_names() {
    let (app, _home) = common::app().await;
    let _hold = app.hold_making();
    let trip = beach(&app).await;
    let (pen, asked) = model(line, |_, _| unreachable!()).await;
    let n = write(&writer(&app, &trip), pen).await.unwrap();
    let after = load(&app, &trip);
    let written = captions(&after);
    assert_eq!(n, written.len());
    assert!(n >= 3 && n < after.photos().count(), "{n}");
    at_most_a_few(&after);
    // Both of them are told about, and only where they are.
    for name in ["Dana", "Tal"] {
        assert!(written.values().any(|c| c.starts_with(name)), "{written:?}");
    }
    for (id, caption) in &written {
        if let Some(name) = who(&app, *id) {
            assert!(caption.starts_with(&name), "{caption}");
        }
    }
    let looks = asked.looks.lock().unwrap().clone();
    let asked = asked.lines.lock().unwrap().clone();
    assert!(
        looks.iter().chain(&asked).all(|q| !q.contains("Rina")),
        "a name of someone who isn't there"
    );
    // People with a name are teased a little, and the rest is a diary.
    for q in &asked {
        let named = told(q).is_some();
        assert_eq!(q.contains("with a warm smile"), named, "{q}");
        assert_eq!(q.contains("travel diary"), !named, "{q}");
    }
    // A day's photos are written together, once for each of the two.
    assert!(asked.len() <= 2 * after.days.len(), "{}", asked.len());
    assert!(asked.iter().any(|q| q.contains("\nPhoto 2. ")));
    // A later day is told what the earlier ones say, so as not to repeat it.
    assert!(!asked[0].contains("Already written for this trip"));
    assert!(asked
        .last()
        .unwrap()
        .contains("Already written for this trip"));
    // A second run has nothing left to say, and doesn't wake the model.
    let again = writer(&app, &trip)
        .with_local(
            &app.library().unwrap(),
            async || panic!("nothing to write"),
            async || panic!("nothing to translate"),
            &Handle::quiet(),
        )
        .await
        .unwrap();
    assert_eq!(again, 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn wrong_names_places_and_repeats_never_get_in() {
    let (app, _home) = common::app().await;
    let _hold = app.hold_making();
    let trip = beach(&app).await;
    for wrong in [
        "Rina jumps over a wave",
        "Dana and Tal and Michael jump over a wave",
        "Dana and Tal look at the boats of Chania",
        "Dana and Tal wait for their mother",
        "sea, sun, sand, boats",
        ":[{",
    ] {
        let (pen, asked) = model(move |_, _| wrong.into(), |_, _| unreachable!()).await;
        assert_eq!(
            write(&writer(&app, &trip), pen).await.unwrap(),
            0,
            "{wrong}"
        );
        let days = load(&app, &trip).days.len();
        assert!(asked.rounds() > days, "it is asked again");
        assert!(captions(&load(&app, &trip)).is_empty(), "{wrong}");
    }
    // The same words all over: once a day at most.
    let same = |q: &str, _| format!("{} looks at the water", told(q).unwrap_or("A dog".into()));
    let (pen, _) = model(same, |_, _| unreachable!()).await;
    write(&writer(&app, &trip), pen).await.unwrap();
    for day in &load(&app, &trip).days {
        let mut all: Vec<_> = day
            .photos
            .iter()
            .map(|p| &p.caption)
            .filter(|c| !c.is_empty())
            .collect();
        let n = all.len();
        all.sort();
        all.dedup();
        assert_eq!(n, all.len());
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn your_words_stay_and_count() {
    let (app, _home) = common::app().await;
    let _hold = app.hold_making();
    let trip = beach(&app).await;
    let id = trip["id"].as_str().unwrap();
    app.trips
        .change(id, None, |t| {
            // As many as Wayleaf would write on the first day, and words from
            // before that don't say who wrote them on the second.
            let most = t.days[0].photos.len().div_ceil(3).min(3);
            for (i, p) in t.days[0].photos.iter_mut().take(most).enumerate() {
                p.caption = format!("Mine {i}");
                p.caption_by = Some(By::You);
            }
            t.days[1].photos[0].caption = "Older words".into();
            t.days[2].yours = true;
            t.days[2].text = "Also mine".into();
            Ok(())
        })
        .unwrap();
    let before = load(&app, &trip);
    for rewrite in [false, true] {
        let (pen, _) = model(line, |_, _| unreachable!()).await;
        let mut w = writer(&app, &trip);
        w.rewrite = rewrite;
        write(&w, pen).await.unwrap();
        let after = load(&app, &trip);
        assert_eq!(after.days[0], before.days[0]);
        assert_eq!(after.days[1].photos[0].caption, "Older words");
        assert_eq!(after.days[2].text, "Also mine");
        at_most_a_few(&after);
        assert!(captions(&after).len() > captions(&before).len());
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn writing_again_takes_away_the_ones_from_before() {
    let (app, _home) = common::app().await;
    let _hold = app.hold_making();
    let trip = beach(&app).await;
    let id = trip["id"].as_str().unwrap();
    // As it used to be: a line under every photo.
    app.trips
        .change(id, None, |t| {
            for (i, p) in t.photos_mut().enumerate() {
                p.caption = "Chania in the morning".into();
                p.caption_by = Some(if i % 2 == 0 { By::Facts } else { By::Local });
            }
            Ok(())
        })
        .unwrap();
    let mut again = writer(&app, &trip);
    again.rewrite = true;
    let (pen, _) = model(line, |_, _| unreachable!()).await;
    let n = write(&again, pen).await.unwrap();
    let after = load(&app, &trip);
    at_most_a_few(&after);
    assert_eq!(captions(&after).len(), n);
    assert!(captions(&after).values().all(|c| !c.contains("Chania")));
    assert!(after
        .photos()
        .all(|p| p.caption_by == (!p.caption.is_empty()).then_some(By::Local)));
}

#[tokio::test(flavor = "multi_thread")]
async fn one_photo_is_written_when_asked() {
    let (app, _home) = common::app().await;
    let _hold = app.hold_making();
    let trip = beach(&app).await;
    let (pen, _) = model(line, |_, _| unreachable!()).await;
    write(&writer(&app, &trip), pen).await.unwrap();
    let before = captions(&load(&app, &trip));
    // Also one that wasn't worth one by itself.
    let bare = load(&app, &trip)
        .photos()
        .map(|p| p.photo.id)
        .find(|id| !before.contains_key(id))
        .unwrap();
    let had = *before.keys().next().unwrap();
    for (target, does) in [
        (bare, "dances on a table"),
        (had, "sings through a paper cup"),
    ] {
        let mut single = writer(&app, &trip);
        single.photo = Some(target);
        let new = move |q: &str, _| format!("{} {does}", told(q).unwrap_or("A cat".into()));
        let (pen, asked) = model(new, |_, _| unreachable!()).await;
        assert_eq!(write(&single, pen).await.unwrap(), 1);
        assert_eq!(asked.photos(), 1);
        // It is told what that day says already.
        let day = load(&app, &trip).days.into_iter().find(|d| {
            let mut ids = d.photos.iter().map(|p| p.photo.id);
            ids.any(|id| id == target)
        });
        let mut others = day.unwrap().photos;
        others.retain(|p| p.photo.id != target && !p.caption.is_empty());
        let question = asked.lines.lock().unwrap()[0].clone();
        for p in others {
            assert!(question.contains(&format!("- {}\n", p.caption)));
        }
        assert!(captions(&load(&app, &trip))[&target].ends_with(does));
    }
    let after = captions(&load(&app, &trip));
    for (id, caption) in before.iter().filter(|(id, _)| **id != had) {
        assert_eq!(&after[id], caption);
    }
    // When nothing good comes, it says so and the old one stays.
    let mut single = writer(&app, &trip);
    single.photo = Some(had);
    let (pen, asked) = model(|_, _| ":[{".into(), |_, _| unreachable!()).await;
    let error = write(&single, pen).await.unwrap_err();
    assert!(error.to_string().contains("no good caption"), "{error}");
    assert_eq!((asked.photos(), asked.rounds()), (1, 3));
    assert_eq!(captions(&load(&app, &trip)), after);

    // One's own caption can't be replaced this way, and places and times
    // aren't offered any more.
    let id = trip["id"].as_str().unwrap();
    app.trips
        .change(id, None, |t| {
            let p = t.photos_mut().find(|p| p.photo.id == bare).unwrap();
            p.caption = "My own line".into();
            p.caption_by = Some(By::You);
            Ok(())
        })
        .unwrap();
    for (body, status) in [
        (
            json!({ "with": "local", "photo": bare }),
            StatusCode::BAD_REQUEST,
        ),
        (json!({ "with": "facts" }), StatusCode::UNPROCESSABLE_ENTITY),
    ] {
        let uri = format!("/api/trips/{id}/captions");
        let (got, _) = send(&app, "POST", &uri, body.to_string().into_bytes()).await;
        assert_eq!(got, status, "{body}");
    }
    assert_eq!(captions(&load(&app, &trip))[&bare], "My own line");
}

#[tokio::test(flavor = "multi_thread")]
async fn writing_everything_again_goes_on_after_a_stop() {
    use std::sync::atomic::Ordering;
    let (app, _home) = common::app().await;
    let _hold = app.hold_making();
    let trip = beach(&app).await;
    let (pen, _) = model(line, |_, _| unreachable!()).await;
    let total = write(&writer(&app, &trip), pen).await.unwrap();
    let first = captions(&load(&app, &trip));

    let mut again = writer(&app, &trip);
    again.rewrite = true;
    let job = Handle::quiet();
    let cancel = job.cancel.clone();
    let stop_in_the_first_day = move |q: &str, n| {
        if n == 1 {
            cancel.store(true, Ordering::Relaxed);
        }
        line(q, n + 4)
    };
    let (pen, _) = model(stop_in_the_first_day, |_, _| unreachable!()).await;
    let library = app.library().unwrap();
    let ended = again
        .with_local(&library, async || Ok(pen), async || panic!(), &job)
        .await;
    assert!(ended.is_err());
    let half = captions(&load(&app, &trip));
    let new = |now: &BTreeMap<i64, String>| now.iter().filter(|(id, c)| first[id] != **c).count();
    let done = new(&half);
    assert_eq!(half.len(), total);
    assert!(done > 0 && done < total, "{done} of {total}");

    let (pen, asked) = model(|q, n| line(q, n + 6), |_, _| unreachable!()).await;
    write(&again, pen).await.unwrap();
    let after = captions(&load(&app, &trip));
    assert_eq!(asked.photos(), total - done);
    assert_eq!(after.len(), total);
    for (id, caption) in half.iter().filter(|(id, c)| first[id] != **c) {
        assert_eq!(&after[id], caption, "written again twice");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_caption_taken_away_stays_away() {
    let (app, _home) = common::app().await;
    let _hold = app.hold_making();
    let trip = beach(&app).await;
    let (pen, _) = model(line, |_, _| unreachable!()).await;
    write(&writer(&app, &trip), pen).await.unwrap();
    let id = trip["id"].as_str().unwrap();
    let uri = format!("/api/trips/{id}");
    let mut edit = ask(&app, "GET", &uri, None).await;
    let target = *captions(&load(&app, &trip)).keys().next().unwrap();
    for day in edit["days"].as_array_mut().unwrap() {
        for photo in day["photos"].as_array_mut().unwrap() {
            if photo["id"] == target {
                photo["caption"] = "".into();
                photo["caption_by"] = "you".into();
            }
        }
    }
    ask(&app, "PUT", &uri, Some(edit)).await;
    for rewrite in [false, true] {
        let mut writer = writer(&app, &trip);
        writer.rewrite = rewrite;
        let (pen, _) = model(|q, n| line(q, n + 5), |_, _| unreachable!()).await;
        write(&writer, pen).await.unwrap();
        assert!(!captions(&load(&app, &trip)).contains_key(&target));
    }
}

/// Hebrew for a caption, with the name in Hebrew letters as a translator does.
fn hebrew(prompt: &str, n: usize) -> String {
    let name = ["Dana", "Tal"]
        .into_iter()
        .find(|n| prompt.contains(n))
        .and_then(in_hebrew)
        .unwrap_or("כלב");
    let what = [
        "קופץ מעל גל",
        "אוכל גלידה",
        "ישן בצל",
        "זורק כדור",
        "קורא עיתון",
    ][n % 5];
    format!("{name} {what} ליד המים.")
}

#[tokio::test(flavor = "multi_thread")]
async fn hebrew_goes_by_way_of_english_and_keeps_names() {
    let (app, _home) = common::app().await;
    let _hold = app.hold_making();
    let trip = beach(&app).await;
    let (pen, asked) = model(line, |_, _| unreachable!()).await;
    // The first one comes back as it was, the second without its name.
    let (tongue, translated) = model(
        |_, _| unreachable!(),
        |q, n| match n {
            1 => q.lines().last().unwrap().into(),
            2 => "מישהו קופץ מעל גל".into(),
            _ => hebrew(q, n),
        },
    )
    .await;
    let mut w = writer(&app, &trip);
    w.language = "Hebrew".into();
    let n = w
        .with_local(
            &app.library().unwrap(),
            async || Ok(pen),
            async || Ok(tongue),
            &Handle::quiet(),
        )
        .await
        .unwrap();
    assert!(asked.lines.lock().unwrap()[0].contains("in English"));
    let tried = *translated.translations.lock().unwrap();
    assert_eq!(n, tried - 2);
    let after = load(&app, &trip);
    assert_eq!(captions(&after).len(), n);
    for (id, caption) in captions(&after) {
        assert!(caption.contains("ליד המים"), "{caption}");
        if let Some(name) = who(&app, id) {
            assert!(caption.contains(&name), "{caption}");
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn stopping_halfway_keeps_hebrew_progress_across_both_phases() {
    use std::sync::atomic::Ordering;

    let (app, home) = common::app().await;
    let _hold = app.hold_making();
    let trip = beach(&app).await;
    let id = trip["id"].as_str().unwrap();
    let library = app.library().unwrap();
    let drafts_file = home.path().join(format!("Trips/{id}/caption-drafts.json"));
    // How many there are when nothing stops it.
    let total = {
        let other = beach(&app).await;
        let (pen, _) = model(line, |_, _| unreachable!()).await;
        write(&writer(&app, &other), pen).await.unwrap()
    };
    assert!(total >= 4, "{total}");

    // Run 1: stop while the first day is captioned in English.
    let job1 = Handle::quiet();
    let cancel1 = job1.cancel.clone();
    let (pen1, asked1) = model(
        move |q, n| {
            if n == 1 {
                cancel1.store(true, Ordering::Relaxed);
            }
            line(q, n)
        },
        |_, _| unreachable!(),
    )
    .await;
    let mut write = writer(&app, &trip);
    write.language = "Hebrew".into();
    let err = write
        .with_local(
            &library,
            async || Ok(pen1),
            async || panic!("the translator must not wake when stopped before it"),
            &job1,
        )
        .await
        .unwrap_err();
    assert!(err.to_string().contains("Stopped"), "{err}");
    let drafted = *asked1.written.lock().unwrap();
    assert!(drafted < total, "{drafted} of {total}");
    assert!(drafts_file.exists(), "finished English drafts are kept");

    // Run 2: carry on without asking about those again, then stop after 2
    // translations.
    let job2 = Handle::quiet();
    let cancel2 = job2.cancel.clone();
    let (pen2, asked2) = model(move |q, n| line(q, n + drafted), |_, _| unreachable!()).await;
    let (tongue2, translated2) = model(
        |_, _| unreachable!(),
        move |q, n| {
            if n == 2 {
                cancel2.store(true, Ordering::Relaxed);
            }
            hebrew(q, n)
        },
    )
    .await;
    let err = write
        .with_local(&library, async || Ok(pen2), async || Ok(tongue2), &job2)
        .await
        .unwrap_err();
    assert!(err.to_string().contains("Stopped"), "{err}");
    assert_eq!(asked2.photos() + asked1.photos(), total);
    assert_eq!(*translated2.translations.lock().unwrap(), 2);
    assert_eq!(captions(&load(&app, &trip)).len(), 2);
    assert!(drafts_file.exists(), "the other English drafts stay");

    // Run 3: only the rest is translated.
    let (tongue3, translated3) = model(|_, _| unreachable!(), hebrew).await;
    let n = write
        .with_local(
            &library,
            async || panic!("the vision model has nothing left to do"),
            async || Ok(tongue3),
            &Handle::quiet(),
        )
        .await
        .unwrap();
    assert_eq!(n, total - 2);
    assert_eq!(*translated3.translations.lock().unwrap(), total - 2);
    assert!(!drafts_file.exists(), "drafts are gone when finished");
    let done = load(&app, &trip);
    assert_eq!(captions(&done).len(), total);
    at_most_a_few(&done);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_caption_model_is_chosen_or_automatic() {
    let (app, _home) = common::app().await;
    let set = async |body: Value| ask(&app, "PUT", "/api/settings", Some(body)).await;
    let s = set(json!({ "caption_model": "large" })).await;
    assert_eq!(s["caption_model"], "large");
    assert_eq!(s["models"]["size"], "large");
    let bytes = s["models"]["pen"]["bytes"].as_u64().unwrap();
    assert!(bytes > 7_000_000_000);
    let s = set(json!({ "language": "Hebrew" })).await;
    assert!(s["models"]["pen"]["bytes"].as_u64().unwrap() > bytes + 5_000_000_000);
    let s = set(json!({ "caption_model": "automatic" })).await;
    assert_eq!(s["caption_model"], Value::Null);
    assert_eq!(s["models"]["size"], s["models"]["fits"]);
    assert!(s["models"]["computer"]["memory"].as_u64().unwrap() > 1_000_000_000);
}

#[tokio::test(flavor = "multi_thread")]
async fn settings_update_and_omit_removed_connections() {
    let (app, _home) = common::app().await;
    let settings = ask(
        &app,
        "PUT",
        "/api/settings",
        Some(json!({ "language": "Hebrew", "site_budget_mb": 1 })),
    )
    .await;
    assert_eq!(settings["language"], "Hebrew");
    assert_eq!(settings["site_budget_mb"], 5);
    let obj = settings.as_object().unwrap();
    for removed in [
        "claude",
        "claude_on",
        "vercel",
        "vercel_team",
        "external_model",
    ] {
        assert!(!obj.contains_key(removed), "{removed} should be gone");
    }
    for body in [
        json!({ "vercel_team": "team_x" }),
        json!({ "external_model": "claude-opus-5-6" }),
    ] {
        let (status, _) = send(&app, "PUT", "/api/settings", body.to_string().into_bytes()).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn removed_external_endpoints_are_gone() {
    let (app, _home) = common::app().await;
    let _hold = app.hold_making();
    let trip = beach(&app).await;
    let id = trip["id"].as_str().unwrap();
    for (method, uri, body) in [
        ("PUT", "/api/keys/claude".to_string(), json!({ "key": "x" })),
        ("PUT", "/api/keys/vercel".to_string(), json!({ "key": "x" })),
        (
            "PUT",
            format!("/api/trips/{id}/external"),
            json!({ "allowed": true, "approved": [] }),
        ),
        ("POST", format!("/api/trips/{id}/publish"), json!({})),
        ("POST", "/api/home/publish".to_string(), json!({})),
    ] {
        let (status, _) = send(&app, method, &uri, body.to_string().into_bytes()).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{method} {uri}");
    }
    let (status, _) = send(
        &app,
        "POST",
        &format!("/api/trips/{id}/captions"),
        br#"{"with":"claude"}"#.to_vec(),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test(flavor = "multi_thread")]
async fn older_trip_with_legacy_fields_still_opens() {
    let (app, home) = common::app().await;
    let trip = beach(&app).await;
    let id = trip["id"].as_str().unwrap();
    // Its site is being made, and that is noted in the same file.
    common::until("the site", || !app.making.working()).await;
    let file = home.path().join(format!("Trips/{id}/trip.json"));
    let mut saved: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    saved["external"] = json!({ "allowed": true, "approved": [1] });
    saved["published"] = json!({
        "at": "2026-07-15T10:00:00Z",
        "rev": saved["rev"],
        "project": "prj_old",
        "url": "https://old.vercel.app"
    });
    saved["days"][0]["photos"][0]["caption"] = json!("Boats at rest");
    saved["days"][0]["photos"][0]["caption_by"] = json!("claude");
    std::fs::write(&file, serde_json::to_vec_pretty(&saved).unwrap()).unwrap();

    let loaded = ask(&app, "GET", &format!("/api/trips/{id}"), None).await;
    assert_eq!(loaded["days"][0]["photos"][0]["caption"], "Boats at rest");
    assert_eq!(loaded["days"][0]["photos"][0]["caption_by"], Value::Null);
    let obj = loaded.as_object().unwrap();
    assert!(!obj.contains_key("external"));
    assert!(!obj.contains_key("published"));
}
