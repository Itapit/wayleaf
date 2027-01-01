//! Making sites, and looking at them before anyone else can.

use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;

use super::Answer;
use crate::app::App;
use crate::jobs::Job;
use crate::making::Status;
use crate::server::content_type;
use crate::site;

pub fn routes() -> Router<App> {
    Router::new()
        .route("/making/stop", post(stop_making))
        .route("/trips/{id}/site", post(build))
        .route("/home", get(home_state))
        .route("/home/preview", post(home))
}

async fn build(State(app): State<App>, Path(id): Path<String>) -> Answer<Json<Job>> {
    app.need_library()?;
    app.trips.load(&id)?;
    Ok(Json(site::start(&app, &id)))
}

#[derive(Deserialize)]
struct Stop {
    /// Also the trips that wait.
    #[serde(default)]
    all: bool,
}

async fn stop_making(State(app): State<App>, Json(stop): Json<Stop>) -> Json<Status> {
    app.stop_making(stop.all);
    Json(app.making.status())
}

/// The home site with every trip that has a site, for looking at here.
async fn home(State(app): State<App>) -> Answer<Json<Job>> {
    let own = app.clone();
    Ok(Json(app.jobs.start("home", None, move |_| async move {
        let built = tokio::task::spawn_blocking(move || {
            let title = own.settings().home_title;
            site::build_home(&own.paths.trips, &own.own_trips(), &title)
        })
        .await??;
        Ok(Some(serde_json::to_value(built)?))
    })))
}

async fn home_state(State(app): State<App>) -> Answer<Json<serde_json::Value>> {
    let out = super::blocking(move || {
        let trips = app.own_trips();
        Ok(serde_json::json!({
            "title": app.settings().home_title,
            "sites": trips.iter().filter(|t| t.built.is_some()).count(),
        }))
    })
    .await?;
    Ok(Json(out))
}

/// Files of a site, and of nothing else in the trips' folder.
pub async fn file(
    State(app): State<App>,
    Path(path): Path<String>,
    headers: HeaderMap,
) -> Response {
    let parts: Vec<&str> = path.split('/').collect();
    let plain = parts
        .iter()
        .all(|p| !p.is_empty() && *p != "." && *p != ".." && !p.contains(['\\', ':', '\0']));
    let of_a_site = match parts.as_slice() {
        [".home", "preview", _, ..] => true,
        [id, "site", _, ..] => app.trips.folder(id).is_ok(),
        _ => false,
    };
    if !plain || !of_a_site {
        return StatusCode::NOT_FOUND.into_response();
    }
    let at = app.paths.trips.join(&path);
    if path.ends_with(".mp4") {
        let film = super::videos::in_parts(&at, &headers, "no-cache").await;
        return film.unwrap_or_else(|_| StatusCode::NOT_FOUND.into_response());
    }
    match tokio::fs::read(at).await {
        Ok(bytes) => (
            [
                (header::CONTENT_TYPE, content_type(&path)),
                (header::CACHE_CONTROL, "no-cache"),
            ],
            Body::from(bytes),
        )
            .into_response(),
        Err(_) => StatusCode::NOT_FOUND.into_response(),
    }
}
