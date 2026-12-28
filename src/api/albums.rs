//! Favourites and albums.

use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};

use super::{blocking, Answer, ApiError};
use crate::albums::{Album, Favourites};
use crate::app::App;
use crate::engine::Library;
use crate::jobs::Event;

pub fn routes() -> Router<App> {
    Router::new()
        .route("/favourites", get(favourites).post(favour))
        .route("/albums", get(all).post(make))
        .route("/albums/{id}", get(one).put(change).delete(remove))
        .route("/albums/{id}/photos", post(fill))
}

/// Which reading of the photos the page's numbers are from.
#[derive(Deserialize)]
struct Of {
    of: String,
}

/// Do something with a page's numbers and tell every page. After a fresh start
/// they are other photos: one that was open before must not change those.
async fn write<T: Send + 'static>(
    app: &App,
    from: Of,
    work: impl FnOnce(Arc<Library>) -> anyhow::Result<T> + Send + 'static,
) -> Answer<Json<T>> {
    let library = app.need_library()?;
    if library.id() != from.of {
        return Err(ApiError::conflict(
            "Your photos were read again since this page was opened. Try once more.",
        ));
    }
    let done = blocking(move || work(library)).await?;
    app.jobs.send(Event::Albums);
    Ok(Json(done))
}

async fn favourites(State(app): State<App>) -> Answer<Json<Vec<i64>>> {
    let library = app.need_library()?;
    Ok(Json(blocking(move || library.favourites()).await?))
}

#[derive(Deserialize)]
struct Picked {
    photos: Vec<i64>,
    /// In, or out.
    yes: bool,
}

async fn favour(
    State(app): State<App>,
    Query(of): Query<Of>,
    Json(some): Json<Picked>,
) -> Answer<Json<()>> {
    write(&app, of, move |l| l.set_favourites(&some.photos, some.yes)).await
}

async fn all(State(app): State<App>) -> Answer<Json<Value>> {
    let library = app.need_library()?;
    Ok(Json(
        blocking(move || {
            let favourites = library.favourites()?;
            Ok(json!({
                "favourites": Favourites {
                    photos: favourites.len() as i64,
                    cover: favourites.first().copied(),
                },
                "albums": library.albums()?,
            }))
        })
        .await?,
    ))
}

async fn one(State(app): State<App>, Path(id): Path<i64>) -> Answer<Json<Album>> {
    let library = app.need_library()?;
    blocking(move || library.album(id))
        .await
        .map(Json)
        .map_err(|_| ApiError::missing("That album"))
}

#[derive(Deserialize)]
struct Make {
    name: String,
    #[serde(default)]
    photos: Vec<i64>,
}

async fn make(
    State(app): State<App>,
    Query(of): Query<Of>,
    Json(new): Json<Make>,
) -> Answer<Json<Album>> {
    write(&app, of, move |l| l.new_album(&new.name, &new.photos)).await
}

/// What's left out stays.
#[derive(Deserialize)]
struct Change {
    name: Option<String>,
    cover: Option<i64>,
}

async fn change(
    State(app): State<App>,
    Path(id): Path<i64>,
    Query(of): Query<Of>,
    Json(to): Json<Change>,
) -> Answer<Json<Album>> {
    write(&app, of, move |l| {
        if let Some(name) = &to.name {
            l.rename_album(id, name)?;
        }
        if let Some(photo) = to.cover {
            l.set_album_cover(id, photo)?;
        }
        l.album(id)
    })
    .await
}

async fn fill(
    State(app): State<App>,
    Path(id): Path<i64>,
    Query(of): Query<Of>,
    Json(some): Json<Picked>,
) -> Answer<Json<usize>> {
    write(&app, of, move |l| l.fill_album(id, &some.photos, some.yes)).await
}

async fn remove(
    State(app): State<App>,
    Path(id): Path<i64>,
    Query(of): Query<Of>,
) -> Answer<Json<()>> {
    write(&app, of, move |l| l.delete_album(id)).await
}
