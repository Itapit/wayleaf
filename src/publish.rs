//! From a trip to an address: build, send, check, and keep the home site
//! in step.

use anyhow::{Context, Result};
use chrono::Utc;
use serde::Serialize;

use crate::app::App;
use crate::jobs::{Event, Handle};
use crate::secrets::Secret;
use crate::site::{self, Home};
use crate::trips::{slug, Published, Trip};
use crate::vercel::Vercel;

/// What came of it, for the person.
#[derive(Debug, Clone, Serialize)]
pub struct Out {
    pub url: String,
    /// Whether others can open it; `None` when that couldn't be checked.
    pub open: Option<bool>,
}

fn vercel(app: &App) -> Result<Vercel> {
    let token = app
        .secrets
        .get(Secret::Vercel)
        .context("Add your Vercel token in Settings first")?;
    Vercel::new(&app.vercel_api, &token, &app.settings().vercel_team)
}

/// Said before a job starts rather than as one that failed.
pub fn ready(app: &App) -> Result<()> {
    vercel(app).map(|_| ())
}

async fn build(app: &App, id: &str, job: &Handle) -> Result<Trip> {
    let (app, id, job) = (app.clone(), id.to_string(), job.clone());
    tokio::task::spawn_blocking(move || site::build_and_note(&app, &id, &job)).await?
}

pub async fn trip(app: &App, id: &str, job: &Handle) -> Result<Out> {
    let vercel = vercel(app)?;
    let mut trip = build(app, id, job).await?;
    let dir = site::folder(&app.paths.trips, id);
    let name = match slug(&trip.title).as_str() {
        "" => trip.id.clone(),
        name => name.to_string(),
    };
    // The page names its own address, for the picture in chats. The first
    // time that is only known once it is up, so it goes up twice.
    for _ in 0..2 {
        let before = trip.published.clone();
        let placed = vercel
            .publish(
                &dir,
                &name,
                before.as_ref().map(|p| p.project.as_str()),
                job,
            )
            .await?;
        let rev = trip.built.as_ref().map_or(trip.rev, |b| b.rev);
        let published = Published {
            at: Utc::now(),
            rev,
            project: placed.project,
            url: placed.url.clone(),
        };
        app.trips.note(id, |t| t.published = Some(published))?;
        app.jobs.send(Event::Trip { id: id.to_string() });
        if before.is_some_and(|b| b.url == placed.url) {
            break;
        }
        trip = build(app, id, job).await?;
    }
    let url = trip.published.context("It was just published")?.url;
    let open = vercel.is_open(&url).await;
    if app.settings().home_project.is_some() {
        // The trip is up either way.
        if let Err(e) = home(app, job).await {
            tracing::warn!("home site: {e:#}");
        }
    }
    Ok(Out { url, open })
}

pub async fn home(app: &App, job: &Handle) -> Result<Out> {
    let vercel = vercel(app)?;
    let title = app.settings().home_title;
    let name = match slug(&title).as_str() {
        "" => "our-trips".to_string(),
        name => name.to_string(),
    };
    loop {
        let settings = app.settings();
        let own = app.clone();
        job.step("Making the home site", 0, 0);
        tokio::task::spawn_blocking(move || {
            site::build_home(
                &own.paths.trips,
                &own.trips.all(),
                &own.settings().home_title,
                Home::Published,
                own.settings().home_url.as_deref(),
            )
        })
        .await??;
        let placed = vercel
            .publish(
                &Home::Published.folder(&app.paths.trips),
                &name,
                settings.home_project.as_deref(),
                job,
            )
            .await?;
        let known = settings.home_url.as_deref() == Some(placed.url.as_str());
        app.change_settings(|s| {
            s.home_project = Some(placed.project.clone());
            s.home_url = Some(placed.url.clone());
        })?;
        if known {
            let open = vercel.is_open(&placed.url).await;
            return Ok(Out {
                url: placed.url,
                open,
            });
        }
    }
}

/// Take a trip off the web. Its site stays here.
pub async fn take_down(app: &App, id: &str, job: &Handle) -> Result<()> {
    let vercel = vercel(app)?;
    let Some(published) = app.trips.load(id)?.published else {
        return Ok(());
    };
    job.step("Taking the site down", 0, 0);
    vercel.remove(&published.project).await?;
    app.trips.note(id, |t| t.published = None)?;
    app.jobs.send(Event::Trip { id: id.to_string() });
    if app.settings().home_project.is_some() {
        home(app, job).await?;
    }
    Ok(())
}
