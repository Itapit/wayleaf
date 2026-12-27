//! The photo folder, its photos, and the trips found in it.

use std::convert::Infallible;
use std::path::PathBuf;

use axum::extract::{Path, Query, State};
use axum::http::header;
use axum::response::sse::{self, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use futures::{Stream, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use smriti::services::thumbnail::ThumbnailSize;

use super::{blocking, Answer, ApiError};
use crate::app::App;
use crate::engine::{self, Folders};
use crate::jobs::Job;

pub fn routes() -> Router<App> {
    Router::new()
        .route("/state", get(state))
        .route("/events", get(events))
        .route("/folders", get(folders))
        .route("/library", post(open))
        .route("/library/samples", post(samples))
        .route("/library/scan", post(scan))
        .route("/found", get(found))
        .route("/photos/{id}/{size}", get(photo))
        .route("/jobs/{id}/stop", post(stop))
        .route("/quit", post(quit))
}

async fn state(State(app): State<App>) -> Answer<Json<Value>> {
    let settings = app.settings();
    let library = app.library();
    let photos = match library.clone() {
        Some(l) => blocking(move || Ok(l.photo_count())).await?,
        None => 0,
    };
    Ok(Json(json!({
        "version": env!("CARGO_PKG_VERSION"),
        "portable": smriti::portable::is_portable(),
        "library": library.map(|l| json!({
            "root": l.root.display().to_string(),
            "photos": photos,
        })),
        // The folder from last time, when its drive isn't there.
        "missing": settings.library_root().filter(|_| app.library().is_none()),
        "places": smriti::db::geonames::geonames_db_exists(),
        "jobs": app.jobs.list(),
    })))
}

async fn events(State(app): State<App>) -> Sse<impl Stream<Item = Result<sse::Event, Infallible>>> {
    let page = app.page_opened();
    let stream = tokio_stream::wrappers::BroadcastStream::new(app.jobs.subscribe()).filter_map(
        move |event| {
            // Held by the stream: dropped, and so counted out, with the page.
            let _ = &page;
            let out = match event {
                Ok(event) => sse::Event::default().json_data(event).ok(),
                // Fell behind: tell the page to ask for everything again.
                Err(_) => sse::Event::default()
                    .json_data(json!({"type": "library"}))
                    .ok(),
            };
            std::future::ready(out.map(Ok))
        },
    );
    Sse::new(stream).keep_alive(KeepAlive::default())
}

#[derive(Deserialize)]
struct At {
    path: Option<String>,
}

async fn folders(Query(at): Query<At>) -> Answer<Json<Folders>> {
    let path = at.path.filter(|p| !p.is_empty()).map(PathBuf::from);
    Ok(Json(
        blocking(move || engine::folders(path.as_deref())).await?,
    ))
}

#[derive(Deserialize)]
struct Open {
    path: PathBuf,
}

async fn open(State(app): State<App>, Json(open): Json<Open>) -> Answer<Json<Job>> {
    let opened = app.clone();
    blocking(move || opened.open_library(&open.path)).await?;
    Ok(Json(app.scan()?))
}

/// Draw the two sample trips beside the app, and open them.
async fn samples(State(app): State<App>) -> Answer<Json<Job>> {
    let own = app.clone();
    blocking(move || {
        let into = own.paths.samples();
        let made = into.join("Photos");
        if !into.join("ready").is_file() {
            crate::samples::make(&into, false)?;
            std::fs::write(into.join("ready"), "")?;
        }
        own.open_library(&made)
    })
    .await?;
    Ok(Json(app.scan()?))
}

async fn scan(State(app): State<App>) -> Answer<Json<Job>> {
    Ok(Json(app.scan()?))
}

/// A trip found in the photos.
#[derive(Serialize)]
struct Found {
    id: String,
    /// The trip already made from it.
    trip: Option<String>,
    title: String,
    start: String,
    end: String,
    days: i64,
    photos: usize,
    km: f64,
    cover: Option<i64>,
    /// Its way as a line to draw small, `[lon, lat]`.
    sketch: Vec<[f64; 2]>,
}

async fn found(State(app): State<App>) -> Answer<Json<Vec<Found>>> {
    let Some(library) = app.library() else {
        return Ok(Json(Vec::new()));
    };
    let found = blocking(move || {
        let made = app.trips.all();
        let journeys = library.journeys();
        // Not held any longer: choosing covers needs it too.
        let all = smriti::services::journeys::route::summaries(
            &library.conn(),
            &journeys,
            &Default::default(),
        );
        Ok(all
            .into_iter()
            .map(|s| Found {
                trip: made
                    .iter()
                    .find(|t| t.journey.as_deref() == Some(s.id.as_str()))
                    .map(|t| t.id.clone()),
                cover: journeys.iter().find(|j| j.id == s.id).and_then(|j| {
                    crate::story::found_cover(&library, &s.id, &j.photo_ids, s.cover_photo_id)
                }),
                id: s.id,
                // "Home to there" is every trip: say where it went.
                title: match s.title.split_once(" to ") {
                    Some((_, there)) => there.to_string(),
                    None => s.title,
                },
                start: s.start,
                end: s.end,
                days: s.days,
                photos: s.photo_count,
                km: s.km,
                sketch: s.sketch,
            })
            .collect())
    })
    .await?;
    Ok(Json(found))
}

async fn photo(State(app): State<App>, Path((id, size)): Path<(i64, String)>) -> Answer<Response> {
    let library = app.need_library()?;
    let size = match size.as_str() {
        "s" => ThumbnailSize::Medium,
        "m" => ThumbnailSize::Large,
        "full" => ThumbnailSize::Original,
        _ => return Err(ApiError::missing("That size")),
    };
    let bytes = blocking(move || {
        let photo = library
            .photos(&[id])?
            .pop()
            .ok_or_else(|| anyhow::anyhow!("That photo isn't in the folder any more"))?;
        Ok(std::fs::read(library.thumb(&photo, size)?)?)
    })
    .await?;
    Ok((
        [
            (header::CONTENT_TYPE, "image/jpeg"),
            (header::CACHE_CONTROL, "private, max-age=86400"),
        ],
        bytes,
    )
        .into_response())
}

async fn stop(State(app): State<App>, Path(id): Path<u64>) -> Answer<Json<Value>> {
    Ok(Json(json!({ "stopping": app.jobs.stop(id) })))
}

async fn quit(State(app): State<App>) -> Json<Value> {
    app.quit.notify_one();
    Json(json!({}))
}
