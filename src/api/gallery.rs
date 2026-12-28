//! Looking through all the photos.

use axum::extract::{Path, State};
use axum::http::header;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use smriti::services::thumbnail::ThumbnailSize;

use super::{blocking, Answer, ApiError};
use crate::app::App;
use crate::gallery::{About, GalleryDay};

pub fn routes() -> Router<App> {
    Router::new()
        .route("/gallery", get(gallery))
        .route("/photos/{id}/about", get(about))
        .route("/photos/{id}/{size}", get(photo))
}

async fn gallery(State(app): State<App>) -> Answer<Json<Vec<GalleryDay>>> {
    let library = app.need_library()?;
    Ok(Json(blocking(move || library.gallery()).await?))
}

async fn about(State(app): State<App>, Path(id): Path<i64>) -> Answer<Json<About>> {
    let library = app.need_library()?;
    Ok(Json(
        blocking(move || library.about(id, &app.trips.all())).await?,
    ))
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
