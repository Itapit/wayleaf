//! Models, captions, and settings.

use axum::extract::{Path, State};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};

use super::{blocking, Answer};
use crate::ai::captions::Writer;
use crate::ai::card;
use crate::ai::local::{self, Computer, Local, Size};
use crate::ai::{self};
use crate::app::App;
use crate::jobs::{Event, Job};

pub fn routes() -> Router<App> {
    Router::new()
        .route("/settings", get(settings).put(change))
        .route("/ai/install", post(install))
        .route("/ai/unused", delete(tidy))
        .route("/trips/{id}/captions", post(captions))
}

async fn settings(State(app): State<App>) -> Answer<Json<Value>> {
    let out = blocking(move || {
        let s = app.settings();
        Ok(json!({
            "home_title": s.home_title,
            "site_budget_mb": s.site_budget_mb,
            "language": s.language,
            "models": ai::models(&app.paths, &s),
            "caption_model": s.caption_model,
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
            s.site_budget_mb = mb.clamp(5, 1000);
        }
        if let Some(language) = to.language.map(|l| plain(l, 30)).filter(|l| !l.is_empty()) {
            s.language = language;
        }
        match to.caption_model {
            Some(Choice::Automatic) => s.caption_model = None,
            Some(Choice::Size(size)) => s.caption_model = Some(size),
            None => {}
        }
    })?;
    settings(State(app)).await
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum What {
    Eye,
    Pen,
    /// What uses the graphics card.
    Card,
}

#[derive(Deserialize)]
struct Install {
    what: What,
    /// Of the caption model; without it, the one in use here.
    size: Option<Size>,
}

fn size_here(app: &App) -> Size {
    let s = app.settings();
    local::size(
        &app.paths,
        &Computer::here(&app.paths),
        s.caption_model,
        &s.language,
    )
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
        What::Card => "card",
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
                let computer = Computer::here(&own.paths);
                local::install(&own.paths, &computer, size, &settings.language, &job).await?;
            }
            What::Card => card::install(&own.paths, &job).await?,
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
#[serde(rename_all = "snake_case")]
enum With {
    Local,
}

#[derive(Deserialize)]
struct Write {
    #[serde(rename = "with")]
    _with: With,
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
    if !local::ready(&app.paths, size_here(&app), &settings.language) {
        return Err(anyhow::anyhow!("Install the caption model in Settings first").into());
    }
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
            let write = async || {
                let chosen = std::sync::Mutex::new(None);
                let pen = async || {
                    let (pen, size) =
                        local::wake(&own.paths, settings.caption_model, &settings.language, &job)
                            .await?;
                    *chosen.lock().unwrap() = Some(size);
                    Ok(pen)
                };
                let tongue = async || {
                    let size = *chosen.lock().unwrap();
                    let size = size.unwrap_or_else(|| size_here(&own));
                    Local::tongue(&own.paths, size, &job).await
                };
                writer.with_local(&library, pen, tongue, &job).await
            };
            let fine = !card::has_failed();
            let written = match write().await {
                // The graphics card gave up halfway. What is written stays, and
                // the processor does the rest.
                Err(e) if fine && card::has_failed() => {
                    job.check()?;
                    tracing::warn!("the graphics card stopped, so the processor goes on: {e:#}");
                    write().await?
                }
                written => written?,
            };
            Ok(Some(json!({ "written": written })))
        },
    )))
}
