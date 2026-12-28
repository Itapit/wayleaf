//! The photo folder, its photos, and the trips found in it.

use std::collections::{HashMap, HashSet};
use std::convert::Infallible;
use std::path::PathBuf;

use axum::extract::{Path, Query, State};
use axum::http::header;
use axum::response::sse::{self, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::NaiveDate;
use futures::{Stream, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use smriti::services::journeys::Journey;
use smriti::services::thumbnail::ThumbnailSize;

use super::{blocking, Answer, ApiError};
use crate::again::StepState;
use crate::answers;
use crate::app::App;
use crate::engine::{self, Folders, Library};
use crate::jobs::Job;

pub fn routes() -> Router<App> {
    Router::new()
        .route("/state", get(state))
        .route("/events", get(events))
        .route("/folders", get(folders))
        .route("/folders/pick", post(pick_folder))
        .route("/library", post(open))
        .route("/library/samples", post(samples))
        .route("/library/scan", post(scan))
        .route("/library/places", post(rename_places))
        .route("/library/reread", post(reread))
        .route("/library/again", get(again))
        .route("/library/look", post(look_again))
        .route("/library/fresh", post(start_fresh))
        .route("/library/back", post(go_back))
        .route("/library/report", get(report))
        .route("/library/months", get(months))
        .route("/library/photos", get(browse_photos))
        .route("/library/layout", get(layout))
        .route("/found", get(found))
        .route("/found/undo", post(undo))
        .route("/found/{id}/days", get(found_days))
        .route("/found/{id}/not", post(not_a_trip))
        .route("/found/{id}/yes", post(a_trip))
        .route("/found/{id}/split", post(split))
        .route("/found/{id}/join", post(join))
        .route("/photos/{id}/{size}", get(photo))
        .route("/jobs/{id}/stop", post(stop))
        .route("/quit", post(quit))
}

async fn state(State(app): State<App>) -> Answer<Json<Value>> {
    let settings = app.settings();
    let library = match app.library() {
        Some(l) => Some(blocking(move || Ok(l.stats())).await?),
        None => None,
    };
    Ok(Json(json!({
        "version": env!("CARGO_PKG_VERSION"),
        "portable": smriti::portable::is_portable(),
        "native_picker": crate::picker::supported(),
        "library": library,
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

async fn pick_folder(State(app): State<App>) -> Answer<Json<Value>> {
    let start = app
        .library()
        .map(|l| l.root.clone())
        .or_else(|| app.settings().library_root());
    let picked = blocking(move || crate::picker::choose_folder(start.as_deref())).await?;
    Ok(Json(match picked {
        crate::picker::Picked::Folder(path) => json!({ "path": path.display().to_string() }),
        crate::picker::Picked::Cancelled => json!({ "cancelled": true }),
        crate::picker::Picked::Busy => json!({ "busy": true }),
        crate::picker::Picked::Unsupported => json!({ "unsupported": true }),
    }))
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

async fn rename_places(State(app): State<App>) -> Answer<Json<Job>> {
    Ok(Json(app.rename_places()?))
}

async fn reread(State(app): State<App>) -> Answer<Json<Job>> {
    Ok(Json(app.reread()?))
}

/// What can be read again, and what can be gone back to.
#[derive(Serialize)]
struct Again {
    steps: Vec<StepState>,
    /// The model that sees what photos show is here.
    can_look: bool,
    /// Dates and places came from a Google Takeout: a fresh start loses them.
    takeout: bool,
    kept: Option<KeptState>,
}

#[derive(Serialize)]
struct KeptState {
    /// When it was put aside, local time.
    at: Option<chrono::NaiveDateTime>,
    /// Starting fresh removes one that was kept.
    replaced: bool,
}

async fn again(State(app): State<App>) -> Answer<Json<Again>> {
    let library = app.need_library()?;
    Ok(Json(
        blocking(move || {
            let kept = crate::again::kept(&library.root);
            let mut steps = library.steps();
            steps.push(crate::people::step(&library)?);
            Ok(Again {
                steps,
                can_look: crate::ai::eye_ready(),
                takeout: library.has_takeout(),
                kept: kept.first().map(|newest| KeptState {
                    at: newest.at,
                    replaced: kept.iter().any(|k| !k.holds_an_original()),
                }),
            })
        })
        .await?,
    ))
}

async fn look_again(State(app): State<App>) -> Answer<Json<Job>> {
    Ok(Json(app.look_again()?))
}

#[derive(Deserialize)]
struct Fresh {
    /// The person was told that an older one goes.
    #[serde(default)]
    replace: bool,
}

async fn start_fresh(State(app): State<App>, Json(fresh): Json<Fresh>) -> Answer<Json<Job>> {
    Ok(Json(
        blocking(move || app.start_fresh(fresh.replace)).await?,
    ))
}

async fn go_back(State(app): State<App>) -> Answer<Json<Job>> {
    Ok(Json(blocking(move || app.go_back()).await?))
}

async fn report(State(app): State<App>) -> Answer<Json<crate::report::LibraryReport>> {
    let library = app.need_library()?;
    let jobs = app.jobs.clone();
    Ok(Json(
        blocking(move || crate::report::build(&library, &jobs)).await?,
    ))
}

async fn months(State(app): State<App>) -> Answer<Json<engine::PhotoMonths>> {
    let library = app.need_library()?;
    Ok(Json(blocking(move || library.photo_months()).await?))
}

#[derive(Deserialize)]
struct BrowsePhotos {
    year: Option<i32>,
    month: Option<u32>,
    #[serde(default)]
    undated: bool,
    #[serde(default)]
    offset: usize,
    limit: Option<usize>,
}

async fn browse_photos(
    State(app): State<App>,
    Query(q): Query<BrowsePhotos>,
) -> Answer<Json<engine::PhotoPage>> {
    let library = app.need_library()?;
    let limit = q.limit.unwrap_or(120).clamp(1, 500);
    let page = blocking(move || {
        if q.undated {
            library.undated_photos(q.offset, limit)
        } else if let (Some(year), Some(month)) = (q.year, q.month) {
            anyhow::ensure!((1..=12).contains(&month), "Choose a valid month");
            library.photos_in_month(year, month, q.offset, limit)
        } else {
            anyhow::bail!("Choose a month or undated photos")
        }
    })
    .await?;
    Ok(Json(page))
}

async fn layout(State(app): State<App>) -> Answer<Json<crate::import::LayoutInfo>> {
    let library = app.need_library()?;
    Ok(Json(
        blocking(move || Ok(crate::import::detect_layout(&library))).await?,
    ))
}

/// A trip found in the photos.
#[derive(Clone, Serialize)]
struct Found {
    id: String,
    /// The trip already made from it.
    trip: Option<String>,
    /// The person said it isn't one.
    not: bool,
    /// How surely it is a trip, to put the surest first.
    sure: f64,
    /// Others it could be one trip with, the nearest in time first.
    near: Vec<String>,
    title: String,
    start: String,
    end: String,
    days: i64,
    photos: usize,
    km: f64,
    cover: Option<i64>,
    /// Its way as a line to draw small, `[lon, lat]`.
    sketch: Vec<[f64; 2]>,
    #[serde(skip)]
    ids: HashSet<i64>,
}

async fn found(State(app): State<App>) -> Answer<Json<Vec<Found>>> {
    let Some(library) = app.library() else {
        return Ok(Json(Vec::new()));
    };
    // While photos are still being read, places and picks change.
    let settled = !app.jobs.busy();
    let jobs = app.jobs.list().last().map_or(0, |j| j.id);
    let found = blocking(move || {
        let made = app.trips.all();
        let mut found = found_in(&library, settled.then_some(jobs));
        let trips = library.journeys();
        let nots = library.answers.not_trips(&library.dated(), &trips)?;
        for f in &mut found {
            f.not = nots.contains(&f.id);
            f.trip = made
                .iter()
                .find(|t| {
                    // Made from it, or from dates that hold all of it. Not from
                    // another trip at that time, which has other photos.
                    t.journey.as_deref() == Some(f.id.as_str())
                        || (t.start.to_string().as_str() <= day(&f.start)
                            && day(&f.end) <= t.end.to_string().as_str()
                            && (t.journey.is_none()
                                || t.photos().any(|p| f.ids.contains(&p.photo.id))))
                })
                .map(|t| t.id.clone());
        }
        Ok(found)
    })
    .await?;
    Ok(Json(found))
}

/// The day of a time like `2026-07-11T15:27:25`.
fn day(time: &str) -> &str {
    time.get(..10).unwrap_or(time)
}

/// Every trip in the photos, newest first. A second's work with hundreds of
/// them, so the answer is kept until the photos change or another job has run.
/// `after` is the last job, or nothing while one is still running.
fn found_in(library: &Library, after: Option<u64>) -> Vec<Found> {
    use std::hash::{DefaultHasher, Hash, Hasher};
    use std::sync::Mutex;
    static KEPT: Mutex<Option<(u64, Vec<Found>)>> = Mutex::new(None);

    let journeys = library.journeys();
    let mut key = DefaultHasher::new();
    (&library.id, after).hash(&mut key);
    for j in &journeys {
        (&j.id, &j.photo_ids).hash(&mut key);
    }
    let key = key.finish();
    let kept = || KEPT.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((of, found)) = kept().as_ref().filter(|_| after.is_some()) {
        if *of == key {
            return found.clone();
        }
    }
    let ids: HashMap<&str, &[i64]> = journeys
        .iter()
        .map(|j| (j.id.as_str(), j.photo_ids.as_slice()))
        .collect();
    let home = library.home().map(|h| h.1);
    // Not held any longer: choosing covers needs it too.
    let all = smriti::services::journeys::route::summaries(
        &library.dated(),
        &journeys,
        &Default::default(),
    );
    let mut found: Vec<Found> = all
        .into_iter()
        .map(|s| Found {
            trip: None,
            not: false,
            sure: sure(s.days, s.photo_count, s.km),
            near: near(&journeys, &s.id),
            cover: ids
                .get(s.id.as_str())
                .and_then(|ids| crate::story::found_cover(library, &s.id, ids, s.cover_photo_id)),
            ids: ids
                .get(s.id.as_str())
                .map(|ids| ids.iter().copied().collect())
                .unwrap_or_default(),
            title: ids
                .get(s.id.as_str())
                .and_then(|ids| crate::story::found_title(library, ids, home.as_deref()))
                .unwrap_or_else(|| match s.title.split_once(" to ") {
                    // "Home to there" is every trip: say where it went.
                    Some((_, there)) => there.to_string(),
                    None => s.title,
                }),
            id: s.id,
            start: s.start,
            end: s.end,
            days: s.days,
            photos: s.photo_count,
            km: s.km,
            sketch: s.sketch,
        })
        .collect();
    found.sort_by(|a, b| b.start.cmp(&a.start));
    *kept() = after.map(|_| (key, found.clone()));
    found
}

/// Longer, farther and with more photos: more surely a trip.
fn sure(days: i64, photos: usize, km: f64) -> f64 {
    let up_to = |n: f64, most: f64| (n / most).min(1.0);
    let sure = up_to(days as f64 - 1.0, 4.0) + up_to(photos as f64, 60.0) + up_to(km, 600.0);
    (sure * 100.0).round() / 100.0
}

/// Up to four others close enough in time to be the same trip.
fn near(all: &[Journey], id: &str) -> Vec<String> {
    let Some(this) = all.iter().find(|j| j.id == id) else {
        return Vec::new();
    };
    let mut near: Vec<&Journey> = all
        .iter()
        .filter(|j| j.id != id && answers::near(this, j))
        .collect();
    near.sort_by_key(|j| (j.start - this.start).num_seconds().abs());
    near.into_iter().take(4).map(|j| j.id.clone()).collect()
}

/// A day of a found trip, to choose where to split it.
#[derive(Serialize)]
struct FoundDay {
    date: NaiveDate,
    photos: usize,
    first: i64,
}

fn found_trip(library: &Library, id: &str) -> anyhow::Result<Journey> {
    library.journey(id).ok_or_else(|| {
        anyhow::anyhow!("That trip isn't there any more. Load the page again to carry on.")
    })
}

async fn found_days(State(app): State<App>, Path(id): Path<String>) -> Answer<Json<Vec<FoundDay>>> {
    let library = app.need_library()?;
    let days = blocking(move || {
        let trip = found_trip(&library, &id)?;
        let mut days: Vec<FoundDay> = Vec::new();
        for photo in library.photos(&trip.photo_ids)? {
            let Some(date) = photo.taken.map(|t| t.date()) else {
                continue;
            };
            match days.last_mut().filter(|d| d.date == date) {
                Some(day) => day.photos += 1,
                None => days.push(FoundDay {
                    date,
                    photos: 1,
                    first: photo.id,
                }),
            }
        }
        Ok(days)
    })
    .await?;
    Ok(Json(days))
}

/// Keep what the person said about a found trip.
async fn said(
    app: App,
    say: impl FnOnce(&Library) -> anyhow::Result<()> + Send + 'static,
) -> Answer<Json<Value>> {
    let library = app.need_library()?;
    blocking(move || say(&library)).await?;
    Ok(Json(json!({})))
}

async fn undo(State(app): State<App>) -> Answer<Json<Value>> {
    said(app, |l| l.answers.undo()).await
}

async fn not_a_trip(State(app): State<App>, Path(id): Path<String>) -> Answer<Json<Value>> {
    said(app, move |l| {
        let trip = found_trip(l, &id)?;
        l.answers.not_a_trip(&l.dated(), &trip)
    })
    .await
}

async fn a_trip(State(app): State<App>, Path(id): Path<String>) -> Answer<Json<Value>> {
    said(app, move |l| {
        let trip = found_trip(l, &id)?;
        l.answers.a_trip(&l.dated(), &trip)
    })
    .await
}

#[derive(Deserialize)]
struct Split {
    /// The first day of the second trip.
    day: NaiveDate,
}

async fn split(
    State(app): State<App>,
    Path(id): Path<String>,
    Json(split): Json<Split>,
) -> Answer<Json<Value>> {
    said(app, move |l| {
        let trip = found_trip(l, &id)?;
        l.answers.split(&l.dated(), &trip, split.day)
    })
    .await
}

#[derive(Deserialize)]
struct Join {
    with: String,
}

async fn join(
    State(app): State<App>,
    Path(id): Path<String>,
    Json(join): Json<Join>,
) -> Answer<Json<Value>> {
    said(app, move |l| {
        let (a, b) = (found_trip(l, &id)?, found_trip(l, &join.with)?);
        l.answers.join(&l.dated(), &a, &b)
    })
    .await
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
