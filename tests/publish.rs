//! Publishing, against a stand-in for Vercel on this computer. The real one
//! is never asked.

mod common;

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{get, post};
use axum::{Json, Router};
use common::{ask, send};
use serde_json::{json, Value};
use sha1::{Digest, Sha1};
use wayleaf::app::App;
use wayleaf::secrets::Secret;
use wayleaf::story::{self, From};

#[derive(Default)]
struct Stand {
    /// Someone else's project, which must stay as it is.
    projects: HashMap<String, String>,
    files: HashSet<String>,
    uploads: usize,
    deployments: Vec<Value>,
    polls: usize,
    refuse: Option<u16>,
    drop_one: bool,
}

type Shared = Arc<Mutex<Stand>>;
type Said = (StatusCode, Json<Value>);

fn ok(v: Value) -> Said {
    (StatusCode::OK, Json(v))
}

fn no(code: u16, name: &str, more: Value) -> Said {
    let mut error = json!({ "code": name, "message": "No." });
    if let (Some(e), Some(m)) = (error.as_object_mut(), more.as_object()) {
        e.extend(m.clone());
    }
    (
        StatusCode::from_u16(code).unwrap(),
        Json(json!({ "error": error })),
    )
}

fn allowed(headers: &HeaderMap, s: &Stand) -> Option<Said> {
    if headers.get("authorization").and_then(|h| h.to_str().ok()) != Some("Bearer good-token") {
        return Some(no(403, "forbidden", json!({})));
    }
    s.refuse.map(|code| no(code, "refused", json!({})))
}

async fn project(State(s): State<Shared>, Path(id): Path<String>, h: HeaderMap) -> Said {
    let s = s.lock().unwrap();
    if let Some(no) = allowed(&h, &s) {
        return no;
    }
    match s.projects.values().any(|p| *p == id) {
        true => ok(json!({ "id": id })),
        false => no(404, "not_found", json!({})),
    }
}

async fn delete(State(s): State<Shared>, Path(id): Path<String>, h: HeaderMap) -> Said {
    let mut s = s.lock().unwrap();
    if let Some(no) = allowed(&h, &s) {
        return no;
    }
    s.projects.retain(|_, p| *p != id);
    ok(json!({}))
}

async fn create(State(s): State<Shared>, h: HeaderMap, Json(body): Json<Value>) -> Said {
    let mut s = s.lock().unwrap();
    if let Some(no) = allowed(&h, &s) {
        return no;
    }
    let name = body["name"].as_str().unwrap().to_string();
    if s.projects.contains_key(&name) {
        return no(409, "conflict", json!({}));
    }
    let id = format!("prj_{}", s.projects.len());
    s.projects.insert(name, id.clone());
    ok(json!({ "id": id }))
}

async fn upload(State(s): State<Shared>, h: HeaderMap, body: Bytes) -> Said {
    let mut s = s.lock().unwrap();
    if let Some(no) = allowed(&h, &s) {
        return no;
    }
    if std::mem::take(&mut s.drop_one) {
        return no(503, "busy", json!({}));
    }
    let sha: String = Sha1::digest(&body)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    assert_eq!(h["x-vercel-digest"], sha.as_str());
    s.uploads += 1;
    s.files.insert(sha);
    ok(json!({}))
}

fn state(s: &Stand, n: usize, ready: bool) -> Value {
    let project = &s.deployments[n]["project"];
    let name = s
        .projects
        .iter()
        .find(|(_, id)| *project == id.as_str())
        .unwrap()
        .0;
    json!({
        "id": format!("dpl_{n}"),
        "readyState": if ready { "READY" } else { "BUILDING" },
        "alias": if ready { json!([format!("{name}.vercel.app")]) } else { json!([]) },
    })
}

async fn deploy(State(s): State<Shared>, h: HeaderMap, Json(body): Json<Value>) -> Said {
    let mut s = s.lock().unwrap();
    if let Some(no) = allowed(&h, &s) {
        return no;
    }
    assert_eq!(body["target"], "production");
    let missing: Vec<&str> = body["files"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|f| f["sha"].as_str())
        .filter(|sha| !s.files.contains(*sha))
        .collect();
    if !missing.is_empty() {
        return no(400, "missing_files", json!({ "missing": missing }));
    }
    s.deployments.push(body);
    let n = s.deployments.len() - 1;
    ok(state(&s, n, false))
}

async fn look(State(s): State<Shared>, Path(id): Path<String>, h: HeaderMap) -> Said {
    let mut s = s.lock().unwrap();
    if let Some(no) = allowed(&h, &s) {
        return no;
    }
    s.polls += 1;
    let n = id.trim_start_matches("dpl_").parse().unwrap();
    ok(state(&s, n, true))
}

async fn finish(app: &App, job: &Value) -> Value {
    let id = job["id"].as_u64().unwrap();
    for _ in 0..900 {
        let job = serde_json::to_value(app.jobs.get(id).unwrap()).unwrap();
        if job["state"] != "running" {
            return job;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    panic!("it never ended");
}

fn sent(d: &Value) -> Vec<String> {
    let files = d["files"].as_array().unwrap().iter();
    files
        .map(|f| f["file"].as_str().unwrap().to_string())
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn publish_change_publish_again_and_take_down() {
    let stand: Shared = Arc::default();
    let api = Router::new()
        .route("/v9/projects/{id}", get(project).delete(delete))
        .route("/v11/projects", post(create))
        .route("/v2/files", post(upload))
        .route("/v13/deployments", post(deploy))
        .route("/v13/deployments/{id}", get(look))
        .layer(axum::extract::DefaultBodyLimit::disable())
        .with_state(stand.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    std::env::set_var(
        "WAYLEAF_VERCEL_API",
        format!("http://{}", listener.local_addr().unwrap()),
    );
    tokio::spawn(async move { axum::serve(listener, api).await.unwrap() });

    let (app, _home) = common::app().await;
    let library = app.library().unwrap();
    let days = From::Dates("2026-07-11".parse().unwrap(), "2026-07-12".parse().unwrap());
    let trip = app.trips.add(story::make(&library, days).unwrap()).unwrap();
    app.trips
        .change(&trip.id, None, |t| {
            t.title = "Crete".into();
            Ok(())
        })
        .unwrap();
    let uri = format!("/api/trips/{}/publish", trip.id);

    // No token, no job. A wrong one says what to do.
    let (status, said) = send(&app, "POST", &uri, vec![]).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(said["error"].as_str().unwrap().contains("Settings"));
    app.secrets.set(Secret::Vercel, "bad-token").unwrap();
    let job = finish(&app, &ask(&app, "POST", &uri, None).await).await;
    assert_eq!(job["state"], "failed");
    assert!(job["error"].as_str().unwrap().contains("token"), "{job}");
    assert!(app.trips.load(&trip.id).unwrap().published.is_none());
    assert_eq!(stand.lock().unwrap().uploads, 0);

    // The person has a project called "crete" already: it isn't touched.
    app.secrets.set(Secret::Vercel, "good-token").unwrap();
    {
        let mut s = stand.lock().unwrap();
        s.projects.insert("crete".into(), "prj_theirs".into());
        s.drop_one = true;
    }
    let job = finish(&app, &ask(&app, "POST", &uri, None).await).await;
    assert_eq!(job["state"], "done", "{job}");
    assert_eq!(job["result"]["url"], "https://crete-2.vercel.app");
    let now = app.trips.load(&trip.id).unwrap();
    let published = now.published.clone().unwrap();
    assert_eq!(published.rev, now.rev);
    let first = {
        let s = stand.lock().unwrap();
        assert!(s.deployments.iter().all(|d| d["project"] != "prj_theirs"));
        // Twice, since the page names its own address.
        assert_eq!(s.deployments.len(), 2);
        let files = sent(&s.deployments[1]);
        assert!(files.contains(&"index.html".into()) && files.contains(&"vercel.json".into()));
        assert!(files.iter().all(|f| f.starts_with("img/")
            || f.starts_with("assets/")
            || ["index.html", "vercel.json", "icon.svg"].contains(&f.as_str())));
        s.uploads
    };
    let html = std::fs::read_to_string(
        wayleaf::site::folder(&app.paths.trips, &trip.id).join("index.html"),
    )
    .unwrap();
    assert!(html.contains("crete-2.vercel.app") && html.contains("og:image"));

    // A new title sends the page again and no photos, to the same place.
    app.trips
        .change(&trip.id, None, |t| {
            t.title = "Crete again".into();
            Ok(())
        })
        .unwrap();
    let job = finish(&app, &ask(&app, "POST", &uri, None).await).await;
    assert_eq!(job["result"]["url"], "https://crete-2.vercel.app", "{job}");
    {
        let s = stand.lock().unwrap();
        assert_eq!((s.deployments.len(), s.uploads), (3, first + 1));
    }

    // The home site, then the trip down: the home site forgets it.
    let job = finish(&app, &ask(&app, "POST", "/api/home/publish", None).await).await;
    assert_eq!(
        job["result"]["url"], "https://our-trips.vercel.app",
        "{job}"
    );
    let home = || {
        let dir = wayleaf::site::Home::Published.folder(&app.paths.trips);
        std::fs::read_to_string(dir.join("index.html")).unwrap()
    };
    assert!(home().contains("crete-2.vercel.app"));
    let job = finish(&app, &ask(&app, "DELETE", &uri, None).await).await;
    assert_eq!(job["state"], "done", "{job}");
    assert!(!home().contains("crete-2"));
    assert!(app.trips.load(&trip.id).unwrap().published.is_none());
    let s = stand.lock().unwrap();
    assert!(!s.projects.contains_key("crete-2") && s.projects.contains_key("crete"));
}
