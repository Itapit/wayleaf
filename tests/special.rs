//! What made a trip special: found, told, and never written over the person.

use std::sync::{Arc, Mutex};

use crate::common;
use serde_json::{json, Value};
use wayleaf::ai::local::Local;
use wayleaf::ai::special::Finder;
use wayleaf::app::App;
use wayleaf::jobs::Handle;
use wayleaf::story::special::Special;
use wayleaf::story::{self, From};
use wayleaf::trips::{By, Trip};

const HEADLINES: [&str; 5] = [
    "Nobody left the water",
    "One umbrella for everyone",
    "Shells in every pocket",
    "The boat that waited",
    "A very slow lunch",
];

/// Plays the model. It sees a cat in three photos of four, and remembers what
/// it was asked.
async fn model(story: bool) -> (Local, Arc<Mutex<Vec<String>>>) {
    let asked: Arc<Mutex<Vec<String>>> = Arc::default();
    let kept = asked.clone();
    let answer = move |axum::Json(body): axum::Json<Value>| {
        let kept = kept.clone();
        async move {
            let content = &body["messages"][0]["content"];
            let words = match content.as_array() {
                Some(parts) => parts.iter().find_map(|c| c["text"].as_str()).unwrap(),
                None => content.as_str().unwrap(),
            };
            let mut asked = kept.lock().unwrap();
            asked.push(words.to_string());
            let times = |what: &str| asked.iter().filter(|a| a.contains(what)).count();
            let text = if words.starts_with("Name up to 6 things") {
                if times("Name up to 6 things") % 4 == 0 {
                    "umbrella, sand".into()
                } else {
                    "Small cats, sand, sky".into()
                }
            } else if words.starts_with("In one short sentence") {
                "The cat looks at the sea.".to_string()
            } else if words.contains("story or background") {
                if story { "Story." } else { "background" }.into()
            } else if words.contains("Whose story") {
                "1".into()
            } else if words.contains("after the cover") {
                "The goats had other plans\nThis was the cats' island all along".into()
            } else if words.contains("For each portrait") {
                let n = words.matches("\nPortrait ").count();
                let titles = [
                    "On patrol",
                    "Out of office",
                    "Lifeguard",
                    "Head of security",
                ];
                (0..n)
                    .map(|i| format!("{0}a. {1}\n{0}b. Number {0} here\n", i + 1, titles[i % 4]))
                    .collect()
            } else if words.contains("headline of that day") {
                let n = times("headline of that day");
                format!("Four ice creams before noon\n{}", HEADLINES[n % 5])
            } else if words.contains("Translate") || words.contains("translat") {
                let last = words.trim().lines().last().unwrap();
                if last.contains("cats") && last.split_whitespace().count() == 1 {
                    "חתולים".into()
                } else {
                    format!("שורה יפה מספר {}", asked.len())
                }
            } else {
                "1".into()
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

async fn beach(app: &App) -> Trip {
    let days = From::Dates("2026-07-11".parse().unwrap(), "2026-07-14".parse().unwrap());
    let library = app.library().unwrap();
    app.trips.add(story::make(&library, days).unwrap()).unwrap()
}

async fn find(
    app: &App,
    trip: &Trip,
    language: &str,
    again: bool,
    pen: Local,
    tongue: Option<Local>,
) {
    let finder = Finder {
        app: app.clone(),
        trip: trip.id.clone(),
        language: language.into(),
        again,
    };
    finder
        .with_local(
            async || Ok(pen),
            async || Ok(tongue.expect("this needs no translator")),
            &Handle::quiet(),
        )
        .await
        .unwrap();
}

fn special(app: &App, trip: &Trip) -> Special {
    Special::load(&app.paths.trips.join(&trip.id))
}

#[tokio::test(flavor = "multi_thread")]
async fn a_joke_is_found_and_told() {
    let (app, _home) = common::app().await;
    let trip = beach(&app).await;
    app.trips
        .change(&trip.id, None, |t| {
            (t.days[1].title, t.days[1].yours) = ("Mum's birthday".into(), true);
            for p in &mut t.days[0].photos {
                (p.caption, p.caption_by) = ("Mine".into(), Some(By::You));
            }
            Ok(())
        })
        .unwrap();
    let (pen, asked) = model(true).await;
    find(&app, &trip, "English", false, pen, None).await;
    let told = app.trips.load(&trip.id).unwrap();
    let found = special(&app, &trip);
    assert_eq!(found.joke.unwrap().many, "cats");
    assert_eq!(
        told.twist.as_deref(),
        Some("This was the cats' island all along")
    );
    // The person's words stay, and the model's own examples never get in.
    assert_eq!(told.days[1].title, "Mum's birthday");
    assert!(told.days[0].photos.iter().all(|p| p.caption == "Mine"));
    for day in [0, 2, 3].map(|i| &told.days[i]) {
        assert!(
            day.headline && HEADLINES.contains(&day.title.as_str()),
            "{}",
            day.title
        );
    }
    let titles: Vec<&str> = told.days[1..]
        .iter()
        .flat_map(|d| &d.photos)
        .map(|p| p.caption.as_str())
        .filter(|c| !c.is_empty())
        .collect();
    assert!(
        titles.len() > 3 && !titles.contains(&"Head of security"),
        "{titles:?}"
    );
    let mut once = titles.clone();
    once.sort_unstable();
    once.dedup();
    assert_eq!(once.len(), titles.len());

    // Nothing changed, so nothing is asked again; and places that get other
    // names leave the headlines.
    let before = asked.lock().unwrap().len();
    let (pen, again) = model(true).await;
    find(&app, &trip, "English", false, pen, None).await;
    assert_eq!(again.lock().unwrap().len(), 0);
    assert!(before > trip.stills().count());
    let library = app.library().unwrap();
    let mut told = app.trips.load(&trip.id).unwrap();
    let title = told.days[0].title.clone();
    story::tell(&library, &mut told, &[]).unwrap();
    assert_eq!(told.days[0].title, title);

    // Asked to write again: the line changes only while it is Wayleaf's.
    app.trips
        .change(&trip.id, None, |t| {
            t.twist = Some(String::new());
            Ok(())
        })
        .unwrap();
    let (pen, asked) = model(true).await;
    find(&app, &trip, "English", true, pen, None).await;
    let after = app.trips.load(&trip.id).unwrap();
    assert_eq!(after.twist.as_deref(), Some(""));
    // What is in the photos is known already.
    let looks = asked.lock().unwrap();
    assert!(!looks.iter().any(|a| a.starts_with("Name up to 6")));
}

#[tokio::test(flavor = "multi_thread")]
async fn what_is_only_background_is_no_joke() {
    let (app, _home) = common::app().await;
    let trip = beach(&app).await;
    let (pen, _) = model(false).await;
    find(&app, &trip, "English", false, pen, None).await;
    let told = app.trips.load(&trip.id).unwrap();
    assert!(special(&app, &trip).joke.is_none() && told.twist.is_none());
    assert!(told.days.iter().all(|d| d.headline));
}

#[tokio::test(flavor = "multi_thread")]
async fn hebrew_headings_come_by_way_of_english() {
    let (app, _home) = common::app().await;
    let trip = beach(&app).await;
    let ((pen, _), (tongue, _)) = (model(true).await, model(true).await);
    find(&app, &trip, "Hebrew", false, pen, Some(tongue)).await;
    let told = app.trips.load(&trip.id).unwrap();
    let found = special(&app, &trip);
    assert!(found.english.is_empty());
    let hebrew = |t: &str| t.contains("שורה יפה");
    assert!(hebrew(told.twist.as_deref().unwrap()));
    assert!(told.days.iter().all(|d| d.headline && hebrew(&d.title)));
    assert_eq!(found.joke.unwrap().many, "חתולים");
}
