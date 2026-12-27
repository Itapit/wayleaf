//! Captions: from facts, from a model on this computer, and from Claude,
//! which must never see more than it was given leave to.

mod common;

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
            model,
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
            pen,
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
