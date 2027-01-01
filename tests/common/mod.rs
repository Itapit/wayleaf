//! Shared by the tests: the sample photos, made once, and an app on them.
#![allow(dead_code)]

use std::collections::BTreeMap;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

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
        // Keep test scans from fetching GeoNames packs from the internet.
        std::env::set_var("WAYLEAF_OFFLINE", "1");
        let tmp = Path::new(env!("CARGO_TARGET_TMPDIR"));
        let mut drawn = std::hash::DefaultHasher::new();
        include_str!("../../src/samples.rs").hash(&mut drawn);
        samples::CLIPS.hash(&mut drawn);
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
        let is_photo = |(path, ..): &(PathBuf, _, _)| path.extension().is_some_and(|e| e == "jpg");
        let count = fingerprint(&own.join("Photos"))
            .iter()
            .filter(|file| is_photo(file))
            .count();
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
    copy_or_link_dir(from, to, true);
}

fn copy_or_link_dir(from: &Path, to: &Path, link_photos: bool) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap().flatten() {
        let name = entry.file_name();
        let target = to.join(&name);
        if entry.file_type().unwrap().is_dir() {
            let child_link = link_photos && name != ".photovault";
            copy_or_link_dir(&entry.path(), &target, child_link);
        } else {
            let src = entry.path();
            let is_jpg = src
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("jpg"));
            if link_photos && is_jpg {
                link_or_copy_file(&src, &target);
            } else {
                copy_file(&src, &target);
            }
        }
    }
}

#[cfg(unix)]
fn link_or_copy_file(from: &Path, to: &Path) {
    if std::fs::hard_link(from, to).is_err() {
        copy_file(from, to);
    }
}

#[cfg(not(unix))]
fn link_or_copy_file(from: &Path, to: &Path) {
    copy_file(from, to);
}

/// With its time, or a scan would take it for another file.
fn copy_file(from: &Path, to: &Path) {
    std::fs::copy(from, to).unwrap();
    let time = from.metadata().unwrap().modified().unwrap();
    let to = std::fs::File::options().write(true).open(to).unwrap();
    to.set_modified(time).unwrap();
}

/// A folder with the samples in it, already scanned. Scanned once, however many
/// tests ask, and copied to each: scanning takes seconds, copying doesn't.
pub async fn scanned_into(folder: &Path) {
    static SCANNED: tokio::sync::OnceCell<PathBuf> = tokio::sync::OnceCell::const_new();
    let from = SCANNED
        .get_or_init(|| async {
            let photos = &samples().photos;
            let own = photos.with_file_name("Scanned");
            copy_dir(photos, &own);
            let library = Arc::new(Library::open(&own, &[]).unwrap());
            let before = fingerprint(&own);
            library.clone().scan(Handle::quiet()).await.unwrap();
            assert_eq!(fingerprint(&own), before, "scanning changed a photo");
            library.close();
            own
        })
        .await;
    copy_dir(from, folder);
}

/// The samples scanned, one library for each test file that asks. What a file
/// changes in it, the others don't see.
#[track_caller]
pub fn scanned() -> impl std::future::Future<Output = Arc<Library>> {
    of_file(std::panic::Location::caller().file())
}

async fn of_file(file: &'static str) -> Arc<Library> {
    type Cell = Arc<tokio::sync::OnceCell<Arc<Library>>>;
    static LIBRARIES: Mutex<BTreeMap<&str, Cell>> = Mutex::new(BTreeMap::new());
    let cell = LIBRARIES.lock().unwrap().entry(file).or_default().clone();
    cell.get_or_init(|| async {
        let name = Path::new(file).file_stem().unwrap();
        let root = samples().photos.with_file_name(name);
        scanned_into(&root).await;
        Arc::new(Library::open(&root, &[]).unwrap())
    })
    .await
    .clone()
}

/// An app of its own on the scanned samples.
#[track_caller]
pub fn app() -> impl std::future::Future<Output = (App, tempfile::TempDir)> {
    let library = scanned();
    async { app_on(library.await) }
}

pub fn app_on(library: Arc<Library>) -> (App, tempfile::TempDir) {
    let home = tempfile::tempdir().unwrap();
    let app = App::new(Paths::under(home.path()), "test-key".into()).unwrap();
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

/// Wait for work to end. Tests run side by side, so on a busy machine what
/// takes a second alone can take a minute: only something stuck is given up.
pub async fn until(what: &str, done: impl Fn() -> bool) {
    for _ in 0..12000 {
        if done() {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(15)).await;
    }
    panic!("still waiting after three minutes: {what}");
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

/// Put what makes videos small where the app looks for it.
#[cfg(unix)]
pub fn install_film(app: &App) {
    let tool = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/video-tool/ffmpeg");
    assert!(tool.is_file(), "run ./scripts/get_video_tool.sh first");
    let to = app.paths.ai().join("film");
    std::fs::create_dir_all(&to).unwrap();
    std::os::unix::fs::symlink(tool, to.join("ffmpeg")).unwrap();
}
