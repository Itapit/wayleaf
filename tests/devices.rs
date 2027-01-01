//! Other devices at home: who gets in, what they can see, and that they can
//! change nothing. Asked over a real connection, as a phone would.

use crate::common;
use reqwest::{Client, Method, StatusCode};
use serde_json::{json, Value};
use wayleaf::app::App;

const PHONE: &str =
    "Mozilla/5.0 (Linux; Android 16; Pixel 9) AppleWebKit/537.36 Chrome/143.0 Mobile Safari/537.36";

struct Phone {
    web: Client,
    at: String,
    cookie: String,
}

impl Phone {
    /// One that never typed a code.
    fn new(app: &App) -> Self {
        Self {
            web: Client::builder()
                .no_proxy()
                .user_agent(PHONE)
                .build()
                .unwrap(),
            at: format!("http://127.0.0.1:{}", app.devices.port().unwrap()),
            cookie: String::new(),
        }
    }

    async fn paired(app: &App) -> Self {
        let mut phone = Self::new(app);
        let shown = common::ask(app, "POST", "/api/devices/code", None).await;
        let code = shown["code"].as_str().unwrap();
        let answer = phone.pair(code).await;
        assert_eq!(answer.status(), StatusCode::OK);
        let cookie = answer.headers()["set-cookie"].to_str().unwrap();
        assert!(cookie.contains("HttpOnly"));
        phone.cookie = cookie.split(';').next().unwrap().into();
        phone
    }

    async fn pair(&self, code: &str) -> reqwest::Response {
        self.ask(Method::POST, "/api/pair", Some(json!({ "code": code })))
            .await
    }

    async fn ask(&self, method: Method, path: &str, body: Option<Value>) -> reqwest::Response {
        let mut request = self
            .web
            .request(method, format!("{}{path}", self.at))
            .header("cookie", &self.cookie);
        if let Some(body) = body {
            request = request.json(&body);
        }
        request.send().await.unwrap()
    }

    async fn get(&self, path: &str) -> Value {
        let answer = self.ask(Method::GET, path, None).await;
        assert!(answer.status().is_success(), "{path}: {}", answer.status());
        answer.json().await.unwrap()
    }

    async fn status(&self, path: &str) -> StatusCode {
        self.ask(Method::GET, path, None).await.status()
    }
}

async fn turn(app: &App, on: bool) -> Value {
    common::ask(app, "PUT", "/api/devices", Some(json!({ "on": on }))).await
}

#[tokio::test(flavor = "multi_thread")]
async fn nobody_gets_in_without_the_switch_and_the_code() {
    let (app, _home) = common::app().await;
    assert!(
        app.devices.port().is_none(),
        "off until someone turns it on"
    );
    assert_eq!(turn(&app, true).await["on"], true);

    let phone = Phone::new(&app);
    for path in [
        "/api/state",
        "/api/gallery",
        "/api/events",
        "/site/a/site/index.html",
    ] {
        assert_eq!(phone.status(path).await, StatusCode::UNAUTHORIZED, "{path}");
    }
    // The code of nobody, and then a wrong one.
    assert_eq!(
        phone.pair("123456").await.status(),
        StatusCode::UNAUTHORIZED
    );
    let code = common::ask(&app, "POST", "/api/devices/code", None).await;
    let wrong = if code["code"] == "111111" {
        "222222"
    } else {
        "111111"
    };
    assert_eq!(phone.pair(wrong).await.status(), StatusCode::UNAUTHORIZED);

    // The key of the app's own page is no use here, and no other name is answered.
    let paired = Phone::paired(&app).await;
    assert_eq!(paired.status("/api/state").await, StatusCode::OK);
    let own = Phone {
        cookie: "wayleaf=test-key; wayleaf-device=test-key".into(),
        ..Phone::new(&app)
    };
    assert_eq!(own.status("/api/state").await, StatusCode::UNAUTHORIZED);
    let other = paired
        .web
        .get(format!("{}/api/state", paired.at))
        .header("cookie", &paired.cookie)
        .header("host", "evil.example");
    assert_eq!(other.send().await.unwrap().status(), StatusCode::FORBIDDEN);

    // And a phone's key opens nothing at the app's own door.
    let request = axum::http::Request::get("/api/state")
        .header("host", "127.0.0.1:9295")
        .header("cookie", &paired.cookie)
        .body(axum::body::Body::empty())
        .unwrap();
    use tower::ServiceExt;
    let answer = wayleaf::server::router(app.clone()).oneshot(request).await;
    assert_eq!(answer.unwrap().status(), StatusCode::FORBIDDEN);
    turn(&app, false).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_device_sees_the_photos_and_can_change_nothing() {
    let (app, _home) = common::app().await;
    let trip = common::ask(&app, "GET", "/api/found", None).await[0]["id"].clone();
    let trip = common::ask(&app, "POST", "/api/trips", Some(json!({ "journey": trip }))).await;
    let id = trip["id"].as_str().unwrap().to_string();
    turn(&app, true).await;
    let phone = Phone::paired(&app).await;

    let state = phone.get("/api/state").await;
    assert_eq!(state["view"], true);
    assert_eq!(state["library"]["root"], "", "no folder names");
    let days = phone.get("/api/gallery").await;
    let photo = days[0]["ids"][0].as_i64().unwrap();
    assert_eq!(phone.get("/api/trips").await[0]["id"], id.as_str());
    for path in ["/api/albums", "/api/favourites", "/api/people"] {
        phone.get(path).await;
    }

    // Whatever the app can be asked, by every method: none of it changes anything.
    let before = std::fs::read(app.trips.folder(&id).unwrap().join("trip.json")).unwrap();
    for (method, path) in [
        (Method::POST, "/api/quit".to_string()),
        (Method::POST, "/api/library".into()),
        (Method::POST, "/api/library/scan".into()),
        (Method::POST, "/api/library/fresh".into()),
        (Method::GET, "/api/folders".into()),
        (Method::GET, "/api/settings".into()),
        (Method::PUT, "/api/settings".into()),
        (Method::GET, "/api/devices".into()),
        (Method::PUT, "/api/devices".into()),
        (Method::POST, "/api/devices/code".into()),
        (Method::POST, "/api/favourites".into()),
        (Method::POST, "/api/albums".into()),
        (Method::PUT, "/api/albums/1".into()),
        (Method::DELETE, "/api/albums/1".into()),
        (Method::PUT, "/api/people/1".into()),
        (Method::POST, "/api/trips".into()),
        (Method::GET, format!("/api/trips/{id}")),
        (Method::PUT, format!("/api/trips/{id}")),
        (Method::DELETE, format!("/api/trips/{id}")),
        (Method::POST, format!("/api/trips/{id}/site")),
        (Method::POST, format!("/api/videos/{photo}/open")),
        (Method::POST, format!("/api/videos/{photo}/picture")),
    ] {
        let answer = phone.ask(method.clone(), &path, Some(json!({}))).await;
        assert!(
            [StatusCode::NOT_FOUND, StatusCode::METHOD_NOT_ALLOWED].contains(&answer.status()),
            "{method} {path}: {}",
            answer.status()
        );
    }
    let after = std::fs::read(app.trips.folder(&id).unwrap().join("trip.json")).unwrap();
    assert!(before == after);
    turn(&app, false).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn photos_are_copies_without_what_the_file_says() {
    let (app, _home) = common::app().await;
    turn(&app, true).await;
    let phone = Phone::paired(&app).await;
    let library = app.library().unwrap();
    let days = phone.get("/api/gallery").await;
    let all = days.as_array().unwrap().iter().flat_map(|d| {
        let ids = d["ids"].as_array().unwrap().iter();
        ids.map(|id| id.as_i64().unwrap())
    });
    // One that says where it was taken.
    let photo = all
        .filter_map(|id| library.about(id, &[]).ok().map(|a| a.photo))
        .find(|p| p.lat.is_some())
        .unwrap();
    let file = std::fs::read(library.original(&photo).unwrap()).unwrap();
    let exif = |bytes: &[u8]| bytes.windows(6).any(|w| w == b"Exif\0\0");
    assert!(exif(&file));
    for size in ["s", "m", "full", "sharpest"] {
        let path = format!("/api/photos/{}/{size}", photo.id);
        let answer = phone.ask(Method::GET, &path, None).await;
        let picture = answer.bytes().await.unwrap();
        assert!(!exif(&picture), "{size}");
        let shown = image::load_from_memory(&picture).unwrap();
        if size == "sharpest" {
            assert_eq!((shown.width(), shown.height()), (photo.w, photo.h));
        }
    }
    let about = phone.get(&format!("/api/photos/{}/about", photo.id)).await;
    assert!(about["photo"]["lat"].is_null() && about["photo"]["lon"].is_null());
    assert!(!about["photo"]["path"].as_str().unwrap().contains('/'));
    turn(&app, false).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_removed_device_is_out_at_once() {
    let (app, _home) = common::app().await;
    turn(&app, true).await;
    let [one, two] = [Phone::paired(&app).await, Phone::paired(&app).await];
    let list = common::ask(&app, "GET", "/api/devices", None).await;
    assert_eq!(list["devices"][0]["name"], "Android phone");
    assert!(list["code"].is_null(), "a code is for one device");

    // It is listening when it is removed: that ends, and the other's doesn't.
    let mut hears = one.ask(Method::GET, "/api/events", None).await;
    let mut still = two.ask(Method::GET, "/api/events", None).await;
    let id = list["devices"][0]["id"].as_u64().unwrap();
    common::ask(&app, "DELETE", &format!("/api/devices/{id}"), None).await;
    let end = tokio::time::timeout(std::time::Duration::from_secs(20), hears.chunk());
    assert!(matches!(end.await.unwrap(), Ok(None)));
    assert_eq!(one.status("/api/state").await, StatusCode::UNAUTHORIZED);
    assert_eq!(two.status("/api/state").await, StatusCode::OK);

    // The switch ends it for everyone, and the list stays for the next time.
    turn(&app, false).await;
    let end = tokio::time::timeout(std::time::Duration::from_secs(20), still.chunk());
    assert!(matches!(end.await.unwrap(), Ok(None)));
    let gone = two.web.get(format!("{}/api/state", two.at)).send().await;
    assert!(gone.is_err());
    turn(&app, true).await;
    let back = Phone {
        cookie: two.cookie,
        ..Phone::new(&app)
    };
    assert_eq!(back.status("/api/state").await, StatusCode::OK);
    turn(&app, false).await;
}
