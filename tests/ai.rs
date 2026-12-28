//! Captions: from facts and from a model on this computer.

mod common;

use std::sync::{Arc, Mutex};

use axum::http::StatusCode;
use common::{ask, send};
use serde_json::{json, Value};
use wayleaf::ai::captions::Writer;
use wayleaf::ai::local::Local;
use wayleaf::app::App;
use wayleaf::jobs::Handle;

async fn beach(app: &App) -> Value {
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

fn photos(trip: &Value) -> Vec<Value> {
    trip["days"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|d| d["photos"].as_array().unwrap().clone())
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn facts_make_modest_captions() {
    let (app, _home) = common::app().await;
    let trip = beach(&app).await;
    let library = app.library().unwrap();
    let n = writer(&app, &trip).with_facts(&library).unwrap();
    assert!(n > 0);
    let after = app.trips.load(trip["id"].as_str().unwrap()).unwrap();
    let said: Vec<&str> = after
        .photos()
        .map(|p| p.caption.as_str())
        .filter(|c| !c.is_empty())
        .collect();
    assert!(said.iter().any(|c| c.starts_with("Chania ")), "{said:?}");
}

/// A stand-in for llama.cpp's server that remembers what it was asked.
async fn model() -> (Local, Arc<Mutex<Vec<Value>>>) {
    let asked: Arc<Mutex<Vec<Value>>> = Arc::default();
    let kept = asked.clone();
    let answer = move |axum::Json(body): axum::Json<Value>| {
        let kept = kept.clone();
        async move {
            let mut kept = kept.lock().unwrap();
            kept.push(body);
            // The first photo it is asked about gets tags, then a code.
            let text = match kept.len() {
                1 => "sea, sun, sand, boats",
                2 => ":[{",
                _ => "A photo of the old harbour.",
            };
            axum::Json(
                json!({ "choices": [{ "finish_reason": "stop", "message": { "content": text } }] }),
            )
        }
    };
    let translated = Arc::new(Mutex::new(0));
    let translate = move |axum::Json(body): axum::Json<Value>| {
        let translated = translated.clone();
        async move {
            assert!(body["prompt"]
                .as_str()
                .unwrap()
                .contains("The old harbour<end_of_turn>"));
            let mut n = translated.lock().unwrap();
            *n += 1;
            // The first one comes back as it was.
            let text = if *n == 1 {
                "The old harbour"
            } else {
                "הנמל הישן בבוקר."
            };
            axum::Json(json!({ "content": text, "stop_type": "word" }))
        }
    };
    let router = axum::Router::new()
        .route("/v1/chat/completions", axum::routing::post(answer))
        .route("/completion", axum::routing::post(translate));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await });
    (Local::at(&url, "k"), asked)
}

/// A simple stand-in model that always replies with clean captions and can
/// trigger a hook (such as stopping a job) on each request.
async fn scripted_model(
    caption_fn: impl Fn(usize) -> String + Send + Sync + 'static,
    translate_fn: impl Fn(usize, &str) -> String + Send + Sync + 'static,
) -> (Local, Arc<Mutex<usize>>, Arc<Mutex<usize>>) {
    let seen_ask = Arc::new(Mutex::new(0usize));
    let seen_tr = Arc::new(Mutex::new(0usize));
    let cap_fn = Arc::new(caption_fn);
    let tr_fn = Arc::new(translate_fn);
    let ask_count = seen_ask.clone();
    let answer = move |axum::Json(_body): axum::Json<Value>| {
        let ask_count = ask_count.clone();
        let cap_fn = cap_fn.clone();
        async move {
            let n = {
                let mut g = ask_count.lock().unwrap();
                *g += 1;
                *g
            };
            let text = cap_fn(n);
            axum::Json(
                json!({ "choices": [{ "finish_reason": "stop", "message": { "content": text } }] }),
            )
        }
    };
    let tr_count = seen_tr.clone();
    let translate = move |axum::Json(body): axum::Json<Value>| {
        let tr_count = tr_count.clone();
        let tr_fn = tr_fn.clone();
        async move {
            let n = {
                let mut g = tr_count.lock().unwrap();
                *g += 1;
                *g
            };
            let prompt = body["prompt"].as_str().unwrap_or("");
            let text = tr_fn(n, prompt);
            axum::Json(json!({ "content": text, "stop_type": "word" }))
        }
    };
    let router = axum::Router::new()
        .route("/v1/chat/completions", axum::routing::post(answer))
        .route("/completion", axum::routing::post(translate));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await });
    (Local::at(&url, "k"), seen_ask, seen_tr)
}

#[tokio::test(flavor = "multi_thread")]
async fn the_local_model_leaves_your_words_alone() {
    let (app, _home) = common::app().await;
    let trip = beach(&app).await;
    let id = trip["id"].as_str().unwrap();
    app.trips
        .change(id, None, |t| {
            let p = t.photos_mut().next().unwrap();
            p.caption = "Mine".into();
            p.caption_by = Some(wayleaf::trips::By::You);
            t.days[2].yours = true;
            t.days[2].text = "Also mine".into();
            Ok(())
        })
        .unwrap();
    let before = app.trips.load(id).unwrap();
    let (model, asked) = model().await;
    let total = photos(&trip).len();
    let n = writer(&app, &trip)
        .with_local(
            &app.library().unwrap(),
            async || Ok(model),
            async || panic!("English needs no translator"),
            &Handle::quiet(),
        )
        .await
        .unwrap();
    assert_eq!(n, total - 2);
    let after = app.trips.load(id).unwrap();
    let said: Vec<&str> = after.photos().map(|p| p.caption.as_str()).collect();
    assert_eq!(said[0], "Mine");
    assert!(said[2..].iter().all(|c| *c == "The old harbour"));
    // No caption came out of the model for that one: only what is known.
    assert_ne!(said[1], "The old harbour");
    assert!(!said[1].contains(['[', ',']), "{}", said[1]);
    let by = after.photos().nth(1).unwrap().caption_by;
    assert!(by != Some(wayleaf::trips::By::Local));
    // The days are left as the facts tell them.
    assert_eq!(after.days[0].text, before.days[0].text);
    assert_eq!(after.days[2].text, "Also mine");
    // One question per photo, and one more for the photo it got wrong.
    assert_eq!(asked.lock().unwrap().len(), total);
}

#[tokio::test(flavor = "multi_thread")]
async fn hebrew_goes_by_way_of_english() {
    let (app, _home) = common::app().await;
    let trip = beach(&app).await;
    let (pen, asked) = model().await;
    let (tongue, _) = model().await;
    let mut write = writer(&app, &trip);
    write.language = "Hebrew".into();
    let n = write
        .with_local(
            &app.library().unwrap(),
            async || Ok(pen),
            async || Ok(tongue),
            &Handle::quiet(),
        )
        .await
        .unwrap();
    // One photo the model couldn't caption, and one that wasn't translated.
    let total = photos(&trip).len();
    assert_eq!(n, total - 2);
    let after = app.trips.load(trip["id"].as_str().unwrap()).unwrap();
    let hebrew = after
        .photos()
        .filter(|p| p.caption == "הנמל הישן בבוקר")
        .count();
    assert_eq!(hebrew, n);
    // No English is left behind as if it were Hebrew.
    assert!(after.photos().all(|p| p.caption != "The old harbour"));
    let first = asked.lock().unwrap()[0].to_string();
    assert!(first.contains("caption in English"), "{first}");
}

#[tokio::test(flavor = "multi_thread")]
async fn stopping_halfway_keeps_hebrew_progress_across_both_phases() {
    use std::sync::atomic::Ordering;

    let (app, home) = common::app().await;
    let trip = beach(&app).await;
    let id = trip["id"].as_str().unwrap();
    let total = photos(&trip).len();
    assert!(total >= 4, "need at least 4 photos in beach sample");
    let library = app.library().unwrap();
    let drafts_file = home.path().join(format!("Trips/{id}/caption-drafts.json"));

    // Run 1: stop after 2 photos are captioned in English (Phase 1).
    let job1 = Handle::quiet();
    let cancel1 = job1.cancel.clone();
    let (pen1, asked1, _) = scripted_model(
        move |n| {
            if n == 2 {
                cancel1.store(true, Ordering::Relaxed);
            }
            format!("Quiet boats along the stone pier number {n}")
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
            async || panic!("translator must not wake when stopped in Phase 1"),
            &job1,
        )
        .await
        .unwrap_err();
    assert!(err.to_string().contains("Stopped"), "{err}");
    assert_eq!(*asked1.lock().unwrap(), 2);
    assert!(
        drafts_file.exists(),
        "finished English drafts must be kept on disk"
    );

    // Run 2: resume, finish Phase 1 without re-asking the first 2 photos,
    // then stop after 2 translations in Phase 2.
    let job2 = Handle::quiet();
    let cancel2 = job2.cancel.clone();
    let (pen2, asked2, _) = scripted_model(
        |n| format!("Warm stone street after rain number {n}"),
        |_, _| unreachable!(),
    )
    .await;
    let (tongue2, _, translated2) = scripted_model(
        |_| unreachable!(),
        move |n, _| {
            if n == 2 {
                cancel2.store(true, Ordering::Relaxed);
            }
            "סירות שקטות ליד הרציף בבוקר".into()
        },
    )
    .await;
    let err = write
        .with_local(&library, async || Ok(pen2), async || Ok(tongue2), &job2)
        .await
        .unwrap_err();
    assert!(err.to_string().contains("Stopped"), "{err}");
    // Only the remaining (total - 2) photos ran through the vision model.
    assert_eq!(*asked2.lock().unwrap(), total - 2);
    assert_eq!(*translated2.lock().unwrap(), 2);
    let mid = app.trips.load(id).unwrap();
    let translated_so_far = mid
        .photos()
        .filter(|p| p.caption == "סירות שקטות ליד הרציף בבוקר")
        .count();
    assert_eq!(translated_so_far, 2);
    assert!(
        drafts_file.exists(),
        "remaining English drafts stay on disk"
    );

    // Run 3: resume again — all remaining photos already have English drafts,
    // so the vision model does NOT even wake, and only the rest are translated.
    let (tongue3, _, translated3) = scripted_model(
        |_| unreachable!(),
        |_, _| "סמטאות אבן חמות לאחר הגשם".into(),
    )
    .await;
    let n = write
        .with_local(
            &library,
            async || panic!("vision model must not wake when all remaining drafts exist"),
            async || Ok(tongue3),
            &Handle::quiet(),
        )
        .await
        .unwrap();
    assert_eq!(n, total - 2);
    assert_eq!(*translated3.lock().unwrap(), total - 2);
    assert!(
        !drafts_file.exists(),
        "drafts file is cleaned up when finished"
    );
    let done = app.trips.load(id).unwrap();
    assert!(done
        .photos()
        .all(|p| !p.caption.is_empty() && p.caption_by == Some(wayleaf::trips::By::Local)));
}

#[tokio::test(flavor = "multi_thread")]
async fn second_run_skips_model_captions_unless_asked_and_single_photo_regenerates() {
    let (app, _home) = common::app().await;
    let trip = beach(&app).await;
    let id = trip["id"].as_str().unwrap();
    let library = app.library().unwrap();
    let all = photos(&trip);
    let yours_id = all[0]["id"].as_i64().unwrap();
    let target_id = all[1]["id"].as_i64().unwrap();
    let untouched_id = all[2]["id"].as_i64().unwrap();

    // Mark photo 0 as written by the person.
    app.trips
        .change(id, None, |t| {
            let p = t.photos_mut().find(|p| p.photo.id == yours_id).unwrap();
            p.caption = "My own line".into();
            p.caption_by = Some(wayleaf::trips::By::You);
            Ok(())
        })
        .unwrap();

    // First run captions all remaining photos.
    let (pen1, asked1, _) = scripted_model(
        |_| "Small boats beside the old quay".into(),
        |_, _| String::new(),
    )
    .await;
    let n = writer(&app, &trip)
        .with_local(
            &library,
            async || Ok(pen1),
            async || panic!("English needs no translator"),
            &Handle::quiet(),
        )
        .await
        .unwrap();
    assert_eq!(n, all.len() - 1);
    assert_eq!(*asked1.lock().unwrap(), all.len() - 1);

    // Second run with default settings skips every photo that already has a
    // model-written caption and does not even wake the model.
    let n2 = writer(&app, &trip)
        .with_local(
            &library,
            async || panic!("second run must skip already model-captioned photos"),
            async || panic!("English needs no translator"),
            &Handle::quiet(),
        )
        .await
        .unwrap();
    assert_eq!(n2, 0);

    // Regenerating one photo asks the model only for that photo and replaces
    // its caption without touching the others.
    let (pen_one, asked_one, _) = scripted_model(
        |_| "Blue shutters over a quiet lane".into(),
        |_, _| String::new(),
    )
    .await;
    let mut single = writer(&app, &trip);
    single.photo = Some(target_id);
    let n_one = single
        .with_local(
            &library,
            async || Ok(pen_one),
            async || panic!("English needs no translator"),
            &Handle::quiet(),
        )
        .await
        .unwrap();
    assert_eq!(n_one, 1);
    assert_eq!(*asked_one.lock().unwrap(), 1);
    let after_one = app.trips.load(id).unwrap();
    assert_eq!(after_one.photo(yours_id).unwrap().caption, "My own line");
    assert_eq!(
        after_one.photo(target_id).unwrap().caption,
        "Blue shutters over a quiet lane"
    );
    assert_eq!(
        after_one.photo(untouched_id).unwrap().caption,
        "Small boats beside the old quay"
    );

    // Explicitly asking to rewrite replaces every model-written caption while
    // still leaving the person's own caption alone.
    let (pen_all, asked_all, _) = scripted_model(
        |_| "Late sun across the harbour wall".into(),
        |_, _| String::new(),
    )
    .await;
    let mut rewrite = writer(&app, &trip);
    rewrite.rewrite = true;
    let n_all = rewrite
        .with_local(
            &library,
            async || Ok(pen_all),
            async || panic!("English needs no translator"),
            &Handle::quiet(),
        )
        .await
        .unwrap();
    assert_eq!(n_all, all.len() - 1);
    assert_eq!(*asked_all.lock().unwrap(), all.len() - 1);
    let after_all = app.trips.load(id).unwrap();
    assert_eq!(after_all.photo(yours_id).unwrap().caption, "My own line");
    assert_eq!(
        after_all.photo(target_id).unwrap().caption,
        "Late sun across the harbour wall"
    );
    assert_eq!(
        after_all.photo(untouched_id).unwrap().caption,
        "Late sun across the harbour wall"
    );

    // The HTTP endpoint refuses to overwrite a person's own caption on a single photo.
    let (status, _) = send(
        &app,
        "POST",
        &format!("/api/trips/{id}/captions"),
        serde_json::to_vec(&json!({ "with": "facts", "photo": yours_id })).unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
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
    assert!(s["models"]["pen"]["bytes"].as_u64().unwrap() > bytes + 7_000_000_000);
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
