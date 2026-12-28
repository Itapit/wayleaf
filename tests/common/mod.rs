//! Shared by the tests: the sample photos, made once, and an app on them.
#![allow(dead_code)]

use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use wayleaf::app::App;
use wayleaf::engine::Library;
use wayleaf::jobs::Handle;
use wayleaf::paths::Paths;
use wayleaf::samples::{self, Made};

/// The two sample trips, drawn small. Drawn once and kept in `target` until
/// how they are drawn changes; each test program works on its own copy.
pub fn samples() -> &'static Made {
    static MADE: OnceLock<Made> = OnceLock::new();
    MADE.get_or_init(|| {
        let tmp = Path::new(env!("CARGO_TARGET_TMPDIR"));
        let mut drawn = std::hash::DefaultHasher::new();
        include_str!("../../src/samples.rs").hash(&mut drawn);
        let kept = tmp.join(format!("samples-{:016x}", drawn.finish()));
        // A build cache can keep the folders and drop the files in them.
        let whole = std::fs::read_to_string(kept.join("count"))
            .is_ok_and(|n| n == files(&kept.join("Photos")).to_string());
        if !whole {
            let _ = std::fs::remove_dir_all(&kept);
            let making = tmp.join(format!("samples-making-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&making);
            samples::make(&making, true).expect("samples");
            let count = files(&making.join("Photos")).to_string();
            std::fs::write(making.join("count"), count).unwrap();
            // Another test program may have been first.
            if std::fs::rename(&making, &kept).is_err() {
                let _ = std::fs::remove_dir_all(&making);
            }
        }
        let program = std::env::current_exe().unwrap();
        let own = tmp.join(format!(
            "photos-of-{}",
            program.file_stem().unwrap().display()
        ));
        let _ = std::fs::remove_dir_all(&own);
        copy_dir(&kept, &own);
        let count = files(&own.join("Photos"));
        assert!(
            count > 0,
            "no sample photos: every test would pass on nothing"
        );
        Made {
            photos: own.join("Photos"),
            gpx: own.join("sea-to-sea.gpx"),
            count,
        }
    })
}

fn files(dir: &Path) -> usize {
    walkdir::WalkDir::new(dir)
        .into_iter()
        .flatten()
        .filter(|e| e.file_type().is_file())
        .count()
}

pub fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap().flatten() {
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}

/// The samples scanned once per test program.
pub async fn scanned() -> Arc<Library> {
    static LIBRARY: tokio::sync::OnceCell<Arc<Library>> = tokio::sync::OnceCell::const_new();
    LIBRARY
        .get_or_init(|| async {
            let root = samples().photos.clone();
            let library = Arc::new(Library::open(&root, &[]).unwrap());
            library.clone().scan(Handle::quiet()).await.unwrap();
            library
        })
        .await
        .clone()
}

/// An app of its own on the scanned samples.
pub async fn app() -> (App, tempfile::TempDir) {
    app_on(scanned().await)
}

pub fn app_on(library: Arc<Library>) -> (App, tempfile::TempDir) {
    let home = tempfile::tempdir().unwrap();
    let app = App::new(
        Paths::under(home.path()),
        "test-key".into(),
        wayleaf::secrets::Secrets::in_memory(),
    )
    .unwrap();
    *app.library.write().unwrap() = Some(library);
    (app, home)
}

pub fn fingerprint(dir: &Path) -> Vec<(PathBuf, u64, std::time::SystemTime)> {
    let mut out: Vec<_> = walkdir::WalkDir::new(dir)
        .into_iter()
        .flatten()
        .filter(|e| e.file_type().is_file() && !e.path().to_string_lossy().contains(".photovault"))
        .map(|e| {
            let m = e.metadata().unwrap();
            (e.path().to_path_buf(), m.len(), m.modified().unwrap())
        })
        .collect();
    out.sort();
    out
}

/// Ask the app something as its own page would.
pub async fn send(
    app: &App,
    method: &str,
    uri: &str,
    body: Vec<u8>,
) -> (axum::http::StatusCode, serde_json::Value) {
    use http_body_util::BodyExt;
    use tower::ServiceExt;
    let request = axum::http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "127.0.0.1:9295")
        .header("cookie", "wayleaf=test-key")
        .header("content-type", "application/json")
        .body(axum::body::Body::from(body))
        .unwrap();
    let response = wayleaf::server::router(app.clone())
        .oneshot(request)
        .await
        .unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let value = serde_json::from_slice(&bytes)
        .unwrap_or_else(|_| String::from_utf8_lossy(&bytes).to_string().into());
    (status, value)
}

/// [`send`], when it should work.
pub async fn ask(
    app: &App,
    method: &str,
    uri: &str,
    body: Option<serde_json::Value>,
) -> serde_json::Value {
    let body = body.map(|b| b.to_string().into_bytes()).unwrap_or_default();
    let (status, value) = send(app, method, uri, body).await;
    assert!(status.is_success(), "{method} {uri}: {status} {value}");
    value
}
