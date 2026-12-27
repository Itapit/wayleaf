//! What the running app holds.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Instant;

use anyhow::{anyhow, Result};

use crate::engine::Library;
use crate::jobs::{Event, Job, Jobs};
use crate::paths::Paths;
use crate::secrets::Secrets;
use crate::settings::Settings;
use crate::trips::Store;

pub struct Inner {
    pub paths: Paths,
    /// Only a page that knows this may talk to the app: any website the
    /// person visits could otherwise ask `127.0.0.1` for their photos.
    pub key: String,
    pub settings: Mutex<Settings>,
    pub library: RwLock<Option<Arc<Library>>>,
    pub trips: Store,
    pub secrets: Secrets,
    pub jobs: Jobs,
    pub vercel_api: String,
    /// Pages open now, and when the last one closed.
    pub pages: AtomicUsize,
    pub last_page: Mutex<Instant>,
    pub seen_a_page: AtomicU64,
    pub quit: tokio::sync::Notify,
}

#[derive(Clone)]
pub struct App(pub Arc<Inner>);

impl std::ops::Deref for App {
    type Target = Inner;
    fn deref(&self) -> &Inner {
        &self.0
    }
}

pub fn new_key() -> String {
    use rand::Rng;
    let mut rng = rand::rng();
    (0..32)
        .map(|_| char::from(rng.sample(rand::distr::Alphanumeric)))
        .collect()
}

/// Vercel, or a stand-in on this computer for tests. Never anywhere else:
/// the person's token goes there.
fn vercel_api() -> String {
    std::env::var("WAYLEAF_VERCEL_API")
        .ok()
        .filter(|a| a.starts_with("http://127.0.0.1:"))
        .unwrap_or_else(|| crate::vercel::API.into())
}

impl App {
    pub fn new(paths: Paths, key: String, secrets: Secrets) -> Result<Self> {
        paths.create()?;
        let settings = Settings::load(&paths);
        Ok(Self(Arc::new(Inner {
            trips: Store::new(&paths.trips),
            secrets,
            paths,
            key,
            settings: Mutex::new(settings),
            library: RwLock::new(None),
            jobs: Jobs::default(),
            vercel_api: vercel_api(),
            pages: AtomicUsize::new(0),
            last_page: Mutex::new(Instant::now()),
            seen_a_page: AtomicU64::new(0),
            quit: tokio::sync::Notify::new(),
        })))
    }

    pub fn settings(&self) -> Settings {
        self.settings
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub fn change_settings(&self, change: impl FnOnce(&mut Settings)) -> Result<Settings> {
        let mut settings = self.settings.lock().unwrap_or_else(|e| e.into_inner());
        change(&mut settings);
        settings.save(&self.paths)?;
        Ok(settings.clone())
    }

    pub fn library(&self) -> Option<Arc<Library>> {
        self.library
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub fn need_library(&self) -> Result<Arc<Library>> {
        self.library()
            .ok_or_else(|| anyhow!("Choose your photo folder first"))
    }

    /// Open a photo folder and remember it.
    /// Wayleaf's own folders, for when the photo folder is the whole drive.
    fn not_photos(&self, root: &Path) -> Vec<PathBuf> {
        let samples = self.paths.samples();
        let mut out = vec![self.paths.trips.clone(), self.paths.data.clone()];
        if !root.starts_with(&samples) {
            out.push(samples);
        }
        out
    }

    pub fn open_library(&self, root: &Path) -> Result<Arc<Library>> {
        let library = Arc::new(Library::open(root, &self.not_photos(root))?);
        self.jobs.stop_all();
        if let Some(old) = self
            .library
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .replace(library.clone())
        {
            old.close();
        }
        self.change_settings(|s| s.set_library(root))?;
        self.jobs.send(Event::Library);
        Ok(library)
    }

    /// Open the folder from last time, if it's there.
    pub fn reopen(&self) {
        let Some(root) = self.settings().library_root() else {
            return;
        };
        match Library::open(&root, &self.not_photos(&root)) {
            Ok(library) => {
                *self.library.write().unwrap_or_else(|e| e.into_inner()) = Some(Arc::new(library))
            }
            Err(e) => tracing::warn!("last time's photo folder isn't open: {e:#}"),
        }
    }

    fn ensure_library_idle(&self) -> Result<()> {
        let busy = self.jobs.list().into_iter().any(|j| {
            j.state == crate::jobs::JobState::Running
                && matches!(j.kind, "scan" | "places" | "reread")
        });
        if busy {
            anyhow::bail!(
                "Wayleaf is already checking your photos. Stop that first or wait for it to finish."
            );
        }
        Ok(())
    }

    pub fn scan(&self) -> Result<Job> {
        let library = self.need_library()?;
        self.ensure_library_idle()?;
        let events = self.jobs.clone();
        Ok(self.jobs.start("scan", None, move |job| async move {
            let added = library.clone().scan(job.clone()).await?;
            events.send(Event::Library);
            // The visual model, when installed, comes after: trips can be
            // looked at meanwhile.
            tokio::task::spawn_blocking(move || library.look(&job)).await??;
            events.send(Event::Library);
            Ok(Some(serde_json::json!({ "added": added })))
        }))
    }

    pub fn rename_places(&self) -> Result<Job> {
        let library = self.need_library()?;
        self.ensure_library_idle()?;
        let events = self.jobs.clone();
        Ok(self.jobs.start("places", None, move |job| async move {
            let updated =
                tokio::task::spawn_blocking(move || library.rename_places(&job)).await??;
            events.send(Event::Library);
            Ok(Some(serde_json::json!({ "updated": updated })))
        }))
    }

    pub fn reread(&self) -> Result<Job> {
        let library = self.need_library()?;
        self.ensure_library_idle()?;
        let events = self.jobs.clone();
        Ok(self.jobs.start("reread", None, move |job| async move {
            let reread = library.reread_all(job).await?;
            events.send(Event::Library);
            Ok(Some(serde_json::json!({ "reread": reread })))
        }))
    }

    pub fn page_opened(&self) -> Page {
        self.pages.fetch_add(1, Ordering::Relaxed);
        self.seen_a_page.store(1, Ordering::Relaxed);
        Page(self.clone())
    }

    /// Nobody is looking and nothing is running, for this long.
    pub fn idle_for(&self) -> Option<std::time::Duration> {
        let quiet = self.pages.load(Ordering::Relaxed) == 0
            && self.seen_a_page.load(Ordering::Relaxed) == 1
            && !self.jobs.busy();
        quiet.then(|| {
            self.last_page
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .elapsed()
        })
    }

    pub fn close(&self) {
        self.jobs.stop_all();
        if let Some(library) = self.library() {
            library.close();
        }
    }
}

/// Counts an open page until it is dropped.
pub struct Page(App);

impl Drop for Page {
    fn drop(&mut self) {
        *self.0.last_page.lock().unwrap_or_else(|e| e.into_inner()) = Instant::now();
        self.0.pages.fetch_sub(1, Ordering::Relaxed);
    }
}
