//! Making and editing trips.

use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Path, Query, State};
use axum::http::header;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::{blocking, Answer};
use crate::app::App;
use crate::engine::Photo;
use crate::gpx;
use crate::jobs::Event;
use crate::story::shape::{self, Fit};
use crate::story::{self, layout, From};
use crate::trips::edit::Edit;
use crate::trips::{files, relink, Built, Published, Shape, Style, Track, Trip};

pub fn routes() -> Router<App> {
    Router::new()
        .route("/trips", get(all).post(make))
        .route("/trips/{id}", get(one).put(save).delete(delete))
        .route("/trips/{id}/restore", post(restore))
        .route("/trips/{id}/dates", post(dates))
        .route("/trips/{id}/photos", get(photos))
        .route("/trips/{id}/choose", post(choose))
        .route("/trips/{id}/layout", get(layouts))
        .route("/trips/{id}/shapes", get(shapes).put(reshape))
        .route(
            "/trips/{id}/tracks",
            post(add_track).layer(DefaultBodyLimit::max(gpx::MAX_BYTES)),
        )
        .route(
            "/trips/{id}/tracks/{file}",
            axum::routing::delete(remove_track),
        )
        .route(
            "/trips/{id}/tickets/{ticket}/file",
            put(add_file)
                .get(ticket_file)
                .delete(remove_file)
                .layer(DefaultBodyLimit::max(files::MAX_BYTES)),
        )
}

/// A trip in the list.
#[derive(Serialize)]
struct Card {
    id: String,
    title: String,
    subtitle: String,
    start: NaiveDate,
    end: NaiveDate,
    style: Style,
    photos: usize,
    cover: Option<i64>,
    sketch: Vec<[f64; 2]>,
    /// Changed since the site was built, or published.
    changed_since_built: bool,
    changed_since_published: bool,
    built: Option<Built>,
    published: Option<Published>,
}

impl Card {
    fn of(trip: Trip) -> Self {
        let mut line: Vec<(f64, f64)> = trip
            .photos()
            .filter_map(|p| p.at())
            .map(|(lat, lon)| (lon, lat))
            .collect();
        line.dedup();
        Self {
            photos: trip.photos().count(),
            cover: trip.cover_photo().map(|p| p.photo.id),
            sketch: line.into_iter().map(|p| [p.0, p.1]).collect(),
            style: trip.told_as(),
            changed_since_built: trip.built.as_ref().is_some_and(|b| b.rev != trip.rev),
            changed_since_published: trip.published.as_ref().is_some_and(|p| p.rev != trip.rev),
            id: trip.id,
            title: trip.title,
            subtitle: trip.subtitle,
            start: trip.start,
            end: trip.end,
            built: trip.built,
            published: trip.published,
        }
    }
}

async fn all(State(app): State<App>) -> Answer<Json<Vec<Card>>> {
    Ok(Json(
        blocking(move || Ok(app.trips.all().into_iter().map(Card::of).collect())).await?,
    ))
}

#[derive(Deserialize)]
struct Make {
    journey: Option<String>,
    start: Option<NaiveDate>,
    end: Option<NaiveDate>,
}

async fn make(State(app): State<App>, Json(what): Json<Make>) -> Answer<Json<Trip>> {
    let library = app.need_library()?;
    let trip = blocking(move || {
        let from = match (what.journey, what.start, what.end) {
            (Some(id), ..) => From::Found(id),
            (None, Some(start), Some(end)) => From::Dates(start, end),
            _ => anyhow::bail!("Choose a trip, or its first and last day"),
        };
        let trip = app.trips.add(story::make(&library, from)?)?;
        app.jobs.send(Event::Trip {
            id: trip.id.clone(),
        });
        Ok(trip)
    })
    .await?;
    Ok(Json(trip))
}

async fn one(State(app): State<App>, Path(id): Path<String>) -> Answer<Json<Trip>> {
    let trip = blocking(move || {
        let mut trip = app.trips.load(&id)?;
        if let Some(library) = app.library() {
            let mut fresh = trip.clone();
            if relink(&mut fresh, &library)? {
                // Not a change of the person's, so the number stays.
                trip = app.trips.note(&id, |t| {
                    if t.rev == fresh.rev {
                        *t = fresh;
                    }
                })?;
            }
        }
        Ok(trip)
    })
    .await?;
    Ok(Json(trip))
}

/// Change a trip and tell the other pages.
async fn change(
    app: App,
    id: String,
    rev: Option<u64>,
    change: impl FnOnce(&App, &mut Trip) -> anyhow::Result<()> + Send + 'static,
) -> Answer<Json<Trip>> {
    let trip = blocking(move || {
        let trip = app.trips.change(&id, rev, |trip| change(&app, trip))?;
        app.jobs.send(Event::Trip { id });
        Ok(trip)
    })
    .await?;
    Ok(Json(trip))
}

async fn save(
    State(app): State<App>,
    Path(id): Path<String>,
    Json(edit): Json<Edit>,
) -> Answer<Json<Trip>> {
    let library = app.need_library()?;
    change(app, id, Some(edit.rev), move |app, trip| {
        let was = trip.told_as();
        edit.apply(trip, &library)?;
        if trip.told_as() != was {
            let tracks = story::read_tracks(&app.trips.folder(&trip.id)?, trip);
            story::tell(&library, trip, &tracks)?;
        }
        Ok(())
    })
    .await
}

async fn delete(State(app): State<App>, Path(id): Path<String>) -> Answer<Json<Value>> {
    blocking(move || {
        app.trips.delete(&id)?;
        app.jobs.send(Event::Trip { id });
        Ok(())
    })
    .await?;
    Ok(Json(json!({})))
}

async fn restore(State(app): State<App>, Path(id): Path<String>) -> Answer<Json<Trip>> {
    let trip = blocking(move || {
        let trip = app.trips.bring_back(&id)?;
        app.jobs.send(Event::Trip { id });
        Ok(trip)
    })
    .await?;
    Ok(Json(trip))
}

#[derive(Deserialize)]
struct Dates {
    rev: u64,
    start: NaiveDate,
    end: NaiveDate,
}

async fn dates(
    State(app): State<App>,
    Path(id): Path<String>,
    Json(to): Json<Dates>,
) -> Answer<Json<Trip>> {
    let library = app.need_library()?;
    change(app, id, Some(to.rev), move |app, trip| {
        let tracks = story::read_tracks(&app.trips.folder(&trip.id)?, trip);
        story::change_dates(&library, trip, to.start, to.end, &tracks)
    })
    .await
}

/// Every photo from the trip's days, chosen or not.
async fn photos(State(app): State<App>, Path(id): Path<String>) -> Answer<Json<Vec<Photo>>> {
    let library = app.need_library()?;
    let photos = blocking(move || {
        let trip = app.trips.load(&id)?;
        library.photos_between(trip.start, trip.end)
    })
    .await?;
    Ok(Json(photos))
}

#[derive(Deserialize)]
struct Choose {
    rev: u64,
    /// One day, or all of them.
    date: Option<NaiveDate>,
}

async fn choose(
    State(app): State<App>,
    Path(id): Path<String>,
    Json(what): Json<Choose>,
) -> Answer<Json<Trip>> {
    let library = app.need_library()?;
    change(app, id, Some(what.rev), move |_, trip| {
        let days: Vec<NaiveDate> = match what.date {
            Some(date) => vec![date],
            None => trip.days.iter().map(|d| d.date).collect(),
        };
        let photos = story::material(&library, trip)?;
        story::choose(&library, trip, &photos, &days)
    })
    .await
}

#[derive(Serialize)]
struct Laid {
    date: NaiveDate,
    rows: Vec<layout::Row>,
}

/// The collages as the site will have them, for the editor.
async fn layouts(State(app): State<App>, Path(id): Path<String>) -> Answer<Json<Vec<Laid>>> {
    let trip = blocking(move || app.trips.load(&id)).await?;
    let style = trip.told_as();
    Ok(Json(
        trip.days
            .iter()
            .map(|d| Laid {
                date: d.date,
                rows: story::collage(d, style),
            })
            .collect(),
    ))
}

/// The page shapes the trip can have, the best first.
async fn shapes(State(app): State<App>, Path(id): Path<String>) -> Answer<Json<Vec<Fit>>> {
    let trip = blocking(move || app.trips.load(&id)).await?;
    Ok(Json(shape::rank(&trip)))
}

#[derive(Deserialize)]
struct Reshape {
    shape: Option<Shape>,
}

async fn reshape(
    State(app): State<App>,
    Path(id): Path<String>,
    Json(to): Json<Reshape>,
) -> Answer<Json<Trip>> {
    change(app, id, None, move |_, trip| {
        trip.shape = to.shape;
        Ok(())
    })
    .await
}

#[derive(Deserialize)]
struct Named {
    name: String,
}

async fn add_track(
    State(app): State<App>,
    Path(id): Path<String>,
    Query(named): Query<Named>,
    bytes: Bytes,
) -> Answer<Json<Trip>> {
    let library = app.need_library()?;
    change(app, id, None, move |app, trip| {
        let read = gpx::read(&bytes)?;
        let folder = app.trips.folder(&trip.id)?;
        let file = files::keep(&folder.join("tracks"), &named.name, "gpx", &bytes)?;
        let effort = read
            .parts
            .iter()
            .map(|p| gpx::effort(p))
            .fold(gpx::Effort::default(), gpx::Effort::plus);
        let plain = named
            .name
            .rsplit_once('.')
            .map_or(named.name.as_str(), |n| n.0);
        trip.tracks.push(Track {
            file,
            name: if read.name.is_empty() {
                plain.to_string()
            } else {
                read.name.clone()
            },
            km: effort.km,
            up_m: effort.up_m,
            down_m: effort.down_m,
        });
        story::tell(&library, trip, &story::read_tracks(&folder, trip))
    })
    .await
}

async fn remove_track(
    State(app): State<App>,
    Path((id, file)): Path<(String, String)>,
) -> Answer<Json<Trip>> {
    let library = app.need_library()?;
    change(app, id, None, move |app, trip| {
        anyhow::ensure!(
            trip.tracks.iter().any(|t| t.file == file),
            "That track isn't there"
        );
        trip.tracks.retain(|t| t.file != file);
        let folder = app.trips.folder(&trip.id)?;
        files::remove(&folder.join("tracks"), &file);
        story::tell(&library, trip, &story::read_tracks(&folder, trip))
    })
    .await
}

async fn add_file(
    State(app): State<App>,
    Path((id, ticket)): Path<(String, String)>,
    Query(named): Query<Named>,
    bytes: Bytes,
) -> Answer<Json<Trip>> {
    change(app, id, None, move |app, trip| {
        let folder = app.trips.folder(&trip.id)?.join("tickets");
        let Some(ticket) = trip.tickets.iter_mut().find(|t| t.id == ticket) else {
            anyhow::bail!("Save the ticket first");
        };
        let kind = files::ticket_kind(&bytes)?;
        let file = files::keep(&folder, &named.name, kind, &bytes)?;
        if let Some(old) = ticket.file.replace(file) {
            files::remove(&folder, &old);
        }
        Ok(())
    })
    .await
}

async fn remove_file(
    State(app): State<App>,
    Path((id, ticket)): Path<(String, String)>,
) -> Answer<Json<Trip>> {
    change(app, id, None, move |app, trip| {
        let folder = app.trips.folder(&trip.id)?.join("tickets");
        let ticket = trip.tickets.iter_mut().find(|t| t.id == ticket);
        if let Some(old) = ticket.and_then(|t| t.file.take()) {
            files::remove(&folder, &old);
        }
        Ok(())
    })
    .await
}

async fn ticket_file(
    State(app): State<App>,
    Path((id, ticket)): Path<(String, String)>,
) -> Answer<Response> {
    let (name, bytes) = blocking(move || {
        let trip = app.trips.load(&id)?;
        let name = trip
            .tickets
            .iter()
            .find(|t| t.id == ticket)
            .and_then(|t| t.file.clone())
            .ok_or_else(|| anyhow::anyhow!("That ticket has no file"))?;
        let bytes = std::fs::read(app.trips.folder(&id)?.join("tickets").join(&name))?;
        Ok((name, bytes))
    })
    .await?;
    Ok((
        [
            (header::CONTENT_TYPE, crate::server::content_type(&name)),
            (header::CACHE_CONTROL, "no-store"),
        ],
        bytes,
    )
        .into_response())
}
