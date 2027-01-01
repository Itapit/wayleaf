//! Finding faces, and the people in the photos.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use axum::extract::{Path, Query, State};
use axum::http::header;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};

use super::{blocking, Answer};
use crate::app::App;
use crate::jobs::{Event, Job};
use crate::people::{self, Change, Changed, FacesState, Merged, PersonPage, Question, Reply};

pub fn routes() -> Router<App> {
    Router::new()
        .route("/library/faces", get(state).post(find))
        .route("/people", get(everyone))
        .route("/people/question", get(question).post(answer))
        .route("/people/separate", post(separate))
        .route("/people/undo", post(undo))
        .route("/people/{id}", get(page).put(change))
        .route("/people/{id}/same", post(same))
        .route("/people/{id}/different", post(different))
        .route("/people/{id}/not-in", post(not_in))
        .route("/faces/{id}", get(picture))
}

/// After a correction the faces are grouped again, so it carries through to
/// faces like it. Late enough that "Undo" still finds things as they were.
const GROUP_AFTER: Duration = Duration::from_secs(11);

fn group_soon(app: &App) {
    static ASKED: AtomicU64 = AtomicU64::new(0);
    let ticket = ASKED.fetch_add(1, Ordering::SeqCst) + 1;
    let app = app.clone();
    tokio::spawn(async move {
        tokio::time::sleep(GROUP_AFTER).await;
        // A later correction does it, or finding faces will.
        if ASKED.load(Ordering::SeqCst) != ticket || app.jobs.running("faces") {
            return;
        }
        let Some(library) = app.library() else { return };
        match blocking(move || people::group(&library)).await {
            Ok(()) => app.jobs.send(Event::People),
            Err(e) => tracing::warn!("grouping faces after a correction: {e:#}"),
        }
    });
}

async fn state(State(app): State<App>) -> Answer<Json<FacesState>> {
    let library = app.need_library()?;
    Ok(Json(blocking(move || people::faces_state(&library)).await?))
}

#[derive(Deserialize)]
struct Find {
    /// Every photo, not only those not looked at yet.
    #[serde(default)]
    again: bool,
}

async fn find(State(app): State<App>, Json(find): Json<Find>) -> Answer<Json<Job>> {
    Ok(Json(app.find_faces(find.again)?))
}

pub(super) async fn everyone(State(app): State<App>) -> Answer<Json<Value>> {
    let library = app.need_library()?;
    Ok(Json(
        blocking(move || {
            Ok(json!({
                "faces": people::faces_state(&library)?,
                "people": people::everyone(&library)?,
            }))
        })
        .await?,
    ))
}

async fn question(State(app): State<App>) -> Answer<Json<Option<Question>>> {
    let library = app.need_library()?;
    Ok(Json(blocking(move || people::question(&library)).await?))
}

async fn answer(State(app): State<App>, Json(reply): Json<Reply>) -> Answer<Json<Option<Merged>>> {
    let library = app.need_library()?;
    let merged = blocking(move || people::answer(&library, reply)).await?;
    if merged.is_some() {
        group_soon(&app);
    }
    Ok(Json(merged))
}

#[derive(Deserialize)]
pub(super) struct Part {
    #[serde(default)]
    offset: usize,
    limit: Option<usize>,
}

pub(super) async fn page(
    State(app): State<App>,
    Path(id): Path<i64>,
    Query(part): Query<Part>,
) -> Answer<Json<PersonPage>> {
    let library = app.need_library()?;
    let limit = part.limit.unwrap_or(120).clamp(1, 500);
    Ok(Json(
        blocking(move || people::page(&library, id, part.offset, limit)).await?,
    ))
}

async fn change(
    State(app): State<App>,
    Path(id): Path<i64>,
    Json(to): Json<Change>,
) -> Answer<Json<Changed>> {
    let library = app.need_library()?;
    Ok(Json(
        blocking(move || people::change(&library, id, to)).await?,
    ))
}

#[derive(Deserialize)]
struct With {
    with: i64,
}

async fn same(
    State(app): State<App>,
    Path(id): Path<i64>,
    Json(other): Json<With>,
) -> Answer<Json<Merged>> {
    let library = app.need_library()?;
    let merged = blocking(move || people::merge(&library, id, other.with)).await?;
    group_soon(&app);
    Ok(Json(merged))
}

async fn different(
    State(app): State<App>,
    Path(id): Path<i64>,
    Json(other): Json<With>,
) -> Answer<Json<Value>> {
    let library = app.need_library()?;
    blocking(move || people::different(&library, id, other.with)).await?;
    Ok(Json(json!({})))
}

#[derive(Deserialize)]
struct Separate {
    undo: i64,
}

async fn separate(State(app): State<App>, Json(merge): Json<Separate>) -> Answer<Json<Value>> {
    let library = app.need_library()?;
    blocking(move || people::separate(&library, merge.undo)).await?;
    group_soon(&app);
    Ok(Json(json!({})))
}

#[derive(Deserialize)]
struct InPhoto {
    photo: i64,
}

async fn not_in(
    State(app): State<App>,
    Path(id): Path<i64>,
    Json(there): Json<InPhoto>,
) -> Answer<Json<people::TakenOut>> {
    let library = app.need_library()?;
    let out = blocking(move || people::not_them(&library, id, there.photo)).await?;
    group_soon(&app);
    Ok(Json(out))
}

#[derive(Deserialize)]
struct Token {
    undo: u64,
}

async fn undo(State(app): State<App>, Json(token): Json<Token>) -> Answer<Json<Value>> {
    let library = app.need_library()?;
    blocking(move || people::them_after_all(&library, token.undo)).await?;
    group_soon(&app);
    Ok(Json(json!({})))
}

pub(super) async fn picture(State(app): State<App>, Path(id): Path<i64>) -> Answer<Response> {
    let library = app.need_library()?;
    let bytes = blocking(move || people::picture(&library, id)).await?;
    Ok((
        [
            (header::CONTENT_TYPE, "image/jpeg"),
            (header::CACHE_CONTROL, "private, max-age=86400"),
        ],
        bytes,
    )
        .into_response())
}
