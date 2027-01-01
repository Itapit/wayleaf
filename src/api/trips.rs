//! Making and editing trips.

use axum::body::{Body, Bytes};
use axum::extract::{DefaultBodyLimit, Path, Query, Request, State};
use axum::http::header;
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::routing::{delete as http_delete, get, post, put};
use axum::{Json, Router};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::{blocking, Answer, ApiError};
use crate::app::App;
use crate::engine::Photo;
use crate::gpx;
use crate::import::{self, FolderLayout, StagedFile};
use crate::jobs::{Event, Job};
use crate::story::{self, layout, From};
use crate::trips::edit::Edit;
use crate::trips::folder::Elsewhere;
use crate::trips::{files, Built, Style, Track, Trip};

pub fn routes() -> Router<App> {
    Router::new()
        .route("/trips", get(all).post(make))
        .route("/trips/elsewhere", get(elsewhere))
        .route("/trips/{id}", get(one).put(save).delete(delete))
        .route("/trips/{id}/restore", post(restore))
        .route("/trips/{id}/dates", post(dates))
        .route("/trips/{id}/photos", get(photos))
        .route("/trips/{id}/add-photos", post(add_photos))
        .route("/trips/{id}/import/start", post(import_start))
        .route(
            "/trips/{id}/import/{batch}/file",
            put(import_file).layer(DefaultBodyLimit::max(import::MAX_FILE_BYTES)),
        )
        .route("/trips/{id}/import/{batch}/commit", post(import_commit))
        .route("/trips/{id}/import/{batch}", http_delete(import_cancel))
        .route("/trips/{id}/choose", post(choose))
        .route("/trips/{id}/layout", get(layouts))
        .route(
            "/trips/{id}/tracks",
            post(add_track).layer(DefaultBodyLimit::max(gpx::MAX_BYTES)),
        )
        .route("/trips/{id}/tracks/{file}", http_delete(remove_track))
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
pub(super) struct Card {
    id: String,
    title: String,
    subtitle: String,
    start: NaiveDate,
    end: NaiveDate,
    style: Style,
    photos: usize,
    videos: usize,
    cover: Option<i64>,
    sketch: Vec<[f64; 2]>,
    /// Changed since the site was built.
    changed_since_built: bool,
    built: Option<Built>,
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
            photos: trip.stills().count(),
            videos: trip.clips().count(),
            cover: trip
                .cover_photo()
                .filter(|p| !p.missing)
                .map(|p| p.photo.id),
            sketch: line.into_iter().map(|p| [p.0, p.1]).collect(),
            style: trip.told_as(),
            changed_since_built: trip.built.as_ref().is_some_and(|b| b.rev != trip.rev),
            id: trip.id,
            title: trip.title,
            subtitle: trip.subtitle,
            start: trip.start,
            end: trip.end,
            built: trip.built,
        }
    }
}

pub(super) async fn all(State(app): State<App>) -> Answer<Json<Vec<Card>>> {
    Ok(Json(
        blocking(move || Ok(app.own_trips().into_iter().map(Card::of).collect())).await?,
    ))
}

/// The photo folders that aren't open and have trips.
async fn elsewhere(State(app): State<App>) -> Answer<Json<Vec<Elsewhere>>> {
    Ok(Json(blocking(move || Ok(app.trips_elsewhere())).await?))
}

/// A page left open from before the photo folder was changed must not touch a
/// trip of the other one: every photo in it would be taken for missing.
pub async fn only_of_this_folder(State(app): State<App>, ask: Request, next: Next) -> Response {
    let mut parts = ask.uri().path().split('/').skip_while(|p| *p != "trips");
    let id = parts.nth(1).unwrap_or_default().to_string();
    if !id.is_empty() {
        let other = blocking(move || {
            Ok(app
                .trips
                .load(&id)
                .ok()
                .filter(|trip| app.is_elsewhere(trip))
                .and_then(|trip| trip.folder))
        })
        .await;
        if let Ok(Some(folder)) = other {
            return ApiError::from(anyhow::anyhow!(
                "This trip's photos are in another folder: {}",
                folder.path
            ))
            .into_response();
        }
    }
    next.run(ask).await
}

#[derive(Deserialize)]
struct Make {
    title: Option<String>,
    /// With a title: the photos chosen for it.
    #[serde(default)]
    photo_ids: Vec<i64>,
    /// The day for those without a date.
    undated_day: Option<NaiveDate>,
    journey: Option<String>,
    start: Option<NaiveDate>,
    end: Option<NaiveDate>,
}

async fn make(State(app): State<App>, Json(what): Json<Make>) -> Answer<Json<Trip>> {
    let library = app.need_library()?;
    let trip = blocking(move || {
        let from = match (what.title, what.journey, what.start, what.end) {
            (Some(title), ..) => From::Named(title),
            (None, Some(id), ..) => From::Found(id),
            (None, None, Some(start), Some(end)) => From::Dates(start, end),
            _ => anyhow::bail!("Give the trip a name, or choose its first and last day"),
        };
        let mut trip = story::make(&library, from)?;
        if !what.photo_ids.is_empty() {
            let items: Vec<(Photo, Option<NaiveDate>)> = library
                .photos_and_videos(&what.photo_ids)?
                .into_iter()
                .map(|p| {
                    let day = what.undated_day.filter(|_| p.taken.is_none());
                    (p, day)
                })
                .collect();
            story::attach_photos(&library, &mut trip, &items, &[])?;
        }
        let trip = app.trips.add(trip)?;
        app.jobs.send(Event::Trip {
            id: trip.id.clone(),
        });
        app.make_by_itself(&trip);
        Ok(trip)
    })
    .await?;
    Ok(Json(trip))
}

async fn one(State(app): State<App>, Path(id): Path<String>) -> Answer<Json<Trip>> {
    Ok(Json(blocking(move || app.current_trip(&id)).await?))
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
    change(app, id, Some(edit.rev), move |_, trip| {
        edit.apply(trip, &library)
    })
    .await
}

async fn delete(State(app): State<App>, Path(id): Path<String>) -> Answer<Json<Value>> {
    app.forget_making(&id);
    app.jobs.end("captions", &id).await;
    // A site still being made would put its folder back.
    app.jobs.end("build", &id).await;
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
    let own = app.clone();
    change(app, id, Some(to.rev), move |app, trip| {
        let tracks = story::read_tracks(&app.trips.folder(&trip.id)?, trip);
        story::change_dates(&library, trip, to.start, to.end, &tracks)
    })
    .await
    .inspect(|trip| own.make_by_itself(trip))
}

/// Every photo and video from the trip's days, chosen or not.
async fn photos(State(app): State<App>, Path(id): Path<String>) -> Answer<Json<Vec<Photo>>> {
    let library = app.need_library()?;
    let photos = blocking(move || {
        let trip = app.trips.load(&id)?;
        if trip.days.is_empty() {
            return Ok(Vec::new());
        }
        let mut all = library.photos_between(trip.start, trip.end)?;
        all.extend(library.videos_between(trip.start, trip.end)?);
        all.sort_by_key(|p| (p.taken, p.id));
        Ok(all)
    })
    .await?;
    Ok(Json(photos))
}

#[derive(Deserialize)]
struct AddPhotos {
    rev: Option<u64>,
    photo_ids: Vec<i64>,
    undated_day: Option<NaiveDate>,
}

/// Add existing library photos to a trip, creating days from their dates.
async fn add_photos(
    State(app): State<App>,
    Path(id): Path<String>,
    Json(what): Json<AddPhotos>,
) -> Answer<Json<Trip>> {
    let library = app.need_library()?;
    let own = app.clone();
    change(app, id, what.rev, move |app, trip| {
        let found = library.photos_and_videos(&what.photo_ids)?;
        let items: Vec<(Photo, Option<NaiveDate>)> = found
            .into_iter()
            .map(|p| {
                let explicit = if p.taken.is_none() {
                    what.undated_day
                } else {
                    None
                };
                (p, explicit)
            })
            .collect();
        let tracks = app
            .trips
            .folder(&trip.id)
            .map(|f| story::read_tracks(&f, trip))
            .unwrap_or_default();
        story::attach_photos(&library, trip, &items, &tracks)?;
        Ok(())
    })
    .await
    .inspect(|trip| own.make_by_itself(trip))
}

async fn import_start(State(app): State<App>, Path(id): Path<String>) -> Answer<Json<Value>> {
    let library = app.need_library()?;
    let out = blocking(move || {
        app.trips.load(&id)?;
        let batch_id = import::create_batch(&app.paths.data)?;
        let layout = import::detect_layout(&library);
        Ok(json!({ "batch_id": batch_id, "layout": layout }))
    })
    .await?;
    Ok(Json(out))
}

#[derive(Deserialize)]
struct ImportFileQuery {
    seq: u64,
    name: String,
    /// The file's own time, as the browser gives it.
    modified: Option<i64>,
}

async fn import_file(
    State(app): State<App>,
    Path((id, batch)): Path<(String, String)>,
    Query(q): Query<ImportFileQuery>,
    body: Body,
) -> Answer<Json<StagedFile>> {
    let library = app.need_library()?;
    let check_app = app.clone();
    blocking(move || {
        check_app.trips.load(&id)?;
        Ok(())
    })
    .await?;
    let staged = import::stage_file_stream(
        app.paths.data.clone(),
        batch,
        q.seq,
        q.name,
        q.modified,
        body.into_data_stream(),
        library,
    )
    .await?;
    Ok(Json(staged))
}

#[derive(Deserialize)]
struct ImportCommit {
    layout: Option<FolderLayout>,
    undated_day: Option<NaiveDate>,
}

async fn import_commit(
    State(app): State<App>,
    Path((id, batch)): Path<(String, String)>,
    Json(what): Json<ImportCommit>,
) -> Answer<Json<Job>> {
    Ok(Json(app.import_photos(
        id,
        batch,
        what.layout,
        what.undated_day,
    )?))
}

async fn import_cancel(
    State(app): State<App>,
    Path((_id, batch)): Path<(String, String)>,
) -> Answer<Json<Value>> {
    let data = app.paths.data.clone();
    blocking(move || {
        import::remove_batch(&data, &batch);
        Ok(())
    })
    .await?;
    Ok(Json(json!({})))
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
