//! Playing videos, and the pictures pages draw of them.

use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;

use super::{blocking, Answer, ApiError};
use crate::app::App;
use crate::videos::{self, Part, Seen};

pub fn routes() -> Router<App> {
    Router::new()
        .route("/videos/{id}/file", get(file))
        .route("/videos/{id}/picture", post(keep))
        .route("/videos/{id}/open", post(open))
}

/// The original, only read, and only the part that is asked for.
async fn file(State(app): State<App>, Path(id): Path<i64>, headers: HeaderMap) -> Answer<Response> {
    let library = app.need_library()?;
    let Ok(path) = blocking(move || library.video_file(id)).await else {
        return Err(ApiError::missing("That video"));
    };
    let file = tokio::fs::File::open(&path).await?;
    let length = file.metadata().await?.len();
    let asked = headers.get(header::RANGE).and_then(|r| r.to_str().ok());
    let part = videos::part(asked, length);
    let (status, from, size) = match part {
        Part::All => (StatusCode::OK, 0, length),
        Part::Some(from, to) => (StatusCode::PARTIAL_CONTENT, from, to - from + 1),
        Part::Beyond => {
            let range = [(header::CONTENT_RANGE, format!("bytes */{length}"))];
            return Ok((StatusCode::RANGE_NOT_SATISFIABLE, range).into_response());
        }
    };
    let mut answer = (
        status,
        [
            (header::CONTENT_TYPE, videos::kind(&path).to_string()),
            (header::CONTENT_LENGTH, size.to_string()),
            (header::ACCEPT_RANGES, "bytes".to_string()),
            // It is on the drive already: no second copy on this computer.
            (header::CACHE_CONTROL, "no-store".to_string()),
        ],
        videos::pieces(file, from, size).await?,
    )
        .into_response();
    if let Part::Some(from, to) = part {
        let range = format!("bytes {from}-{to}/{length}");
        answer
            .headers_mut()
            .insert(header::CONTENT_RANGE, range.parse()?);
    }
    Ok(answer)
}

/// Which reading of the photos the page's number is from.
#[derive(Deserialize)]
struct Of {
    of: String,
}

async fn keep(
    State(app): State<App>,
    Path(id): Path<i64>,
    Query(from): Query<Of>,
    Query(seen): Query<Seen>,
    jpeg: Bytes,
) -> Answer<Json<()>> {
    let library = app.need_library()?;
    if library.id() != from.of {
        return Err(ApiError::conflict(
            "Your photos were read again since this page was opened.",
        ));
    }
    blocking(move || library.keep_video_picture(id, &jpeg, seen)).await?;
    Ok(Json(()))
}

async fn open(State(app): State<App>, Path(id): Path<i64>) -> Answer<Json<()>> {
    let library = app.need_library()?;
    blocking(move || videos::open_outside(&library.video_file(id)?)).await?;
    Ok(Json(()))
}
