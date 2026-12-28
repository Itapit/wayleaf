//! Who may talk to the app, and what it answers.

use crate::common;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use serde_json::Value;
use tower::ServiceExt;
use wayleaf::app::App;
use wayleaf::server::router;

async fn get(app: &App, uri: &str, headers: &[(&str, &str)]) -> (StatusCode, Vec<u8>) {
    let mut request = Request::get(uri);
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let response = router(app.clone())
        .oneshot(request.body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = response.status();
    (
        status,
        response
            .into_body()
            .collect()
            .await
            .unwrap()
            .to_bytes()
            .to_vec(),
    )
}

const OURS: &[(&str, &str)] = &[
    ("host", "127.0.0.1:9295"),
    ("cookie", "a=b; wayleaf=test-key"),
];

#[tokio::test(flavor = "multi_thread")]
async fn only_the_page_the_app_opened_gets_in() {
    let (app, _home) = common::app().await;
    let state = "/api/state";
    assert_eq!(get(&app, state, OURS).await.0, StatusCode::OK);
    for refused in [
        &[("host", "127.0.0.1:9295")][..],
        &[("host", "127.0.0.1:9295"), ("cookie", "wayleaf=guess")],
        // Another name pointed at this computer.
        &[("host", "evil.example"), ("cookie", "wayleaf=test-key")],
    ] {
        assert_eq!(get(&app, state, refused).await.0, StatusCode::FORBIDDEN);
    }
    let host = &[("host", "localhost:1")];
    assert_eq!(
        get(&app, "/open?key=test-key", host).await.0,
        StatusCode::SEE_OTHER
    );
    assert_eq!(
        get(&app, "/open?key=wrong", host).await.0,
        StatusCode::FORBIDDEN
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn answers_with_found_trips_and_photos() {
    let (app, _home) = common::app().await;
    let (status, body) = get(&app, "/api/found", OURS).await;
    assert_eq!(status, StatusCode::OK);
    let found: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(found.as_array().unwrap().len(), 2);
    let cover = found[0]["cover"].as_i64().unwrap();
    let (status, jpeg) = get(&app, &format!("/api/photos/{cover}/s"), OURS).await;
    assert_eq!(status, StatusCode::OK);
    assert!(image::load_from_memory(&jpeg).is_ok());
    let (status, body) = get(&app, "/api/photos/999999/s", OURS).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(String::from_utf8_lossy(&body).contains("isn't in the folder"));
}
