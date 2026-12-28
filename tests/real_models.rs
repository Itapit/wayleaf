//! The real models, downloaded and run. Left out of the usual tests for
//! their size: `cargo test --test real_models -- --ignored --nocapture`.

use crate::common;
use wayleaf::ai;
use wayleaf::ai::captions::Writer;
use wayleaf::ai::local::{self, Local, Size};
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

    // Again, stopped on the way and carried on: the same is seen in them.
    let ids: Vec<i64> = trips.iter().flat_map(|t| t.photo_ids.clone()).collect();
    let before = library.seen(&ids);
    let job = Handle::quiet();
    let (look, watch) = (library.clone(), job.clone());
    let stopping = tokio::task::spawn_blocking(move || look.look_again(&watch));
    tokio::time::sleep(std::time::Duration::from_secs(3)).await;
    job.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
    println!("stopped: {}", stopping.await.unwrap().is_err());
    assert_eq!(library.seen(&ids), before, "nothing is lost by a stop");
    let look = library.clone();
    let started = std::time::Instant::now();
    let n = tokio::task::spawn_blocking(move || look.look_again(&Handle::quiet()))
        .await
        .unwrap()
        .unwrap();
    println!(
        "looked at the rest of {n} photos in {:?}",
        started.elapsed()
    );
    assert_eq!(library.seen(&ids), before);
    assert!(library.steps().iter().all(|s| !s.outdated && !s.unfinished));
}

/// 9 GB, into a folder that is gone afterwards. `WAYLEAF_SIZE` takes medium
/// or large instead of small, for a computer that has room for it.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "downloads 9 GB"]
async fn the_caption_model_writes_captions() {
    let (app, _home) = common::app().await;
    let job = Handle::quiet();
    let size = match std::env::var("WAYLEAF_SIZE").as_deref() {
        Ok("medium") => Size::Medium,
        Ok("large") => Size::Large,
        _ => Size::Small,
    };
    let computer = local::Computer::here(&app.paths);
    local::install(&app.paths, &computer, size, "Hebrew", &job)
        .await
        .unwrap();
    assert!(local::ready(&app.paths, size, "Hebrew"));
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
            photo: None,
            rewrite: true,
        };
        let (pen, used) = local::wake(&app.paths, Some(size), language, &job)
            .await
            .unwrap();
        assert_eq!(used, size);
        let began = std::time::Instant::now();
        let n = writer
            .with_local(
                &app.library().unwrap(),
                async || Ok(pen),
                async || Local::tongue(&app.paths, used, &job).await,
                &job,
            )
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
        // A few of its own, and nothing under the others.
        let written = trip.photos().filter(|p| !p.caption.is_empty()).count();
        assert!(n > 0 && n == written, "{n} of {written}");
        for day in &trip.days {
            let n = day.photos.iter().filter(|p| !p.caption.is_empty()).count();
            assert!(n <= 3, "{n} on {}", day.date);
        }
    }
}
