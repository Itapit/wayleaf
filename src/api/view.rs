//! All that another device may ask. It is a list of what is allowed, so
//! something new is closed to other devices until it is put here.
//!
//! Folder names, work that is running and the drafts of trips stay on this
//! computer, and so do the details inside a photo's file.

use std::convert::Infallible;

use axum::extract::{Path, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::sse::{self, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use futures::{Stream, StreamExt};
use serde_json::{json, Value};
use smriti::services::thumbnail::ThumbnailSize;

use super::{albums, blocking, gallery, people, sites, trips, videos, Answer, ApiError};
use crate::app::App;
use crate::gallery::About;
use crate::jobs::Event;

pub fn routes() -> Router<App> {
    Router::new()
        .route("/state", get(state))
        .route("/events", get(events))
        .route("/gallery", get(gallery::gallery))
        .route("/photos/{id}/about", get(about))
        .route("/photos/{id}/why", get(gallery::why))
        .route("/photos/{id}/{size}", get(photo))
        // A question, with many numbers in it.
        .route("/videos", post(videos::known))
        .route("/videos/{id}/file", get(videos::file))
        .route("/favourites", get(albums::favourites))
        .route("/albums", get(albums::all))
        .route("/albums/{id}", get(albums::one))
        .route("/people", get(people::everyone))
        .route("/people/{id}", get(people::page))
        .route("/faces/{id}", get(people::picture))
        .route("/trips", get(trips::all))
}

async fn state(State(app): State<App>) -> Answer<Json<Value>> {
    let library = match app.library() {
        Some(l) => Some(blocking(move || Ok(l.stats())).await?),
        None => None,
    };
    let library = library.map(|mut stats| {
        stats.root = String::new();
        stats
    });
    Ok(Json(json!({
        "view": true,
        "version": crate::version::name(),
        "portable": false,
        "native_picker": false,
        "library": library,
        "missing": null,
        "places": true,
        "jobs": [],
        "making": { "now": null, "waiting": [], "stopped": [] },
    })))
}

async fn events(State(app): State<App>) -> Sse<impl Stream<Item = Result<sse::Event, Infallible>>> {
    let stream =
        tokio_stream::wrappers::BroadcastStream::new(app.jobs.subscribe()).filter_map(|event| {
            let out = match event {
                Ok(
                    event @ (Event::Library | Event::Trip { .. } | Event::People | Event::Albums),
                ) => sse::Event::default().json_data(event).ok(),
                Ok(_) => None,
                // Fell behind: ask for everything again.
                Err(_) => sse::Event::default().json_data(Event::Library).ok(),
            };
            std::future::ready(out.map(Ok))
        });
    Sse::new(stream).keep_alive(KeepAlive::default())
}

async fn about(State(app): State<App>, Path(id): Path<i64>) -> Answer<Json<About>> {
    let library = app.need_library()?;
    let mut about = blocking(move || library.about(id, &app.own_trips())).await?;
    let photo = &mut about.photo;
    if let Some(at) = photo.path.rfind('/') {
        photo.path.drain(..=at);
    }
    (photo.lat, photo.lon, photo.alt) = (None, None, None);
    Ok(Json(about))
}

/// Always a picture drawn anew: the file itself says where it was taken.
async fn photo(State(app): State<App>, Path((id, size)): Path<(i64, String)>) -> Answer<Response> {
    let size = match size.as_str() {
        "s" => ThumbnailSize::Medium,
        "m" => ThumbnailSize::Large,
        "full" | "sharpest" => ThumbnailSize::Original,
        _ => return Err(ApiError::missing("That size")),
    };
    let library = app.need_library()?;
    let picture = blocking(move || library.picture(id, size)).await?;
    Ok((
        [
            (header::CONTENT_TYPE, picture.kind),
            (header::CACHE_CONTROL, "private, max-age=86400"),
        ],
        picture.bytes,
    )
        .into_response())
}

/// The sites of the trips that are shown, not those of other photo folders.
pub async fn site(
    State(app): State<App>,
    Path(path): Path<String>,
    headers: HeaderMap,
) -> Response {
    let id = path.split('/').next().unwrap_or_default().to_string();
    let own = app.clone();
    let shown = blocking(move || Ok(!own.is_elsewhere(&own.trips.load(&id)?))).await;
    if !shown.unwrap_or(false) {
        return StatusCode::NOT_FOUND.into_response();
    }
    sites::file(State(app), Path(path), headers).await
}
