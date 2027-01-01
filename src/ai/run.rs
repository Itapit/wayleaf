//! The captions job: waking the models that fit this computer, and writing a
//! trip's captions with them.

use std::sync::Mutex;
use std::time::Duration;

use anyhow::Result;
use serde_json::json;

use super::captions::Writer;
use super::card;
use super::local::{self, Computer, Local, Size};
use super::special::Finder;
use crate::app::App;
use crate::jobs::{Handle, Job};

/// The size of caption model in use on this computer.
pub fn size_here(app: &App) -> Size {
    let s = app.settings();
    local::size(
        &app.paths,
        &Computer::here(&app.paths),
        s.caption_model,
        &s.language,
    )
}

/// Whether captions can be written here now.
pub fn ready(app: &App) -> bool {
    local::ready(&app.paths, size_here(app), &app.settings().language)
}

/// Write a trip's captions, or one photo's. Only the line of trips
/// (`making.rs`) starts this, so there is never more than one.
pub fn start(app: &App, trip: &str, photo: Option<i64>, rewrite: bool) -> Job {
    let own = app.clone();
    let id = trip.to_string();
    app.jobs
        .start("captions", Some(trip.into()), move |job| async move {
            let writer = Writer {
                language: own.settings().language,
                app: own,
                trip: id,
                photo,
                rewrite,
            };
            let written = tokio::select! {
                written = write(&writer, &job) => written?,
                // An answer can take a minute. Letting go of the model ends it.
                () = stopped(&job) => anyhow::bail!("Stopped"),
            };
            Ok(Some(json!({ "written": written })))
        })
}

async fn stopped(job: &Handle) {
    while !job.stopped() {
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

async fn write(writer: &Writer, job: &Handle) -> Result<usize> {
    match once(writer, job).await {
        // The graphics card gave up halfway. What is written stays, and the
        // processor does the rest.
        Err(e) if card::has_stopped() => {
            job.check()?;
            tracing::warn!("the graphics card stopped, so the processor goes on: {e:#}");
            once(writer, job).await
        }
        written => written,
    }
}

async fn once(writer: &Writer, job: &Handle) -> Result<usize> {
    let app = &writer.app;
    let library = app.need_library()?;
    let chosen = Mutex::new(None);
    let pen = async || {
        let size = app.settings().caption_model;
        let (pen, size) = local::wake(&app.paths, size, &writer.language, job).await?;
        *chosen.lock().unwrap_or_else(|e| e.into_inner()) = Some(size);
        Ok(pen)
    };
    let tongue = async || {
        let size = *chosen.lock().unwrap_or_else(|e| e.into_inner());
        let size = size.unwrap_or_else(|| size_here(app));
        Local::tongue(&app.paths, size, job).await
    };
    let written = writer.with_local(&library, pen, tongue, job).await?;
    if writer.photo.is_none() {
        let finder = Finder {
            app: app.clone(),
            trip: writer.trip.clone(),
            language: writer.language.clone(),
            again: writer.rewrite,
        };
        finder.with_local(pen, tongue, job).await?;
    }
    Ok(written)
}
