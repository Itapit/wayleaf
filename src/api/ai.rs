//! Models, captions, and settings.

use axum::extract::{Path, State};
use axum::routing::{delete, get, post, put};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};

use super::{blocking, Answer};
use crate::ai::captions::{With, Writer};
use crate::ai::claude::Claude;
use crate::ai::local::{self, Computer, Local, Size};
use crate::ai::{self};
use crate::app::App;
use crate::jobs::{Event, Job};
use crate::secrets::{Kept, Secret};
use crate::trips::{External, Trip};

pub fn routes() -> Router<App> {
    Router::new()
        .route("/settings", get(settings).put(change))
        .route("/ai/install", post(install))
        .route("/ai/unused", delete(tidy))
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
            "models": ai::models(&app.paths, &s),
            "caption_model": s.caption_model,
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
    caption_model: Option<Choice>,
}

/// Which caption model: one size on every computer, or what fits.
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Choice {
    Automatic,
    #[serde(untagged)]
    Size(Size),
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
        match to.caption_model {
            Some(Choice::Automatic) => s.caption_model = None,
            Some(Choice::Size(size)) => s.caption_model = Some(size),
            None => {}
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
    /// Of the caption model; without it, the one in use here.
    size: Option<Size>,
}

fn size_here(app: &App) -> Size {
    let s = app.settings();
    local::size(&app.paths, &Computer::here(), s.caption_model, &s.language)
}

/// Remove the caption models this computer doesn't use.
async fn tidy(State(app): State<App>) -> Answer<Json<Value>> {
    if app.jobs.running("pen") || app.jobs.running("captions") {
        return Err(anyhow::anyhow!("Wait until the models are done, then try again").into());
    }
    let own = app.clone();
    blocking(move || local::remove_unused(&own.paths, size_here(&own))).await?;
    settings(State(app)).await
}

async fn install(State(app): State<App>, Json(install): Json<Install>) -> Answer<Json<Job>> {
    let kind = match install.what {
        What::Eye => "eye",
        What::Pen => "pen",
    };
    let own = app.clone();
    Ok(Json(app.jobs.start(kind, None, move |job| async move {
        match install.what {
            What::Pen => {
                let settings = own.settings();
                let size = match install.size {
                    Some(size) => size,
                    None => size_here(&own),
                };
                local::install(&own.paths, size, &settings.language, &job).await?;
            }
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
    /// Target a single photo to write or rewrite its caption.
    #[serde(default)]
    photo: Option<i64>,
    /// Also rewrite photos that already have a model-written caption.
    #[serde(default)]
    rewrite: bool,
}

async fn captions(
    State(app): State<App>,
    Path(id): Path<String>,
    Json(write): Json<Write>,
) -> Answer<Json<Job>> {
    if app.jobs.running("captions") {
        return Err(anyhow::anyhow!("Wait for captions to finish first").into());
    }
    let library = app.need_library()?;
    let trip = app.trips.load(&id)?;
    let settings = app.settings();
    if let Some(photo_id) = write.photo {
        let Some(p) = trip.photo(photo_id) else {
            return Err(anyhow::anyhow!("That photo isn't in this trip").into());
        };
        if p.missing {
            return Err(anyhow::anyhow!("That photo isn't in the photo folder right now").into());
        }
        if !p.caption.is_empty() && p.caption_by == Some(crate::trips::By::You) {
            return Err(anyhow::anyhow!(
                "Clear your own caption first to let Wayleaf write a new one"
            )
            .into());
        }
    }
    // Said now rather than as a failed job.
    let claude = match write.with {
        With::Claude => {
            if !trip.external.allowed {
                return Err(anyhow::anyhow!("Claude is off for this trip").into());
            }
            if let Some(photo_id) = write.photo {
                if !trip.external.approved.contains(&photo_id) {
                    return Err(anyhow::anyhow!("Approve this photo for Claude first").into());
                }
            }
            let Some(key) = app.secrets.get(Secret::Claude) else {
                return Err(anyhow::anyhow!("Add your Claude key in Settings first").into());
            };
            Some(Claude::new(&key, &settings.external_model)?)
        }
        With::Local if !local::ready(&app.paths, size_here(&app), &settings.language) => {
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
                language: settings.language.clone(),
                app: own.clone(),
                trip: id,
                photo: write.photo,
                rewrite: write.rewrite,
            };
            let written = match (write.with, claude) {
                (With::Claude, Some(claude)) => writer.with_claude(&library, &claude, &job).await?,
                (With::Local, _) => {
                    let chosen = std::sync::Arc::new(std::sync::Mutex::new(None));
                    let chosen_pen = chosen.clone();
                    let pen = async || {
                        let (pen, size) = local::wake(
                            &own.paths,
                            settings.caption_model,
                            &settings.language,
                            &job,
                        )
                        .await?;
                        *chosen_pen.lock().unwrap() = Some(size);
                        Ok(pen)
                    };
                    let tongue = async || {
                        let size = chosen.lock().unwrap().unwrap_or_else(|| size_here(&own));
                        Local::tongue(&own.paths, size, &job).await
                    };
                    writer.with_local(&library, pen, tongue, &job).await?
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
