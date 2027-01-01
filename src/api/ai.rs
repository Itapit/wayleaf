//! Models, captions, and settings.

use axum::extract::{Path, State};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};

use super::{blocking, Answer};
use crate::ai::card;
use crate::ai::local::{self, Computer, Size};
use crate::ai::run::{ready, size_here};
use crate::ai::{self};
use crate::app::App;
use crate::film;
use crate::jobs::{Event, Job};
use crate::making::Status;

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
            "offer_captions": s.offer_captions,
            "offer_videos": s.offer_videos,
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
    offer_captions: Option<bool>,
    offer_videos: Option<bool>,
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
        if let Some(offer) = to.offer_captions {
            s.offer_captions = offer;
        }
        if let Some(offer) = to.offer_videos {
            s.offer_videos = offer;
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
    /// What makes the small copies of videos.
    Film,
}

#[derive(Deserialize)]
struct Install {
    what: What,
    /// Of the caption model; without it, the one in use here.
    size: Option<Size>,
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
        What::Film => "film",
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
            What::Film => {
                film::install(&own.paths, &job).await?;
                tokio::task::spawn_blocking(move || own.films_can_be_made()).await?;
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

/// Put a trip or a photo in the line to have captions written.
async fn captions(
    State(app): State<App>,
    Path(id): Path<String>,
    Json(write): Json<Write>,
) -> Answer<Json<Status>> {
    app.need_library()?;
    let trip = app.trips.load(&id)?;
    let mut one = None;
    if let Some(photo_id) = write.photo {
        let Some(p) = trip.photo(photo_id) else {
            return Err(anyhow::anyhow!("That photo isn't in this trip").into());
        };
        if p.missing {
            return Err(anyhow::anyhow!("That photo isn't in the photo folder right now").into());
        }
        if p.is_video() {
            return Err(anyhow::anyhow!("Wayleaf writes captions for photos only").into());
        }
        if !p.caption.is_empty() && p.caption_by == Some(crate::trips::By::You) {
            return Err(anyhow::anyhow!(
                "Clear your own caption first to let Wayleaf write a new one"
            )
            .into());
        }
        one = Some(p.photo.hash.clone());
    }
    if !ready(&app) {
        return Err(anyhow::anyhow!("Install the caption model in Settings first").into());
    }
    match one {
        Some(photo) => app.write_caption(&id, &photo),
        None => app.write_captions(&id, write.rewrite),
    }
    Ok(Json(app.making.status()))
}
