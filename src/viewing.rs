//! Wayleaf as other devices at home get it: to look at, and nothing else.
//!
//! What they may ask is the list in `api/view.rs`. Everything that changes
//! something isn't refused here, it isn't here at all.

use std::net::{Ipv4Addr, SocketAddr};

use axum::body::Body;
use axum::extract::{ConnectInfo, Request, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Extension, Json, Router};
use futures::StreamExt;
use serde::Deserialize;

use crate::api::{self, ApiError};
use crate::app::App;
use crate::devices::{at_home, called, shut_out, Refused};
use crate::server;

const COOKIE: &str = "wayleaf-device";
/// As long as browsers keep one. Each visit starts it again.
const KEPT: u32 = 400 * 24 * 60 * 60;

pub fn router(app: App) -> Router {
    let inside = Router::new()
        .nest("/api", api::view::routes())
        .route("/site/{*path}", axum::routing::get(api::view::site))
        .route_layer(middleware::from_fn_with_state(app.clone(), known));
    Router::new()
        .route("/api/pair", post(pair))
        .merge(inside)
        // The app's pages hold nothing of the person's.
        .fallback(page)
        .layer(middleware::from_fn(guard))
        .with_state(app)
}

/// An address in numbers, or the computer's own name. A name like those on
/// the internet could be someone's that was pointed here.
fn by_address(host: &str) -> bool {
    let name = host.rsplit_once(':').map_or(host, |(name, _)| name);
    !name.is_empty()
        && (name.parse::<Ipv4Addr>().is_ok() || !name.contains('.') || name.ends_with(".local"))
}

async fn guard(
    from: Option<Extension<ConnectInfo<SocketAddr>>>,
    request: Request,
    next: Next,
) -> Response {
    let near = from.is_some_and(|Extension(ConnectInfo(from))| match from {
        SocketAddr::V4(from) => at_home(*from.ip()),
        SocketAddr::V6(_) => false,
    });
    let host = request.headers().get(header::HOST);
    if !near || !host.and_then(|h| h.to_str().ok()).is_some_and(by_address) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let mut response = next.run(request).await;
    server::protect(response.headers_mut());
    response
}

fn refused(text: &str) -> Response {
    let error = Json(serde_json::json!({ "error": text }));
    (StatusCode::UNAUTHORIZED, error).into_response()
}

/// Only for devices on the list.
async fn known(State(app): State<App>, request: Request, next: Next) -> Response {
    let key = server::cookie(request.headers(), COOKIE).map(str::to_string);
    let Some(key) = key.filter(|key| app.devices.may_look(key)) else {
        return refused("This device isn't on the list yet.");
    };
    let response = next.run(request).await;
    let kind = response.headers().get(header::CONTENT_TYPE);
    let long = kind
        .and_then(|k| k.to_str().ok())
        .is_some_and(|k| k.starts_with("video/") || k.starts_with("text/event-stream"));
    if !long {
        return response;
    }
    // These can go on for long, and end at once when the device is removed.
    let (head, body) = response.into_parts();
    let until = Box::pin(shut_out(app, key));
    let body = Body::from_stream(body.into_data_stream().take_until(until));
    Response::from_parts(head, body)
}

fn remember(key: &str) -> HeaderValue {
    // Lax: a link to Wayleaf in a message opens it too.
    format!("{COOKIE}={key}; Path=/; Max-Age={KEPT}; HttpOnly; SameSite=Lax")
        .parse()
        .expect("a key is letters and digits")
}

async fn page(State(app): State<App>, request: Request) -> Response {
    let path = request.uri().path();
    if path.starts_with("/api/") || path.starts_with("/site/") {
        return ApiError::missing("That").into_response();
    }
    let key = server::cookie(request.headers(), COOKIE)
        .filter(|key| app.devices.may_look(key))
        .map(remember);
    let mut response = server::page(request).await;
    if let Some(cookie) = key {
        response.headers_mut().insert(header::SET_COOKIE, cookie);
    }
    response
}

#[derive(Deserialize)]
struct Pair {
    code: String,
}

async fn pair(State(app): State<App>, headers: HeaderMap, Json(pair): Json<Pair>) -> Response {
    let browser = headers.get(header::USER_AGENT);
    let name = called(browser.and_then(|b| b.to_str().ok()).unwrap_or(""));
    let code: String = pair.code.chars().filter(char::is_ascii_digit).collect();
    match api::blocking(move || app.add_device(&code, name)).await {
        Ok(Ok(key)) => ([(header::SET_COOKIE, remember(&key))], Json(())).into_response(),
        Ok(Err(Refused::Wrong)) => refused("That isn't the code. Try again."),
        Ok(Err(Refused::NoCode)) => {
            refused("That code is over. Press Add a device on the main computer for a new one.")
        }
        Err(e) => ApiError::from(e).into_response(),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_addresses_at_home_are_answered() {
        for host in ["192.168.1.20:9296", "10.0.0.4", "MY-PC:9296", "my-pc.local"] {
            assert!(super::by_address(host), "{host}");
        }
        for host in ["evil.example:9296", "192.168.1.20.evil.example", "", ":80"] {
            assert!(!super::by_address(host), "{host}");
        }
    }
}
