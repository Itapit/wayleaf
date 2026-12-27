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
        if !kept.is_dir() {
            let making = tmp.join(format!("samples-making-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&making);
            samples::make(&making, true).expect("samples");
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
        Made {
            photos: own.join("Photos"),
            gpx: own.join("sea-to-sea.gpx"),
            count: walkdir::WalkDir::new(own.join("Photos"))
                .into_iter()
                .flatten()
                .filter(|e| e.file_type().is_file())
                .count(),
        }
    })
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
    let library = scanned().await;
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
