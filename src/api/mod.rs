//! What the pages can ask the app.

mod ai;
mod albums;
mod devices;
mod gallery;
mod library;
mod people;
pub mod sites;
mod trips;
mod videos;
pub mod view;

pub use trips::only_of_this_folder;

use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::{Json, Router};

use crate::app::App;

pub fn router() -> Router<App> {
    Router::new()
        .merge(library::routes())
        .merge(gallery::routes())
        .merge(videos::routes())
        .merge(albums::routes())
        .merge(trips::routes())
        .merge(ai::routes())
        .merge(people::routes())
        .merge(devices::routes())
        .merge(sites::routes())
        .fallback(|| async { ApiError(StatusCode::NOT_FOUND, "Not found".into()) })
}

/// An error as the pages show it: one plain sentence.
pub struct ApiError(StatusCode, String);

impl ApiError {
    pub fn missing(what: &str) -> Self {
        Self(
            StatusCode::NOT_FOUND,
            format!("{what} isn't there any more"),
        )
    }

    pub fn conflict(text: impl Into<String>) -> Self {
        Self(StatusCode::CONFLICT, text.into())
    }
}

impl<E: Into<anyhow::Error>> From<E> for ApiError {
    fn from(e: E) -> Self {
        let e = e.into();
        if e.is::<crate::trips::Changed>() {
            return Self::conflict(e.to_string());
        }
        // "There's no such trip", not the file error under it.
        tracing::debug!("{e:?}");
        Self(StatusCode::BAD_REQUEST, e.to_string())
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.0, Json(serde_json::json!({ "error": self.1 }))).into_response()
    }
}

pub type Answer<T> = Result<T, ApiError>;

/// Run work that reads the disk off the async threads.
pub async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> anyhow::Result<T> + Send + 'static,
) -> anyhow::Result<T> {
    tokio::task::spawn_blocking(work).await?
}
