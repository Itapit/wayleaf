//! The real models, downloaded and run. Left out of the usual tests for
//! their size: `cargo test --test real_models -- --ignored --nocapture`.

mod common;

use wayleaf::ai::captions::Writer;
use wayleaf::ai::{self, local, local::Local};
use wayleaf::jobs::Handle;

/// 790 MB, into Smriti's own folder for them.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "downloads 790 MB"]
async fn the_visual_model_knows_a_beach() {
    ai::install_eye(&Handle::quiet()).await.unwrap();
    let library = common::scanned().await;
    let look = library.clone();
    tokio::task::spawn_blocking(move || look.look(&Handle::quiet()))
        .await
        .unwrap()
        .unwrap();
    let trips = library.journeys();
    assert!(!trips.is_empty());
    for trip in &trips {
        let seen = library.seen(&trip.photo_ids);
        let mut scenes = std::collections::BTreeMap::<String, usize>::new();
        for s in seen.values().filter_map(|s| s.scene.clone()) {
            *scenes.entry(s).or_default() += 1;
        }
        println!(
            "{} of {} photos: {scenes:?}",
            seen.len(),
            trip.photo_ids.len()
        );
        assert!(!seen.is_empty());
    }
}

/// 1.6 GB, into a folder that is gone afterwards.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "downloads 1.6 GB"]
async fn the_caption_model_writes_captions() {
    let (app, _home) = common::app().await;
    let job = Handle::quiet();
    local::install(&app.paths, &job).await.unwrap();
    assert!(local::ready(&app.paths));
    let model = Local::start(&app.paths, &job).await.unwrap();
    let trip = common::ask(
        &app,
        "POST",
        "/api/trips",
        Some(serde_json::json!({ "start": "2026-07-11", "end": "2026-07-12" })),
    )
    .await;
    let id = trip["id"].as_str().unwrap().to_string();
    for language in ["English", "Hebrew"] {
        let writer = Writer {
            app: app.clone(),
            trip: id.clone(),
            language: language.into(),
        };
        let began = std::time::Instant::now();
        let n = writer
            .with_local(&app.library().unwrap(), &model, &job)
            .await
            .unwrap();
        let trip = app.trips.load(&id).unwrap();
        println!("{n} captions in {:?}", began.elapsed());
        for day in &trip.days {
            println!("{}: {}", day.title, day.text);
            for p in &day.photos {
                println!("  {}", p.caption);
            }
        }
        assert!(trip.photos().count() > 0, "a trip without photos");
        // Its own words for most, in the language asked for.
        assert!(n * 3 >= trip.photos().count() * 2, "{n}");
        assert!(trip.photos().all(|p| !p.caption.is_empty()));
    }
}
