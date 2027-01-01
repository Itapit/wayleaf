//! Looking through all the photos.

use axum::extract::{Path, Query, State};
use axum::http::header;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use serde::Deserialize;
use smriti::services::thumbnail::ThumbnailSize;

use super::{blocking, Answer, ApiError};
use crate::app::App;
use crate::gallery::{About, GalleryDay, Which};

pub fn routes() -> Router<App> {
    Router::new()
        .route("/gallery", get(gallery))
        .route("/photos/{id}/about", get(about))
        .route("/photos/{id}/why", get(why))
        .route("/photos/{id}/{size}", get(photo))
}

/// All of them, unless it says which.
#[derive(Deserialize)]
pub(super) struct Only {
    #[serde(default)]
    favourites: bool,
    album: Option<i64>,
}

pub(super) async fn gallery(
    State(app): State<App>,
    Query(only): Query<Only>,
) -> Answer<Json<Vec<GalleryDay>>> {
    let library = app.need_library()?;
    let which = match only {
        Only {
            album: Some(id), ..
        } => Which::Album(id),
        Only { favourites, .. } if favourites => Which::Favourites,
        _ => Which::All,
    };
    Ok(Json(blocking(move || library.gallery(which)).await?))
}

async fn about(State(app): State<App>, Path(id): Path<i64>) -> Answer<Json<About>> {
    let library = app.need_library()?;
    Ok(Json(
        blocking(move || library.about(id, &app.own_trips())).await?,
    ))
}

pub(super) async fn why(
    State(app): State<App>,
    Path(id): Path<i64>,
) -> Answer<Json<crate::unreadable::PhotoWhy>> {
    let library = app.need_library()?;
    Ok(Json(blocking(move || library.photo_why(id)).await?))
}

async fn photo(State(app): State<App>, Path((id, size)): Path<(i64, String)>) -> Answer<Response> {
    let library = app.need_library()?;
    let size = match size.as_str() {
        "s" => Some(ThumbnailSize::Medium),
        "m" => Some(ThumbnailSize::Large),
        "full" => Some(ThumbnailSize::Original),
        "sharpest" => None,
        _ => return Err(ApiError::missing("That size")),
    };
    let picture = blocking(move || match size {
        Some(size) => library.picture(id, size),
        None => library.sharpest(id),
    })
    .await?;
    Ok((
        [
            (header::CONTENT_TYPE, picture.kind),
            (header::CACHE_CONTROL, "private, max-age=86400"),
        ],
        picture.bytes,
    )
        .into_response())
}
