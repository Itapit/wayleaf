//! Models, captions, and settings.

use axum::extract::{Path, State};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};

use super::{blocking, Answer};
use crate::ai::captions::{With, Writer};
use crate::ai::claude::Claude;
use crate::ai::local::{self, Local};
use crate::ai::{self};
use crate::app::App;
use crate::jobs::{Event, Job};
use crate::secrets::{Kept, Secret};
use crate::trips::{External, Trip};

pub fn routes() -> Router<App> {
    Router::new()
        .route("/settings", get(settings).put(change))
        .route("/ai/install", post(install))
        .route("/keys/{which}", put(key).delete(forget))
        .route("/trips/{id}/captions", post(captions))
        .route("/trips/{id}/external", put(external))
}

async fn settings(State(app): State<App>) -> Answer<Json<Value>> {
    let out = blocking(move || {
        let s = app.settings();
        Ok(json!({
            "home_title": s.home_title,
            "site_budget_mb": s.site_budget_mb,
            "language": s.language,
            "external_model": s.external_model,
            "vercel_team": s.vercel_team,
            "models": ai::models(&app.paths),
            // Whether there is one; never the key itself.
            "claude": app.secrets.get(Secret::Claude).is_some(),
            "vercel": app.secrets.get(Secret::Vercel).is_some(),
        }))
    })
    .await?;
    Ok(Json(out))
}

#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
#[derive(Default)]
struct Change {
    home_title: Option<String>,
    site_budget_mb: Option<u32>,
    language: Option<String>,
    external_model: Option<String>,
    vercel_team: Option<String>,
}

async fn change(State(app): State<App>, Json(to): Json<Change>) -> Answer<Json<Value>> {
    let plain = |s: String, most: usize| s.trim().chars().take(most).collect::<String>();
    app.change_settings(|s| {
        if let Some(title) = to
            .home_title
            .map(|t| plain(t, 80))
            .filter(|t| !t.is_empty())
        {
            s.home_title = title;
        }
        if let Some(mb) = to.site_budget_mb {
            s.site_budget_mb = mb.clamp(5, 100);
        }
        if let Some(language) = to.language.map(|l| plain(l, 30)).filter(|l| !l.is_empty()) {
            s.language = language;
        }
        if let Some(model) = to
            .external_model
            .map(|m| plain(m, 60))
            .filter(|m| !m.is_empty())
        {
            s.external_model = model;
        }
        if let Some(team) = to.vercel_team {
            s.vercel_team = plain(team, 80);
        }
    })?;
    settings(State(app)).await
}

fn secret(which: &str) -> anyhow::Result<Secret> {
    match which {
        "claude" => Ok(Secret::Claude),
        "vercel" => Ok(Secret::Vercel),
        _ => anyhow::bail!("There's no such key"),
    }
}

#[derive(Deserialize)]
struct Key {
    key: String,
}

async fn key(
    State(app): State<App>,
    Path(which): Path<String>,
    Json(given): Json<Key>,
) -> Answer<Json<Value>> {
    let which = secret(&which)?;
    let kept = blocking(move || app.secrets.set(which, &given.key)).await?;
    Ok(Json(json!({ "stored": kept == Kept::Stored })))
}

async fn forget(State(app): State<App>, Path(which): Path<String>) -> Answer<Json<Value>> {
    let which = secret(&which)?;
    blocking(move || app.secrets.forget(which)).await?;
    Ok(Json(json!({})))
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum What {
    Eye,
    Pen,
}

#[derive(Deserialize)]
struct Install {
    what: What,
}

async fn install(State(app): State<App>, Json(install): Json<Install>) -> Answer<Json<Job>> {
    let kind = match install.what {
        What::Eye => "eye",
        What::Pen => "pen",
    };
    let own = app.clone();
    Ok(Json(app.jobs.start(kind, None, move |job| async move {
        match install.what {
            What::Pen => local::install(&own.paths, &job).await?,
            What::Eye => {
                ai::install_eye(&job).await?;
                if let Some(library) = own.library() {
                    tokio::task::spawn_blocking(move || library.look(&job)).await??;
                    own.jobs.send(Event::Library);
                }
            }
        }
        Ok(None)
    })))
}

#[derive(Deserialize)]
struct Write {
    with: With,
}

async fn captions(
    State(app): State<App>,
    Path(id): Path<String>,
    Json(write): Json<Write>,
) -> Answer<Json<Job>> {
    let library = app.need_library()?;
    let trip = app.trips.load(&id)?;
    // Said now rather than as a failed job.
    let claude = match write.with {
        With::Claude => {
            if !trip.external.allowed {
                return Err(anyhow::anyhow!("Claude is off for this trip").into());
            }
            let Some(key) = app.secrets.get(Secret::Claude) else {
                return Err(anyhow::anyhow!("Add your Claude key in Settings first").into());
            };
            Some(Claude::new(&key, &app.settings().external_model)?)
        }
        With::Local if !local::ready(&app.paths) => {
            return Err(anyhow::anyhow!("Install the caption model in Settings first").into());
        }
        _ => None,
    };
    let own = app.clone();
    Ok(Json(app.jobs.start(
        "captions",
        Some(id.clone()),
        move |job| async move {
            let writer = Writer {
                language: own.settings().language,
                app: own.clone(),
                trip: id,
            };
            let written = match (write.with, claude) {
                (With::Claude, Some(claude)) => writer.with_claude(&library, &claude, &job).await?,
                (With::Local, _) => {
                    let model = Local::start(&own.paths, &job).await?;
                    writer.with_local(&library, &model, &job).await?
                }
                _ => blocking(move || writer.with_facts(&library)).await?,
            };
            Ok(Some(json!({ "written": written })))
        },
    )))
}

/// Whether Claude may help with this trip, and with which photos.
async fn external(
    State(app): State<App>,
    Path(id): Path<String>,
    Json(mut leave): Json<External>,
) -> Answer<Json<Trip>> {
    let trip = blocking(move || {
        let trip = app.trips.change(&id, None, |trip| {
            leave.approved.retain(|p| trip.photo(*p).is_some());
            leave.approved.sort_unstable();
            leave.approved.dedup();
            if !leave.allowed {
                // Switching it off takes back every yes.
                leave.approved.clear();
            }
            trip.external = leave;
            Ok(())
        })?;
        app.jobs.send(Event::Trip { id });
        Ok(trip)
    })
    .await?;
    Ok(Json(trip))
}
