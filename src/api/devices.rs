//! Letting other devices look, from this computer's own page only.

use axum::extract::{Path, State};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};

use super::{blocking, Answer};
use crate::app::App;
use crate::devices::{addresses, Shown};

pub fn routes() -> Router<App> {
    Router::new()
        .route("/devices", get(devices).put(change))
        .route("/devices/code", post(code).delete(no_code))
        .route("/devices/{id}", delete(remove))
}

#[derive(Serialize)]
struct Sharing {
    on: bool,
    port: Option<u16>,
    /// What to open on the other devices, the likeliest first.
    addresses: Vec<String>,
    devices: Vec<Shown>,
    /// To type on a new one.
    code: Option<String>,
}

async fn devices(State(app): State<App>) -> Answer<Json<Sharing>> {
    let port = app.devices.port();
    Ok(Json(Sharing {
        on: port.is_some(),
        port,
        addresses: match port {
            Some(port) => {
                blocking(move || {
                    Ok(addresses()
                        .iter()
                        .map(|ip| format!("http://{ip}:{port}"))
                        .collect())
                })
                .await?
            }
            None => Vec::new(),
        },
        devices: app.devices.shown(),
        code: app.devices.code(),
    }))
}

#[derive(Deserialize)]
struct Change {
    on: bool,
}

async fn change(State(app): State<App>, Json(to): Json<Change>) -> Answer<Json<Sharing>> {
    app.share(to.on).await?;
    devices(State(app)).await
}

async fn code(State(app): State<App>) -> Answer<Json<Sharing>> {
    app.devices.new_code();
    devices(State(app)).await
}

async fn no_code(State(app): State<App>) -> Answer<Json<Sharing>> {
    app.devices.forget_code();
    devices(State(app)).await
}

async fn remove(State(app): State<App>, Path(id): Path<u32>) -> Answer<Json<Sharing>> {
    let own = app.clone();
    blocking(move || own.devices.remove(id)).await?;
    devices(State(app)).await
}
