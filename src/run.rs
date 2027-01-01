//! Starting and stopping the app.

use std::path::Path;
use std::time::Duration;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::app::{new_key, App};
use crate::paths::{write_replace, Paths};
use crate::server;

/// Where Wayleaf listens when nothing else is there ("WAYL" on a phone).
const PORT: u16 = 9295;
/// With no page open for this long, and nothing running, the app ends, so
/// the drive can be unplugged.
const IDLE: Duration = Duration::from_secs(10 * 60);

/// Left while running, so starting it again opens the same one.
#[derive(Serialize, Deserialize)]
struct Running {
    port: u16,
    key: String,
}

fn address(r: &Running) -> String {
    format!("http://127.0.0.1:{}/open?key={}", r.port, r.key)
}

/// The Wayleaf already running from this folder, if it answers.
async fn already_running(file: &Path) -> Option<Running> {
    let running: Running = serde_json::from_slice(&std::fs::read(file).ok()?).ok()?;
    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(2))
        .build()
        .ok()?;
    let ok = client
        .get(format!("http://127.0.0.1:{}/api/state", running.port))
        .header("cookie", format!("wayleaf={}", running.key))
        .send()
        .await
        .is_ok_and(|r| r.status().is_success());
    ok.then_some(running)
}

pub struct Options {
    /// Open the browser at the app.
    pub browser: bool,
    pub port: Option<u16>,
}

pub async fn run(options: Options) -> Result<()> {
    let paths = Paths::detect();
    paths.create().with_context(|| {
        format!(
            "Wayleaf can't write to {}. Is the drive full or write-protected?",
            paths.data.display()
        )
    })?;
    let file = paths.data.join("running.json");
    if let Some(running) = already_running(&file).await {
        if options.browser {
            open_browser(&address(&running));
        }
        return Ok(());
    }

    let app = App::new(paths, new_key())?;
    let listener = server::listen(options.port.unwrap_or(PORT)).await?;
    let running = Running {
        port: listener.local_addr()?.port(),
        key: app.key.clone(),
    };
    write_replace(&file, &serde_json::to_vec(&running)?)?;
    println!("Wayleaf is at {}", address(&running));

    let reopened = app.clone();
    tokio::task::spawn_blocking(move || reopened.reopen()).await?;
    app.maybe_backfill_places();
    app.follow_line();
    if app.settings().share {
        if let Err(e) = app.open_door().await {
            tracing::warn!("{e:#}");
        }
    }
    if options.browser {
        open_browser(&address(&running));
    }

    let ending = app.clone();
    let end = async move {
        let idle = async {
            loop {
                tokio::time::sleep(Duration::from_secs(20)).await;
                if ending.idle_for().is_some_and(|t| t > IDLE) {
                    tracing::info!("no page open for a while: ending");
                    break;
                }
            }
        };
        tokio::select! {
            _ = ending.quit.notified() => {}
            _ = tokio::signal::ctrl_c() => {}
            _ = idle => {}
        }
        // Lets the answer to "quit" out first.
        tokio::time::sleep(Duration::from_millis(200)).await;
    };
    let serving = axum::serve(listener, server::router(app.clone()));
    // Not a graceful shutdown: open pages hold their event stream forever.
    tokio::select! {
        served = serving => served?,
        _ = end => {}
    }
    app.close();
    let _ = std::fs::remove_file(&file);
    Ok(())
}

fn open_browser(address: &str) {
    if let Err(e) = open::that_detached(address) {
        tracing::warn!("the browser didn't open: {e}");
    }
}
