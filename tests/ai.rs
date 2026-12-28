//! Captions: from facts, from a model on this computer, and from Claude,
//! which must never see more than it was given leave to.

mod common;

use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

use anthropic::transport::mock::MockHttpClient;
use axum::http::StatusCode;
use common::{ask, send};
use serde_json::{json, Value};
use wayleaf::ai::captions::Writer;
use wayleaf::ai::claude::Claude;
use wayleaf::ai::local::Local;
use wayleaf::app::App;
use wayleaf::jobs::Handle;
use wayleaf::secrets::Secret;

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

fn reply(captions: usize) -> Value {
    let words = json!({ "captions": vec!["Boats at rest"; captions], "story": "The day began by the water." });
    json!({
        "id": "msg_1", "type": "message", "role": "assistant", "model": "claude-opus-5-6",
        "content": [{ "type": "text", "text": words.to_string() }],
        "stop_reason": "end_turn", "stop_sequence": null,
        "usage": { "input_tokens": 1, "output_tokens": 1 }
    })
}

#[tokio::test(flavor = "multi_thread")]
async fn claude_sees_only_approved_photos() {
    let (app, home) = common::app().await;
    app.claude_on.store(true, Ordering::Relaxed);
    let trip = beach(&app).await;
    let id = trip["id"].as_str().unwrap();
    let library = app.library().unwrap();
    let write = writer(&app, &trip);
    let mock = MockHttpClient::new();
    let claude = Claude::over(mock.clone(), "claude-opus-5-6").unwrap();

    // Off by default: nothing is sent, whichever way it is asked.
    assert_eq!(
        trip["external"],
        json!({ "allowed": false, "approved": [] })
    );
    assert!(write
        .with_claude(&library, &claude, &Handle::quiet())
        .await
        .is_err());
    let (status, _) = send(
        &app,
        "POST",
        &format!("/api/trips/{id}/captions"),
        br#"{"with":"claude"}"#.to_vec(),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    // Photos approved while it is off don't count either.
    app.trips
        .change(id, None, |t| {
            t.external.approved = t.photos().map(|p| p.photo.id).collect();
            Ok(())
        })
        .unwrap();
    assert!(write
        .with_claude(&library, &claude, &Handle::quiet())
        .await
        .is_err());
    assert_eq!(mock.requests().len(), 0);

    // On, with two photos approved, and one that isn't the trip's.
    let all = photos(&trip);
    let yes = [all[0]["id"].clone(), all[1]["id"].clone()];
    let leave = json!({ "allowed": true, "approved": [yes[0], yes[1], 987654] });
    let saved = ask(
        &app,
        "PUT",
        &format!("/api/trips/{id}/external"),
        Some(leave),
    )
    .await;
    assert_eq!(saved["external"]["approved"].as_array().unwrap().len(), 2);
    mock.push_json(200, reply(2).to_string());
    assert_eq!(
        write
            .with_claude(&library, &claude, &Handle::quiet())
            .await
            .unwrap(),
        2
    );

    let requests = mock.requests();
    assert_eq!(requests.len(), 1);
    let sent: Value = serde_json::from_slice(&requests[0].body).unwrap();
    let content = sent["messages"][0]["content"].as_array().unwrap();
    let pictures: Vec<&Value> = content.iter().filter(|c| c["type"] == "image").collect();
    assert_eq!(pictures.len(), 2);
    assert_eq!(sent["output_config"]["effort"], "low");
    // Only the picture: no place, camera or time inside, and no file names.
    for picture in pictures {
        use base64::Engine;
        let jpeg = base64::engine::general_purpose::STANDARD
            .decode(picture["source"]["data"].as_str().unwrap())
            .unwrap();
        assert!(!jpeg.windows(4).any(|w| w == b"Exif"));
        assert!(image::load_from_memory(&jpeg).unwrap().width() <= 860);
    }
    let text = sent.to_string();
    assert!(
        !text.contains("IMG_") && !text.contains("35.5"),
        "file names and coordinates stay here"
    );

    let after = app.trips.load(id).unwrap();
    let written = after
        .photos()
        .filter(|p| p.caption == "Boats at rest")
        .count();
    assert_eq!(written, 2);
    let log = std::fs::read_to_string(home.path().join(format!("Trips/{id}/sent-to-claude.txt")))
        .unwrap();
    assert_eq!(log.lines().count(), 2);

    // Second run without rewrite skips photos Claude already captioned.
    assert_eq!(
        write
            .with_claude(&library, &claude, &Handle::quiet())
            .await
            .unwrap(),
        0
    );
    assert_eq!(mock.requests().len(), 1);

    // Single-photo regeneration refuses an unapproved photo and works for an approved one.
    let unapproved_id = all[2]["id"].as_i64().unwrap();
    let mut bad_one = writer(&app, &trip);
    bad_one.photo = Some(unapproved_id);
    assert!(bad_one
        .with_claude(&library, &claude, &Handle::quiet())
        .await
        .is_err());
    assert_eq!(mock.requests().len(), 1);

    let approved_id = all[0]["id"].as_i64().unwrap();
    let mut good_one = writer(&app, &trip);
    good_one.photo = Some(approved_id);
    let fresh = json!({
        "id": "msg_2", "type": "message", "role": "assistant", "model": "claude-opus-5-6",
        "content": [{ "type": "text", "text": json!({ "captions": ["Quiet water before dusk"], "story": "Should not touch day." }).to_string() }],
        "stop_reason": "end_turn", "stop_sequence": null,
        "usage": { "input_tokens": 1, "output_tokens": 1 }
    });
    mock.push_json(200, fresh.to_string());
    assert_eq!(
        good_one
            .with_claude(&library, &claude, &Handle::quiet())
            .await
            .unwrap(),
        1
    );
    assert_eq!(mock.requests().len(), 2);
    let after_one = app.trips.load(id).unwrap();
    assert_eq!(
        after_one.photo(approved_id).unwrap().caption,
        "Quiet water before dusk"
    );
    assert_eq!(
        after_one
            .photo(all[1]["id"].as_i64().unwrap())
            .unwrap()
            .caption,
        "Boats at rest"
    );

    // Switching it off takes the approvals back.
    let off = ask(
        &app,
        "PUT",
        &format!("/api/trips/{id}/external"),
        Some(json!({ "allowed": false, "approved": yes })),
    )
    .await;
    assert_eq!(off["external"]["approved"], json!([]));
}

/// Put away, Claude gets nothing, even with a key and a trip that allowed it.
#[tokio::test(flavor = "multi_thread")]
async fn claude_put_away_sends_nothing() {
    let (app, home) = common::app().await;
    let trip = beach(&app).await;
    let id = trip["id"].as_str().unwrap();
    app.secrets.set(Secret::Claude, "sk-old").unwrap();
    app.trips
        .change(id, None, |t| {
            t.external.allowed = true;
            t.external.approved = t.photos().map(|p| p.photo.id).collect();
            Ok(())
        })
        .unwrap();
    assert!(!app.claude_on());
    assert!(app.claude().is_err());

    let one = photos(&trip)[0]["id"].clone();
    for (method, uri, body) in [
        (
            "POST",
            format!("/api/trips/{id}/captions"),
            json!({ "with": "claude" }),
        ),
        (
            "POST",
            format!("/api/trips/{id}/captions"),
            json!({ "with": "claude", "photo": one }),
        ),
        (
            "PUT",
            format!("/api/trips/{id}/external"),
            json!({ "allowed": true, "approved": [one] }),
        ),
        (
            "PUT",
            "/api/keys/claude".to_string(),
            json!({ "key": "sk-new" }),
        ),
    ] {
        let (status, said) = send(&app, method, &uri, body.to_string().into_bytes()).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{method} {uri}");
        assert!(!said.to_string().contains("Claude"));
    }
    assert!(!app.jobs.running("captions"));
    assert!(!home
        .path()
        .join(format!("Trips/{id}/sent-to-claude.txt"))
        .exists());
    let settings = ask(&app, "GET", "/api/settings", None).await;
    assert_eq!(settings["claude_on"], false);
    assert_eq!(settings["claude"], false);

    // An old key can still be taken off this computer.
    ask(&app, "DELETE", "/api/keys/claude", None).await;
    assert!(app.secrets.get(Secret::Claude).is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn claudes_troubles_are_said_plainly() {
    let mock = MockHttpClient::new();
    let claude = Claude::over(mock.clone(), "claude-opus-5-6").unwrap();
    let write = || claude.write("rules", "day", &[]);
    mock.push_json(
        401,
        json!({ "type": "error", "error": { "type": "authentication_error", "message": "x" } })
            .to_string(),
    );
    assert!(write()
        .await
        .unwrap_err()
        .to_string()
        .contains("refused the key"));
    let mut refused = reply(0);
    refused["stop_reason"] = json!("refusal");
    mock.push_json(200, refused.to_string());
    assert!(write()
        .await
        .unwrap_err()
        .to_string()
        .contains("didn't caption"));
    mock.push_json(200, reply(3).to_string());
    assert!(write()
        .await
        .unwrap_err()
        .to_string()
        .contains("didn't match"));
}

#[tokio::test(flavor = "multi_thread")]
async fn keys_are_never_given_back_or_written_down() {
    let (app, home) = common::app().await;
    app.claude_on.store(true, Ordering::Relaxed);
    ask(
        &app,
        "PUT",
        "/api/keys/claude",
        Some(json!({ "key": "sk-secret-1" })),
    )
    .await;
    let settings = ask(
        &app,
        "PUT",
        "/api/settings",
        Some(json!({ "language": "Hebrew", "site_budget_mb": 1 })),
    )
    .await;
    assert_eq!(settings["claude"], true);
    assert_eq!(settings["vercel"], false);
    assert_eq!(settings["language"], "Hebrew");
    assert_eq!(settings["site_budget_mb"], 5);
    assert!(!settings.to_string().contains("sk-secret"));
    for entry in walkdir::WalkDir::new(home.path())
        .into_iter()
        .flatten()
        .filter(|e| e.file_type().is_file())
    {
        assert!(
            !String::from_utf8_lossy(&std::fs::read(entry.path()).unwrap()).contains("sk-secret")
        );
    }
    let (status, _) = send(
        &app,
        "PUT",
        "/api/keys/claude",
        br#"{"key":"two words"}"#.to_vec(),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    ask(&app, "DELETE", "/api/keys/claude", None).await;
    assert_eq!(
        ask(&app, "GET", "/api/settings", None).await["claude"],
        false
    );
}
