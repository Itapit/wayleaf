//! What the running app holds.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Instant;

use anyhow::{anyhow, Result};

use crate::again::{self, Kept};
use crate::devices::Devices;
use crate::engine::Library;
use crate::jobs::{Event, Job, Jobs};
use crate::making::Making;
use crate::paths::Paths;
use crate::settings::Settings;
use crate::trips::{Store, Trip};

pub struct Inner {
    pub paths: Paths,
    /// Only a page that knows this may talk to the app: any website the
    /// person visits could otherwise ask `127.0.0.1` for their photos.
    pub key: String,
    pub settings: Mutex<Settings>,
    pub library: RwLock<Option<Arc<Library>>>,
    /// Held while the index is swapped and until its reading has begun, so
    /// place names that arrive meanwhile don't start in between.
    swapping: Mutex<()>,
    pub trips: Store,
    pub jobs: Jobs,
    /// Trips whose sites and captions are being made.
    pub making: Making,
    /// Other devices that may look.
    pub devices: Devices,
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

impl App {
    pub fn new(paths: Paths, key: String) -> Result<Self> {
        paths.create()?;
        crate::import::clean_stale_staging(&paths.data);
        let settings = Settings::load(&paths);
        Ok(Self(Arc::new(Inner {
            trips: Store::new(&paths.trips),
            making: Making::new(&paths),
            devices: Devices::load(&paths),
            paths,
            key,
            settings: Mutex::new(settings),
            library: RwLock::new(None),
            swapping: Mutex::new(()),
            jobs: Jobs::default(),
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
        library.answers.keep_in(self.paths.answers());
        let _still = self.hold_making();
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
        self.claim_trips(&library);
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
                library.answers.keep_in(self.paths.answers());
                self.claim_trips(&library);
                *self.library.write().unwrap_or_else(|e| e.into_inner()) = Some(Arc::new(library))
            }
            Err(e) => tracing::warn!("last time's photo folder isn't open: {e:#}"),
        }
    }

    /// Something is going through the photo folder.
    pub fn reading_photos(&self) -> bool {
        self.jobs.list().into_iter().any(|j| {
            j.state == crate::jobs::JobState::Running
                && matches!(
                    j.kind,
                    "scan" | "places" | "reread" | "look" | "faces" | "import"
                )
        })
    }

    fn ensure_library_idle(&self) -> Result<()> {
        if self.reading_photos() {
            anyhow::bail!(
                "Wayleaf is already checking your photos. Stop that first or wait for it to finish."
            );
        }
        Ok(())
    }

    pub fn import_photos(
        &self,
        trip_id: String,
        batch_id: String,
        layout: Option<crate::import::FolderLayout>,
        undated_day: Option<chrono::NaiveDate>,
    ) -> Result<Job> {
        let library = self.need_library()?;
        self.ensure_library_idle()?;
        // Verify trip exists before starting background work.
        self.trips.load(&trip_id)?;
        let app = self.clone();
        Ok(self
            .jobs
            .start("import", Some(trip_id.clone()), move |job| async move {
                let summary = crate::import::commit_batch(
                    app.clone(),
                    library,
                    trip_id.clone(),
                    batch_id,
                    layout,
                    undated_day,
                    job,
                )
                .await?;
                if summary.attached > 0 {
                    app.make_by_itself(&app.trips.load(&trip_id)?);
                }
                Ok(Some(serde_json::to_value(summary)?))
            }))
    }

    pub fn scan(&self) -> Result<Job> {
        self.scan_after(Vec::new())
    }

    /// Look for new photos, once `gone` (indexes nobody can go back to any
    /// more) is off the drive.
    fn scan_after(&self, gone: Vec<Kept>) -> Result<Job> {
        let library = self.need_library()?;
        self.ensure_library_idle()?;
        let app = self.clone();
        let events = self.jobs.clone();
        Ok(self.jobs.start("scan", None, move |job| async move {
            if !gone.is_empty() {
                job.step("Making room", 0, 0);
                tokio::task::spawn_blocking(move || {
                    for old in gone {
                        if let Err(e) = old.forget() {
                            tracing::warn!("{e:#}");
                        }
                    }
                })
                .await?;
                job.check()?;
            }
            let scanned = library.clone().scan(job.clone()).await;
            // Also after a stop: what was read so far is back in its trips.
            let (own, lib) = (app.clone(), library.clone());
            tokio::task::spawn_blocking(move || {
                own.claim_trips(&lib);
                if own
                    .own_trips()
                    .iter()
                    .any(|t| t.photos().any(|p| p.missing))
                {
                    own.refresh_trips(&lib);
                }
            })
            .await?;
            let added = scanned?;
            events.send(Event::Library);
            app.spawn_detailed_country(library.clone());

            let lib = library.clone();
            let watch = job.clone();
            let renamed =
                tokio::task::spawn_blocking(move || lib.backfill_places_if_needed(&watch))
                    .await??;
            if renamed > 0 {
                let app_refresh = app.clone();
                let lib_refresh = library.clone();
                tokio::task::spawn_blocking(move || app_refresh.refresh_trips(&lib_refresh))
                    .await?;
                events.send(Event::Library);
            }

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
        let app = self.clone();
        let events = self.jobs.clone();
        Ok(self.jobs.start("places", None, move |job| async move {
            let updated = tokio::task::spawn_blocking(move || -> Result<u64> {
                if library.needs_detailed_country() {
                    job.step("Getting place names for Israel", 0, 0);
                    let _ = library.ensure_detailed_country();
                    job.check()?;
                }
                let updated = library.rename_places(&job)?;
                app.refresh_trips(&library);
                Ok(updated)
            })
            .await??;
            events.send(Event::Library);
            Ok(Some(serde_json::json!({ "updated": updated })))
        }))
    }

    pub fn reread(&self) -> Result<Job> {
        let library = self.need_library()?;
        self.ensure_library_idle()?;
        let app = self.clone();
        let events = self.jobs.clone();
        Ok(self.jobs.start("reread", None, move |job| async move {
            let reread = library.clone().reread_all(job).await?;
            tokio::task::spawn_blocking(move || app.refresh_trips(&library)).await?;
            events.send(Event::Library);
            Ok(Some(serde_json::json!({ "reread": reread })))
        }))
    }

    /// Look at every photo anew with the visual model.
    pub fn look_again(&self) -> Result<Job> {
        let library = self.need_library()?;
        self.ensure_library_idle()?;
        let events = self.jobs.clone();
        Ok(self.jobs.start("look", None, move |job| async move {
            let looked = tokio::task::spawn_blocking(move || library.look_again(&job)).await??;
            events.send(Event::Library);
            Ok(Some(serde_json::json!({ "looked": looked })))
        }))
    }

    /// Put what is known about the photos aside and read them all from the
    /// start. Only one can be gone back to, so `replace` says that an older
    /// one may be removed.
    pub fn start_fresh(&self, replace: bool) -> Result<Job> {
        let root = self.need_library()?.root.clone();
        let older = again::kept(&root);
        if !replace && older.iter().any(|k| !k.holds_an_original()) {
            anyhow::bail!("Starting fresh again removes the older details that were kept");
        }
        let _turn = self.swapping.lock().unwrap_or_else(|e| e.into_inner());
        self.with_library_closed(again::put_aside)?;
        self.scan_after(older)
    }

    /// Undo Start fresh. What was read since is put aside in turn, so this
    /// can be undone as well.
    pub fn go_back(&self) -> Result<Job> {
        let _turn = self.swapping.lock().unwrap_or_else(|e| e.into_inner());
        self.with_library_closed(again::change_places)?;
        self.scan()
    }

    /// Let go of the photo folder, do something to its index, and open it
    /// again, whether that worked or not.
    fn with_library_closed(&self, work: impl FnOnce(&Path) -> Result<()>) -> Result<()> {
        // Trips being made go on by themselves after this.
        let _still = self.hold_making();
        self.until_still();
        if self.jobs.busy() {
            anyhow::bail!(
                "Wayleaf is still working on something. Stop that first or wait for it to finish."
            );
        }
        let mut open = self.library.write().unwrap_or_else(|e| e.into_inner());
        let mut library = open
            .take()
            .ok_or_else(|| anyhow!("Choose your photo folder first"))?;
        let (root, revision) = (library.root.clone(), library.revision());
        let folder = library.folder().id;
        // A page may still be getting a picture from it.
        let mut tries = 0;
        loop {
            match Arc::try_unwrap(library) {
                Ok(only) if only.alone() => {
                    only.close();
                    break;
                }
                Ok(only) => library = Arc::new(only),
                Err(shared) => library = shared,
            }
            tries += 1;
            if tries > 160 {
                *open = Some(library);
                anyhow::bail!("Wayleaf is still busy with your photos. Try again in a minute.");
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        let worked = work(&root);
        let library = Arc::new(Library::open(&root, &self.not_photos(&root))?);
        library.answers.keep_in(self.paths.answers());
        library.count_on_from(revision)?;
        // Another index of the same folder.
        library.set_meta(crate::trips::folder::FOLDER_KEY, &folder)?;
        *open = Some(library.clone());
        drop(open);
        if worked.is_ok() {
            // The numbers in the trips are of the other index.
            self.refresh_trips(&library);
        }
        self.jobs.send(Event::Library);
        worked
    }

    /// Look for faces in the photos not looked at yet, or in every one.
    pub fn find_faces(&self, again: bool) -> Result<Job> {
        let library = self.need_library()?;
        self.ensure_library_idle()?;
        let events = self.jobs.clone();
        Ok(self.jobs.start("faces", None, move |job| async move {
            crate::people::install(&job).await?;
            let tell = events.clone();
            let found = tokio::task::spawn_blocking(move || {
                if again {
                    crate::people::look_again(&library)?;
                }
                crate::people::find(&library, &job, || tell.send(Event::People))
            })
            .await?;
            // Also after a stop: some were found.
            events.send(Event::People);
            Ok(Some(serde_json::json!({ "looked": found? })))
        }))
    }

    /// Run place-name backfill in the background when the open library's names
    /// came from older rules (or after Israel's village list arrives).
    pub fn maybe_backfill_places(&self) {
        // Before the library is taken: swapping waits for all to let go of it.
        let _turn = self.swapping.lock().unwrap_or_else(|e| e.into_inner());
        let Some(library) = self.library() else {
            return;
        };
        self.spawn_detailed_country(library.clone());
        if !library.needs_place_backfill() || self.ensure_library_idle().is_err() {
            return;
        }
        let app = self.clone();
        let events = self.jobs.clone();
        let _ = self.jobs.start("places", None, move |job| async move {
            let updated = tokio::task::spawn_blocking(move || -> Result<u64> {
                let updated = library.backfill_places_if_needed(&job)?;
                if updated > 0 {
                    app.refresh_trips(&library);
                }
                Ok(updated)
            })
            .await??;
            events.send(Event::Library);
            Ok(Some(serde_json::json!({ "updated": updated })))
        });
    }

    /// Download Israel's finer place names in the background when the library
    /// has photos there, then name places again once they arrive.
    pub fn spawn_detailed_country(&self, library: Arc<Library>) {
        if !library.needs_detailed_country() {
            return;
        }
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let app = self.clone();
        let _ = std::thread::Builder::new()
            .name("places-download".into())
            .spawn(move || {
                if !library.ensure_detailed_country().unwrap_or(false) {
                    return;
                }
                runtime.spawn(async move {
                    // Wait if a scan or another library job is still running.
                    for _ in 0..7200 {
                        if app.library().is_none() {
                            return;
                        }
                        if app.ensure_library_idle().is_ok() {
                            app.maybe_backfill_places();
                            return;
                        }
                        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
                    }
                });
            });
    }

    /// Update stored photo places and auto-written titles on existing trips,
    /// leaving words the person wrote untouched.
    pub fn refresh_trips(&self, library: &Library) {
        self.claim_trips(library);
        for trip in self.trips_in(library) {
            let id = trip.id.clone();
            let mut fresh = trip.clone();
            let places = |t: &Trip| -> Vec<_> {
                t.photos()
                    .map(|p| (p.photo.city.clone(), p.photo.country.clone()))
                    .collect()
            };
            if let Err(e) = crate::trips::relink(&mut fresh, library) {
                tracing::warn!("relink trip {id}: {e:#}");
                continue;
            }
            if places(&fresh) == places(&trip) {
                // The words stay as they are too.
            } else if let Ok(folder) = self.trips.folder(&id) {
                let tracks = crate::story::read_tracks(&folder, &fresh);
                if let Err(e) = crate::story::retell(library, &mut fresh, &tracks) {
                    tracing::warn!("refresh trip {id}: {e:#}");
                    continue;
                }
            }
            if fresh != trip {
                match self.trips.renew(&trip, fresh) {
                    Ok(_) => self.jobs.send(Event::Trip { id }),
                    Err(e) => tracing::warn!("save refreshed trip {id}: {e:#}"),
                }
            }
        }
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
            && !self.jobs.busy()
            && !self.making.working()
            // Another device may come at any time.
            && self.devices.port().is_none();
        quiet.then(|| {
            self.last_page
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .elapsed()
        })
    }

    pub fn close(&self) {
        // For good: what is left goes on at the next start.
        std::mem::forget(self.hold_making());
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
