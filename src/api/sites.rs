//! Making sites, and looking at them before anyone else can.

use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};

use super::Answer;
use crate::app::App;
use crate::jobs::{Event, Job};
use crate::publish;
use crate::server::content_type;
use crate::site::{self, Home};

pub fn routes() -> Router<App> {
    Router::new()
        .route("/trips/{id}/site", post(build))
        .route("/trips/{id}/publish", post(publish).delete(take_down))
        .route("/home", get(home_state))
        .route("/home/preview", post(home))
        .route("/home/publish", post(publish_home))
}

async fn build(State(app): State<App>, Path(id): Path<String>) -> Answer<Json<Job>> {
    app.need_library()?;
    app.trips.load(&id)?;
    let own = app.clone();
    Ok(Json(app.jobs.start(
        "build",
        Some(id.clone()),
        move |job| async move {
            let trip = tokio::task::spawn_blocking({
                let (own, id) = (own.clone(), id.clone());
                move || site::build_and_note(&own, &id, &job)
            })
            .await??;
            own.jobs.send(Event::Trip { id });
            Ok(Some(serde_json::to_value(trip.built)?))
        },
    )))
}

/// The home site with every trip that has a site, for looking at here.
async fn home(State(app): State<App>) -> Answer<Json<Job>> {
    let own = app.clone();
    Ok(Json(app.jobs.start("home", None, move |_| async move {
        let built = tokio::task::spawn_blocking(move || {
            let title = own.settings().home_title;
            site::build_home(
                &own.paths.trips,
                &own.trips.all(),
                &title,
                Home::Preview,
                None,
            )
        })
        .await??;
        Ok(Some(serde_json::to_value(built)?))
    })))
}

async fn publish(State(app): State<App>, Path(id): Path<String>) -> Answer<Json<Job>> {
    app.need_library()?;
    app.trips.load(&id)?;
    publish::ready(&app)?;
    let own = app.clone();
    Ok(Json(app.jobs.start(
        "publish",
        Some(id.clone()),
        move |job| async move {
            let out = publish::trip(&own, &id, &job).await?;
            Ok(Some(serde_json::to_value(out)?))
        },
    )))
}

async fn take_down(State(app): State<App>, Path(id): Path<String>) -> Answer<Json<Job>> {
    app.trips.load(&id)?;
    publish::ready(&app)?;
    let own = app.clone();
    Ok(Json(app.jobs.start(
        "publish",
        Some(id.clone()),
        move |job| async move {
            publish::take_down(&own, &id, &job).await?;
            Ok(None)
        },
    )))
}

async fn publish_home(State(app): State<App>) -> Answer<Json<Job>> {
    publish::ready(&app)?;
    let own = app.clone();
    Ok(Json(app.jobs.start("home", None, move |job| async move {
        let out = publish::home(&own, &job).await?;
        Ok(Some(serde_json::to_value(out)?))
    })))
}

async fn home_state(State(app): State<App>) -> Answer<Json<serde_json::Value>> {
    let out = super::blocking(move || {
        let trips = app.trips.all();
        Ok(serde_json::json!({
            "title": app.settings().home_title,
            "url": app.settings().home_url,
            "sites": trips.iter().filter(|t| t.built.is_some()).count(),
            "published": trips.iter().filter(|t| t.published.is_some()).count(),
        }))
    })
    .await?;
    Ok(Json(out))
}

/// Files of a site, and of nothing else in the trips' folder.
pub async fn file(State(app): State<App>, Path(path): Path<String>) -> Response {
    let parts: Vec<&str> = path.split('/').collect();
    let plain = parts
        .iter()
        .all(|p| !p.is_empty() && *p != "." && *p != ".." && !p.contains(['\\', ':', '\0']));
    let of_a_site = match parts.as_slice() {
        [".home", "preview", _, ..] => true,
        [id, "site" | "shapes", _, ..] => app.trips.folder(id).is_ok(),
        _ => false,
    };
    if !plain || !of_a_site {
        return StatusCode::NOT_FOUND.into_response();
    }
    match tokio::fs::read(app.paths.trips.join(&path)).await {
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
