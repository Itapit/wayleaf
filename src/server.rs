//! The local web server: the app's pages, and who may talk to it.
//!
//! It listens on 127.0.0.1 only. A website open in the same browser could
//! still send requests there, so each start makes a new key; the address the
//! app opens carries it, it becomes a cookie no other site can send, and
//! everything without it is refused. The `Host` check stops a site whose
//! name was pointed at 127.0.0.1. Other devices get a server of their own, to
//! look at only: see `viewing.rs`.

use std::net::SocketAddr;

use axum::body::Body;
use axum::extract::{Query, Request, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum::routing::get;
use axum::Router;
use rust_embed::RustEmbed;
use serde::Deserialize;

use crate::api;
use crate::app::App;

const COOKIE: &str = "wayleaf";

#[derive(RustEmbed)]
#[folder = "ui/dist"]
#[allow_missing = true]
struct Ui;

pub fn router(app: App) -> Router {
    Router::new()
        .nest(
            "/api",
            api::router().layer(middleware::from_fn_with_state(
                app.clone(),
                api::only_of_this_folder,
            )),
        )
        .route("/open", get(open))
        .route("/site/{*path}", get(api::sites::file))
        .fallback(page)
        .layer(middleware::from_fn_with_state(app.clone(), guard))
        .with_state(app)
}

fn local(host: &str) -> bool {
    let name = host.rsplit_once(':').map_or(host, |(name, _)| name);
    matches!(name, "127.0.0.1" | "localhost")
}

/// What the browser sent back of the cookie with this name.
pub fn cookie<'a>(headers: &'a HeaderMap, called: &str) -> Option<&'a str> {
    cookies(headers).find_map(|(name, value)| (name == called).then_some(value))
}

fn cookies(headers: &HeaderMap) -> impl Iterator<Item = (&str, &str)> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
}

fn has_key(headers: &HeaderMap, key: &str) -> bool {
    cookies(headers).any(|(name, value)| name == COOKIE && value == key)
}

async fn guard(State(app): State<App>, request: Request, next: Next) -> Response {
    let headers = request.headers();
    let host = headers
        .get(header::HOST)
        .and_then(|h| h.to_str().ok())
        .unwrap_or("");
    if !local(host) {
        return StatusCode::FORBIDDEN.into_response();
    }
    if request.uri().path() != "/open" && !has_key(headers, &app.key) {
        let text = "Open Wayleaf from its icon: this page belongs to an earlier start.";
        return if request.uri().path().starts_with("/api") {
            (
                StatusCode::FORBIDDEN,
                axum::Json(serde_json::json!({ "error": text })),
            )
                .into_response()
        } else {
            (
                StatusCode::FORBIDDEN,
                Html(format!(
                    "<!doctype html><meta charset=utf-8><title>Wayleaf</title>\
                     <body style=\"font:18px/1.5 system-ui;margin:20vh auto;max-width:28em;padding:0 1em\">{text}"
                )),
            )
                .into_response()
        };
    }
    let mut response = next.run(request).await;
    protect(response.headers_mut());
    response
}

/// What browsers may do with an answer.
pub fn protect(headers: &mut HeaderMap) {
    headers.insert(header::X_CONTENT_TYPE_OPTIONS, "nosniff".parse().unwrap());
    headers.insert(header::REFERRER_POLICY, "same-origin".parse().unwrap());
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        // Nothing the app or a preview shows is fetched from the internet.
        "default-src 'self'; img-src 'self' data: blob:; style-src 'self' 'unsafe-inline'; \
         script-src 'self'; frame-ancestors 'self'; base-uri 'none'; form-action 'self'"
            .parse()
            .unwrap(),
    );
}

#[derive(Deserialize)]
struct Key {
    key: String,
}

async fn open(State(app): State<App>, Query(given): Query<Key>) -> Response {
    if given.key != app.key {
        return StatusCode::FORBIDDEN.into_response();
    }
    let cookie = format!("{COOKIE}={}; Path=/; HttpOnly; SameSite=Strict", app.key);
    ([(header::SET_COOKIE, cookie)], Redirect::to("/")).into_response()
}

pub async fn page(request: Request) -> Response {
    let path = request.uri().path().trim_start_matches('/');
    let (file, name) = match Ui::get(path) {
        Some(file) if !path.is_empty() => (file, path),
        // The app's own addresses (/trip/...) are all the one page.
        _ if path
            .rsplit('/')
            .next()
            .is_some_and(|last| last.contains('.')) =>
        {
            return StatusCode::NOT_FOUND.into_response()
        }
        _ => match Ui::get("index.html") {
            Some(file) => (file, "index.html"),
            None => {
                return Html("The app's pages weren't built: run `npm run build` in ui/.")
                    .into_response()
            }
        },
    };
    let cache = if name.starts_with("assets/") {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    };
    (
        [
            (header::CONTENT_TYPE, content_type(name)),
            (header::CACHE_CONTROL, cache),
        ],
        Body::from(file.data),
    )
        .into_response()
}

pub fn content_type(name: &str) -> &'static str {
    match name.rsplit('.').next().unwrap_or("") {
        "html" => "text/html; charset=utf-8",
        "js" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" => "application/json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "ico" => "image/x-icon",
        "woff2" => "font/woff2",
        "txt" => "text/plain; charset=utf-8",
        "pdf" => "application/pdf",
        _ => "application/octet-stream",
    }
}

/// Listen on this computer only: the usual port, or any free one.
pub async fn listen(preferred: u16) -> std::io::Result<tokio::net::TcpListener> {
    let at = |port| SocketAddr::from(([127, 0, 0, 1], port));
    match tokio::net::TcpListener::bind(at(preferred)).await {
        Ok(listener) => Ok(listener),
        Err(_) => tokio::net::TcpListener::bind(at(0)).await,
    }
}
