//! Smriti's engine, as Wayleaf uses it: open a photo folder, find what's in
//! it, look up photos and trips. Nothing here ever writes to a photo.
//!
//! The index is Smriti's own, in `<photos>/.photovault`. A folder already
//! indexed by Smriti opens at once, with its favourites, faces and places.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Context, Result};
use chrono::NaiveDateTime;
use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use smriti::db::{Database, ExcludedFolderRepo};
use smriti::services::geocoding::{GeocodingService, DETAILED_COUNTRY, GEOCODING_VERSION};
use smriti::services::journeys::Journey;
use smriti::services::path_util::safe_join_relative;
use smriti::services::places::{self, DownloadError, PlacesIndex};
use smriti::services::semantic::{SemanticImageRunner, SemanticSearchService, SEMANTIC_MODEL_KEY};
use smriti::services::thumbnail::{ThumbnailService, ThumbnailSize};

use crate::again::Step;
use crate::answers::Answers;
use crate::dates;
use crate::found;
use crate::jobs::Handle;
use crate::videos::SHOWN;

/// The trips found last, and what they were found from.
struct FoundTrips {
    photos: found::State,
    answers: u64,
    found: Arc<Vec<Journey>>,
    /// Split and joined.
    trips: Arc<Vec<Journey>>,
}

pub struct Library {
    pub root: PathBuf,
    /// Another one for every index: photo numbers mean nothing in the next.
    pub id: String,
    db: Arc<tokio::sync::Mutex<Database>>,
    /// Reads don't wait for a scan's writes.
    read: Mutex<Connection>,
    /// The same, but a date that is only a guess isn't there ([`dates`]). For
    /// everything that has to do with when photos were taken.
    dated: Mutex<Connection>,
    places: Option<Mutex<Places>>,
    /// What the person said about the trips found.
    pub answers: Answers,
    /// Here and not for the whole program: a new index can be in the same state.
    trips: Mutex<Option<FoundTrips>>,
    pub thumbs: Arc<ThumbnailService>,
    /// Privacy-safe reasons why photos failed to open in this session.
    pub failures: crate::unreadable::Failures,
}

const LAST_LOOKED_KEY: &str = "wayleaf.last_looked";
/// Matches Smriti's `library_meta` key so both apps agree on place names.
pub const GEOCODING_VERSION_KEY: &str = "geocoding.version";
/// A country that failed to download isn't tried again before this.
const PLACES_RETRY_AFTER: Duration = Duration::from_secs(60 * 60);

#[derive(Default)]
struct PlacesDownload {
    running: bool,
    failed: HashMap<String, Instant>,
}

fn places_download() -> MutexGuard<'static, PlacesDownload> {
    static STATE: OnceLock<Mutex<PlacesDownload>> = OnceLock::new();
    STATE
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

/// The naming rules in use: matches Smriti's `geocoding.version` value so both
/// apps agree once Israel's finer villages are installed.
pub fn naming_version() -> String {
    let villages = places::installed(&places::places_db_path())
        .iter()
        .any(|c| c.code == DETAILED_COUNTRY);
    format!(
        "{GEOCODING_VERSION}{}",
        if villages { "+villages" } else { "" }
    )
}

/// Whether this library's place names came from older rules (or none yet).
pub fn names_outdated(conn: &Connection, current: &str) -> bool {
    conn.query_row(
        "SELECT value FROM library_meta WHERE key = ?1",
        [GEOCODING_VERSION_KEY],
        |r| r.get::<_, String>(0),
    )
    .ok()
    .as_deref()
        != Some(current)
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LibraryStats {
    pub id: String,
    pub root: String,
    pub photos: i64,
    pub videos: i64,
    pub no_date: i64,
    pub no_place: i64,
    pub last_looked: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MonthCount {
    pub year: i32,
    pub month: u32,
    pub count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PhotoMonths {
    pub months: Vec<MonthCount>,
    pub undated: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PhotoPage {
    pub photos: Vec<Photo>,
    pub total: i64,
}

/// A photo as Wayleaf needs it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Photo {
    pub id: i64,
    /// Relative to the photo folder, with `/`.
    pub path: String,
    pub hash: String,
    /// Local time where it was taken.
    pub taken: Option<NaiveDateTime>,
    /// For a photo without a date: the month its folder is for, `2019-07`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder_month: Option<String>,
    pub lat: Option<f64>,
    pub lon: Option<f64>,
    pub alt: Option<f64>,
    pub city: Option<String>,
    pub country: Option<String>,
    /// As shown, after turning.
    pub w: u32,
    pub h: u32,
    pub orientation: i32,
    pub favorite: bool,
    /// For a video: how long it is, in milliseconds, or 0 when nobody knows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub video: Option<i64>,
}

pub(crate) const PHOTO_COLUMNS: &str = "id, file_path, file_hash,
    strftime('%Y-%m-%dT%H:%M:%S', date_taken), gps_latitude, gps_longitude, gps_altitude,
    location_city, location_country, COALESCE(width, 0), COALESCE(height, 0),
    COALESCE(orientation, 1), COALESCE(is_favorite, 0),
    CASE media_type WHEN 'video' THEN COALESCE(duration_ms, 0) END";

pub(crate) fn photo_from(row: &rusqlite::Row) -> rusqlite::Result<Photo> {
    let orientation: i32 = row.get(11)?;
    let (mut w, mut h): (i64, i64) = (row.get(9)?, row.get(10)?);
    if (5..=8).contains(&orientation) {
        std::mem::swap(&mut w, &mut h);
    }
    let path: String = row.get(1)?;
    let taken = row
        .get::<_, Option<String>>(3)?
        .and_then(|t| NaiveDateTime::parse_from_str(&t, "%Y-%m-%dT%H:%M:%S").ok());
    Ok(Photo {
        id: row.get(0)?,
        folder_month: match taken {
            Some(_) => None,
            None => dates::folder_month(&path).map(|(y, m)| format!("{y:04}-{m:02}")),
        },
        path,
        hash: row.get(2)?,
        taken,
        lat: row.get(4)?,
        lon: row.get(5)?,
        alt: row.get(6)?,
        city: row.get::<_, Option<String>>(7)?.filter(|s| !s.is_empty()),
        country: row.get::<_, Option<String>>(8)?.filter(|s| !s.is_empty()),
        w: w.max(0) as u32,
        h: h.max(0) as u32,
        orientation,
        favorite: row.get(12)?,
        video: row.get(13)?,
    })
}

impl Library {
    /// Open a photo folder, making its index the first time. `ours` is
    /// Wayleaf's own folder: when it is inside, it's kept out of the index,
    /// or every photo in a trip would come back as a new one.
    pub fn open(root: &Path, ours: &[PathBuf]) -> Result<Self> {
        if !root.is_dir() {
            bail!("{} isn't there. Is the drive plugged in?", root.display());
        }
        let database = Database::open_for_drive(root).with_context(|| {
            format!(
                "Wayleaf couldn't open the photo details in {}",
                root.display()
            )
        })?;
        let new = database.needs_schema()?;
        if new {
            smriti::db::create_schema(&database.conn)?;
        } else {
            use smriti::db::migrations::{get_schema_version, MAX_KNOWN_SCHEMA_VERSION};
            let version = get_schema_version(&database.conn).unwrap_or(0);
            if version > MAX_KNOWN_SCHEMA_VERSION {
                bail!("This folder was opened by a newer version. Update Wayleaf to open it.");
            }
            if version < MAX_KNOWN_SCHEMA_VERSION {
                // As Smriti does: a migration must never cost someone their faces.
                if let Err(e) = Database::backup(root, 1) {
                    tracing::warn!("no backup before the database upgrade: {e}");
                }
            }
        }
        smriti::db::migrations::run_migrations(&database.conn)
            .map_err(|e| anyhow!("Wayleaf couldn't update the photo details: {e}"))?;
        for folder in ours {
            leave_out(&database.conn, root, folder)?;
        }
        // Hidden already, but the Smriti app can be told to look in hidden
        // folders, and these are full of small copies.
        for old in crate::again::kept(root) {
            leave_out(&database.conn, root, &old.folder)?;
        }
        let id = smriti::services::cache_location::library_id(&database.conn)?;
        database.conn.execute(
            "INSERT OR IGNORE INTO library_meta (key, value) VALUES (?1, ?2)",
            [crate::trips::folder::FOLDER_KEY, &id],
        )?;

        let read = smriti::db::open_secondary(&smriti::db::db_path_for(root))?;
        let dated = smriti::db::open_secondary(&smriti::db::db_path_for(root))?;
        dates::hide_guesses(&dated)?;
        let thumbs = Arc::new(ThumbnailService::new(root, 2.0)?);
        if !new {
            if let Err(e) = thumbs.redo_turned_heic(&database.conn) {
                tracing::warn!("couldn't clear turned HEIC copies: {e}");
            }
            if let Err(e) = smriti::services::photo_format::retry_misnamed(&database.conn) {
                tracing::warn!("couldn't queue HEIC photos again: {e}");
            }
        }
        if new {
            // Nothing here was read by an older version.
            for step in Step::ALL {
                step.note_done(&database.conn)?;
            }
            if smriti::db::geonames::geonames_db_path().is_file() {
                database.conn.execute(
                    "INSERT INTO library_meta (key, value) VALUES (?1, ?2)
                     ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                    rusqlite::params![GEOCODING_VERSION_KEY, naming_version()],
                )?;
            }
        }

        Ok(Self {
            root: root.to_path_buf(),
            id,
            db: Arc::new(tokio::sync::Mutex::new(database)),
            read: Mutex::new(read),
            dated: Mutex::new(dated),
            places: Places::open().map(Mutex::new),
            answers: Answers::default(),
            trips: Mutex::new(None),
            thumbs,
            failures: Default::default(),
        })
    }

    /// Best-effort update when an on-demand Medium copy succeeds for a photo
    /// that failed before. Non-blocking so image serving never waits on scans.
    pub(crate) fn mark_thumbnailed(&self, id: i64, hash: &str) {
        if let Ok(db) = self.db.try_lock() {
            let _ = db.conn.execute(
                "UPDATE photos SET thumbnail_path = ?1, thumbnailed = TRUE
                 WHERE id = ?2 AND file_hash = ?3",
                rusqlite::params![saved_thumbnail(hash), id, hash],
            );
        }
    }

    /// Whether this is the only hold on the index, so letting go closes it.
    pub(crate) fn alone(&self) -> bool {
        Arc::strong_count(&self.db) == 1
    }

    /// How often the photos changed, as the engine counts it. Found trips
    /// are remembered by it and by where the index is.
    pub(crate) fn revision(&self) -> i64 {
        self.conn()
            .query_row(
                "SELECT revision FROM memories_revision WHERE id = 1",
                [],
                |r| r.get(0),
            )
            .unwrap_or(0)
    }

    /// Count on from another index that was in this one's place, so what was
    /// remembered about that one is never taken for this one.
    pub(crate) fn count_on_from(&self, revision: i64) -> Result<()> {
        self.db.blocking_lock().conn.execute(
            "UPDATE memories_revision SET revision = MAX(revision, ?1) + 1 WHERE id = 1",
            [revision],
        )?;
        Ok(())
    }

    /// Another index, another id: photo numbers only mean something in one.
    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn conn(&self) -> MutexGuard<'_, Connection> {
        self.read.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// For changing the index. Not from an async task: it waits its turn.
    pub(crate) fn writer(&self) -> tokio::sync::MutexGuard<'_, Database> {
        self.db.blocking_lock()
    }

    /// The index with only the dates to believe. Read only: here `photos` is a
    /// view.
    pub fn dated(&self) -> MutexGuard<'_, Connection> {
        self.dated.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The same as [`Library::dated`] on a connection of its own, for work that
    /// takes a while: photos are shown meanwhile.
    pub fn apart(&self) -> Result<Connection> {
        let conn = smriti::db::open_secondary(&smriti::db::db_path_for(&self.root))?;
        dates::hide_guesses(&conn)?;
        Ok(conn)
    }

    /// Home, as a town, its country and where it is.
    pub fn home(&self) -> Option<(String, String, f64, f64)> {
        smriti::services::album_suggestions::home(&self.dated())
    }

    pub fn photo_count(&self) -> i64 {
        self.conn()
            .query_row(
                "SELECT COUNT(*) FROM photos WHERE is_trashed = FALSE AND media_type = 'photo'",
                [],
                |r| r.get(0),
            )
            .unwrap_or(0)
    }

    pub fn stats(&self) -> LibraryStats {
        let conn = self.dated();
        let (photos, no_date, no_place) = conn
            .query_row(
                "SELECT COUNT(*),
                        SUM(CASE WHEN date_taken IS NULL THEN 1 ELSE 0 END),
                        SUM(CASE WHEN location_city IS NULL OR location_city = '' THEN 1 ELSE 0 END)
                 FROM photos
                 WHERE is_trashed = FALSE AND media_type = 'photo'",
                [],
                |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, Option<i64>>(1)?.unwrap_or(0),
                        r.get::<_, Option<i64>>(2)?.unwrap_or(0),
                    ))
                },
            )
            .unwrap_or((0, 0, 0));
        let videos = conn
            .query_row(
                &format!(
                    "SELECT COUNT(*) FROM photos
                     WHERE is_trashed = FALSE AND media_type = 'video' AND {}",
                    crate::videos::SHOWN
                ),
                [],
                |r| r.get(0),
            )
            .unwrap_or(0);
        let last_looked = conn
            .query_row(
                "SELECT value FROM library_meta WHERE key = ?1",
                [LAST_LOOKED_KEY],
                |r| r.get::<_, String>(0),
            )
            .ok();
        LibraryStats {
            id: self.id.clone(),
            root: self.root.display().to_string(),
            photos,
            videos,
            no_date,
            no_place,
            last_looked,
        }
    }

    pub fn get_meta(&self, key: &str) -> Option<String> {
        self.conn()
            .query_row(
                "SELECT value FROM library_meta WHERE key = ?1",
                [key],
                |r| r.get::<_, String>(0),
            )
            .ok()
    }

    pub fn set_meta(&self, key: &str, value: &str) -> Result<()> {
        let db = self.db.blocking_lock();
        db.conn.execute(
            "INSERT INTO library_meta (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            rusqlite::params![key, value],
        )?;
        Ok(())
    }

    /// Whether the Smriti app brought in details from a Google Takeout.
    pub fn has_takeout(&self) -> bool {
        self.conn()
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM google_takeout_items)",
                [],
                |r| r.get(0),
            )
            .unwrap_or(false)
    }

    pub fn remove_meta(&self, key: &str) -> Result<()> {
        self.db
            .blocking_lock()
            .conn
            .execute("DELETE FROM library_meta WHERE key = ?1", [key])?;
        Ok(())
    }

    pub fn cache_content_hash(&self, photo_id: i64, content_hash: &str) -> Result<()> {
        let db = self.db.blocking_lock();
        db.conn.execute(
            "UPDATE photos SET content_hash = ?1 WHERE id = ?2 AND content_hash IS NULL",
            rusqlite::params![content_hash, photo_id],
        )?;
        Ok(())
    }

    pub fn cache_content_hashes(&self, pairs: &[(i64, String)]) -> Result<()> {
        if pairs.is_empty() {
            return Ok(());
        }
        let mut db = self.db.blocking_lock();
        let tx = db.conn.transaction()?;
        {
            let mut stmt = tx.prepare(
                "UPDATE photos SET content_hash = ?1 WHERE id = ?2 AND content_hash IS NULL",
            )?;
            for (photo_id, content_hash) in pairs {
                stmt.execute(rusqlite::params![content_hash, photo_id])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Look up a photo by its stored relative path (with `/`).
    pub fn find_by_path(&self, rel_path: &str) -> Option<Photo> {
        let conn = self.dated();
        let found = conn
            .query_row(
                &format!(
                    "SELECT {PHOTO_COLUMNS} FROM photos
                     WHERE file_path = ?1 AND is_trashed = FALSE LIMIT 1"
                ),
                [rel_path],
                photo_from,
            )
            .ok();
        if let Some(mut photo) = found {
            drop(conn);
            self.name_places(std::slice::from_mut(&mut photo));
            return Some(photo);
        }
        None
    }

    /// Year/month buckets for browsing the whole library, newest first, plus
    /// how many photos have no date. Videos count as photos here.
    pub fn photo_months(&self) -> Result<PhotoMonths> {
        let conn = self.dated();
        let mut stmt = conn.prepare(&format!(
            "SELECT CAST(strftime('%Y', date_taken) AS INTEGER) AS y,
                    CAST(strftime('%m', date_taken) AS INTEGER) AS m,
                    COUNT(*)
             FROM photos
             WHERE is_trashed = FALSE AND {SHOWN} AND date_taken IS NOT NULL
             GROUP BY y, m
             ORDER BY y DESC, m DESC"
        ))?;
        let months: Vec<MonthCount> = stmt
            .query_map([], |r| {
                Ok(MonthCount {
                    year: r.get(0)?,
                    month: r.get(1)?,
                    count: r.get(2)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        let undated: i64 = conn.query_row(
            &format!(
                "SELECT COUNT(*) FROM photos
             WHERE is_trashed = FALSE AND {SHOWN} AND date_taken IS NULL"
            ),
            [],
            |r| r.get(0),
        )?;
        Ok(PhotoMonths { months, undated })
    }

    /// Photos taken in one year and month, paginated.
    pub fn photos_in_month(
        &self,
        year: i32,
        month: u32,
        offset: usize,
        limit: usize,
    ) -> Result<PhotoPage> {
        let prefix = format!("{year:04}-{month:02}");
        let conn = self.dated();
        let total: i64 = conn.query_row(
            &format!(
                "SELECT COUNT(*) FROM photos
             WHERE is_trashed = FALSE AND {SHOWN}
               AND strftime('%Y-%m', date_taken) = ?1"
            ),
            [&prefix],
            |r| r.get(0),
        )?;
        let mut stmt = conn.prepare(&format!(
            "SELECT {PHOTO_COLUMNS} FROM photos
             WHERE is_trashed = FALSE AND {SHOWN}
               AND strftime('%Y-%m', date_taken) = ?1
             ORDER BY date_taken, id
             LIMIT ?2 OFFSET ?3"
        ))?;
        let mut photos: Vec<Photo> = stmt
            .query_map(
                rusqlite::params![prefix, limit as i64, offset as i64],
                photo_from,
            )?
            .collect::<rusqlite::Result<_>>()?;
        drop(stmt);
        drop(conn);
        self.name_places(&mut photos);
        Ok(PhotoPage { photos, total })
    }

    /// Photos without a date, paginated.
    pub fn undated_photos(&self, offset: usize, limit: usize) -> Result<PhotoPage> {
        let conn = self.dated();
        let total: i64 = conn.query_row(
            &format!(
                "SELECT COUNT(*) FROM photos
             WHERE is_trashed = FALSE AND {SHOWN} AND date_taken IS NULL"
            ),
            [],
            |r| r.get(0),
        )?;
        let mut stmt = conn.prepare(&format!(
            "SELECT {PHOTO_COLUMNS} FROM photos
             WHERE is_trashed = FALSE AND {SHOWN} AND date_taken IS NULL
             ORDER BY id DESC
             LIMIT ?1 OFFSET ?2"
        ))?;
        let mut photos: Vec<Photo> = stmt
            .query_map(rusqlite::params![limit as i64, offset as i64], photo_from)?
            .collect::<rusqlite::Result<_>>()?;
        drop(stmt);
        drop(conn);
        self.name_places(&mut photos);
        Ok(PhotoPage { photos, total })
    }

    fn note_looked(&self) {
        let now = chrono::Utc::now().to_rfc3339();
        let db = self.db.blocking_lock();
        let _ = db.conn.execute(
            "INSERT OR REPLACE INTO library_meta (key, value) VALUES (?1, ?2)",
            rusqlite::params![LAST_LOOKED_KEY, now],
        );
    }

    async fn note_looked_async(&self) {
        let now = chrono::Utc::now().to_rfc3339();
        let db = self.db.lock().await;
        let _ = db.conn.execute(
            "INSERT OR REPLACE INTO library_meta (key, value) VALUES (?1, ?2)",
            rusqlite::params![LAST_LOOKED_KEY, now],
        );
    }

    fn clear_places_cache(&self) {
        if let Some(places) = &self.places {
            places
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .known
                .clear();
        }
    }

    /// The original's place on disk. Only ever opened for reading.
    pub fn original(&self, photo: &Photo) -> Result<PathBuf> {
        self.on_disk(&photo.path)
    }

    pub(crate) fn on_disk(&self, path: &str) -> Result<PathBuf> {
        safe_join_relative(&self.root, path).map_err(|e| anyhow!("{e}"))
    }

    pub fn photos(&self, ids: &[i64]) -> Result<Vec<Photo>> {
        let mut all = self.photos_and_videos(ids)?;
        all.retain(|p| p.video.is_none());
        Ok(all)
    }

    /// The same, with videos as if they were photos.
    pub fn photos_and_videos(&self, ids: &[i64]) -> Result<Vec<Photo>> {
        let conn = self.dated();
        let mut found: HashMap<i64, Photo> = HashMap::with_capacity(ids.len());
        for chunk in ids.chunks(900) {
            let marks = vec!["?"; chunk.len()].join(",");
            let mut stmt = conn.prepare(&format!(
                "SELECT {PHOTO_COLUMNS} FROM photos
                 WHERE id IN ({marks}) AND is_trashed = FALSE"
            ))?;
            for photo in stmt.query_map(rusqlite::params_from_iter(chunk), photo_from)? {
                let photo = photo?;
                found.insert(photo.id, photo);
            }
        }
        let mut photos: Vec<Photo> = ids.iter().filter_map(|id| found.remove(id)).collect();
        drop(conn);
        self.name_places(&mut photos);
        Ok(photos)
    }

    /// One photo, or one video as if it were one.
    pub(crate) fn photo_or_video(&self, id: i64) -> Result<Option<Photo>> {
        let found = self
            .dated()
            .query_row(
                &format!("SELECT {PHOTO_COLUMNS} FROM photos WHERE id = ?1 AND is_trashed = FALSE"),
                [id],
                photo_from,
            )
            .optional()?;
        Ok(found.map(|mut photo| {
            self.name_places(std::slice::from_mut(&mut photo));
            photo
        }))
    }

    /// The index names a photo after the nearest big city, up to 100 km
    /// away, and not at all where there is none (most of Crete). A story
    /// wants the town it was in. Israel already has the finer names.
    pub(crate) fn name_places(&self, photos: &mut [Photo]) {
        let Some(places) = &self.places else { return };
        let mut places = places.lock().unwrap_or_else(|e| e.into_inner());
        for photo in photos {
            if let (Some(lat), Some(lon)) = (photo.lat, photo.lon) {
                if let Some((city, country)) = places.at(lat, lon) {
                    photo.city = Some(city);
                    photo.country = Some(country);
                }
            }
        }
    }

    /// Every photo taken from the first day to the last, in time order.
    pub fn photos_between(
        &self,
        first: chrono::NaiveDate,
        last: chrono::NaiveDate,
    ) -> Result<Vec<Photo>> {
        let conn = self.dated();
        let mut stmt = conn.prepare(&format!(
            "SELECT {PHOTO_COLUMNS} FROM photos
             WHERE is_trashed = FALSE AND media_type = 'photo' AND date_taken IS NOT NULL
               AND date(date_taken) BETWEEN ?1 AND ?2
             ORDER BY date_taken, id"
        ))?;
        let rows = stmt.query_map([first.to_string(), last.to_string()], photo_from)?;
        let mut photos: Vec<Photo> = rows.collect::<rusqlite::Result<_>>()?;
        drop(stmt);
        drop(conn);
        self.name_places(&mut photos);
        Ok(photos)
    }

    /// Find a photo again by where it was, or, when it moved, by what it is.
    pub fn find(&self, path: &str, hash: &str) -> Option<Photo> {
        let conn = self.dated();
        for (column, value) in [("file_path", path), ("file_hash", hash)] {
            let found = conn
                .query_row(
                    &format!(
                        "SELECT {PHOTO_COLUMNS} FROM photos
                         WHERE {column} = ?1 AND is_trashed = FALSE LIMIT 1"
                    ),
                    [value],
                    photo_from,
                )
                .ok();
            if let Some(mut photo) = found {
                drop(conn);
                self.name_places(std::slice::from_mut(&mut photo));
                return Some(photo);
            }
        }
        None
    }

    /// The trips in the photos, newest first ([`found`]), split and joined as
    /// the person said. Those that are "Not a trip" are still among them.
    pub fn journeys(&self) -> Vec<Journey> {
        self.look_for_trips()
            .map(|all| all.to_vec())
            .unwrap_or_else(|e| {
                tracing::warn!("couldn't look for trips: {e}");
                Vec::new()
            })
    }

    fn look_for_trips(&self) -> Result<Arc<Vec<Journey>>> {
        let photos = found::state(&self.dated())?;
        let answers = self.answers.version();
        let mut kept = self.trips.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(k) = kept.as_ref() {
            if k.photos == photos && k.answers == answers {
                return Ok(k.trips.clone());
            }
        }
        let conn = self.apart()?;
        let found = match kept.as_ref().filter(|k| k.photos == photos) {
            Some(k) => k.found.clone(),
            None => Arc::new(found::all(&conn)?),
        };
        let trips = Arc::new(self.answers.apply(&conn, found.to_vec())?);
        *kept = Some(FoundTrips {
            photos,
            answers,
            found,
            trips: trips.clone(),
        });
        Ok(trips)
    }

    pub fn journey(&self, id: &str) -> Option<Journey> {
        self.journeys().into_iter().find(|j| j.id == id)
    }

    /// Photos that would only be in the way: screenshots, documents,
    /// receipts. Needs the visual model; without it, screenshots by name.
    pub fn clutter(&self, ids: &[i64]) -> HashSet<i64> {
        let conn = self.conn();
        let mut out = HashSet::new();
        for chunk in ids.chunks(900) {
            let marks = vec!["?"; chunk.len()].join(",");
            let Ok(mut stmt) = conn.prepare(&format!(
                "SELECT id FROM photos WHERE id IN ({marks})
                   AND (file_name LIKE '%screenshot%' OR file_path LIKE '%/Screenshots/%'
                        OR file_name LIKE '%screen shot%')"
            )) else {
                return out;
            };
            let rows = stmt.query_map(rusqlite::params_from_iter(chunk), |r| r.get::<_, i64>(0));
            if let Ok(rows) = rows {
                out.extend(rows.flatten());
            }
        }
        out
    }

    /// What each photo shows, where the visual model has looked at it: its
    /// scene ("beach", "trek") and up to three things in it.
    pub fn seen(&self, ids: &[i64]) -> HashMap<i64, Seen> {
        let conn = self.conn();
        let mut out: HashMap<i64, Seen> = HashMap::new();
        for chunk in ids.chunks(900) {
            let marks = vec!["?"; chunk.len()].join(",");
            let sql = format!(
                "SELECT p.id, s.scene, c.concepts FROM photos p
                 LEFT JOIN photo_scenes s ON s.photo_id = p.id
                 LEFT JOIN photo_concepts c ON c.photo_id = p.id
                 WHERE p.id IN ({marks}) AND (s.scene IS NOT NULL OR c.concepts IS NOT NULL)"
            );
            let Ok(mut stmt) = conn.prepare(&sql) else {
                return out;
            };
            let rows = stmt.query_map(rusqlite::params_from_iter(chunk), |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    Seen {
                        scene: r.get(1)?,
                        things: r
                            .get::<_, Option<String>>(2)?
                            .unwrap_or_default()
                            .split(',')
                            .map(|s| s.trim().to_string())
                            .filter(|s| !s.is_empty())
                            .collect(),
                    },
                ))
            });
            if let Ok(rows) = rows {
                out.extend(rows.flatten());
            }
        }
        out
    }

    /// A small copy of a photo, made on first use and kept.
    pub fn thumb(&self, photo: &Photo, size: ThumbnailSize) -> Result<PathBuf> {
        let original = self.original(photo)?;
        self.thumbs
            .generate_thumbnail(&original, &photo.hash, photo.orientation, size)
            .map_err(|e| anyhow!("{e}"))
    }

    /// Look through the folder for new photos, read when and where they were
    /// taken, name the places, and measure them for picking.
    pub async fn scan(self: Arc<Self>, job: Handle) -> Result<u64> {
        let added = self.clone().read_new(job.clone()).await?;
        self.prepare(job).await?;
        Ok(added)
    }

    /// The first half of [`Library::scan`]: afterwards new photos have their
    /// dates and places, and can go into trips.
    pub async fn read_new(self: Arc<Self>, job: Handle) -> Result<u64> {
        let this = self.clone();
        tokio::task::spawn_blocking(move || this.read_videos_once()).await??;
        job.step("Looking for photos", 0, 0);
        let (progress, scan) = smriti::services::scanner::start_scan(
            self.root.clone(),
            self.db.clone(),
            job.cancel.clone(),
            false,
        );
        while let Ok(p) = progress.recv().await {
            job.step(format!("Looking for photos: {} found", p.files_found), 0, 0);
        }
        let report = scan.await?;
        job.check()?;
        if report.files_inserted == 0 && report.error_count > 0 && self.photo_count() == 0 {
            bail!(
                "The folder couldn't be read: {}",
                report.errors.first().map(String::as_str).unwrap_or("")
            );
        }

        let (progress, details) = smriti::services::metadata_processor::start_metadata_job(
            self.root.clone(),
            self.db.clone(),
            job.cancel.clone(),
        );
        while let Ok(p) = progress.recv().await {
            if p.stage.as_deref() == Some("error") {
                bail!(p
                    .message
                    .unwrap_or_else(|| "Photo details couldn't be read".into()));
            }
            job.step("Reading dates and places", p.done, p.total);
        }
        details.await?;
        job.check()?;

        let this = self.clone();
        tokio::task::spawn_blocking(move || -> Result<()> {
            // That also read what a stopped "read all again" had left.
            if this.under_way(Step::Details).is_some() {
                this.step_done(Step::Details)?;
            }
            Ok(())
        })
        .await??;
        self.clear_places_cache();
        self.note_looked_async().await;
        Ok(report.files_inserted)
    }

    /// The second half: small copies, and measuring photos for picking.
    pub async fn prepare(self: Arc<Self>, job: Handle) -> Result<()> {
        let watch = job.clone();
        tokio::task::spawn_blocking(move || self.prepare_photos(&watch)).await??;
        job.check()
    }

    /// Whether this library's place names came from older naming rules (or none yet).
    pub fn needs_place_backfill(&self) -> bool {
        if !smriti::db::geonames::geonames_db_path().is_file() {
            return false;
        }
        names_outdated(&self.conn(), &naming_version())
    }

    /// Name places for photos with coordinates when the naming rules changed
    /// since this library was last named. Runs once per naming version and
    /// resumes cleanly after a stop.
    pub fn backfill_places_if_needed(&self, job: &Handle) -> Result<u64> {
        let path = smriti::db::geonames::geonames_db_path();
        if !path.is_file() {
            return Ok(0);
        }
        let version = naming_version();
        if !names_outdated(&self.conn(), &version) {
            return Ok(0);
        }
        let (updated, cleared) = self.geocode_photos(&path, job, true, &version)?;
        Ok(updated + cleared)
    }

    /// Name the places again for every photo with coordinates, without touching
    /// dates, coordinates, favourites or people.
    pub fn rename_places(&self, job: &Handle) -> Result<u64> {
        let path = smriti::db::geonames::geonames_db_path();
        if !path.is_file() {
            bail!("Offline place names aren't installed on this computer yet.");
        }
        let version = naming_version();
        let (updated, _) = self.geocode_photos(&path, job, true, &version)?;
        Ok(updated)
    }

    fn geocode_photos(
        &self,
        geonames_path: &Path,
        job: &Handle,
        force_refresh: bool,
        version: &str,
    ) -> Result<(u64, u64)> {
        let rows: Vec<(i64, f64, f64)> = {
            let conn = self.conn();
            let sql = if force_refresh {
                "SELECT id, gps_latitude, gps_longitude FROM photos
                 WHERE is_trashed = FALSE
                   AND gps_latitude IS NOT NULL AND gps_longitude IS NOT NULL
                 ORDER BY id"
            } else {
                "SELECT id, gps_latitude, gps_longitude FROM photos
                 WHERE is_trashed = FALSE
                   AND gps_latitude IS NOT NULL AND gps_longitude IS NOT NULL
                   AND (location_city IS NULL OR location_city = '')
                 ORDER BY id"
            };
            let mut stmt = conn.prepare(sql)?;
            let mapped = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
            mapped.collect::<rusqlite::Result<_>>()?
        };

        if rows.is_empty() {
            if force_refresh {
                self.record_geocoding_version(version)?;
            }
            return Ok((0, 0));
        }

        let geocoder = GeocodingService::new(geonames_path)
            .map_err(|e| anyhow!("Offline place names couldn't be opened: {e}"))?
            .with_places(PlacesIndex::open_default());

        if let Err(e) = Database::backup(&self.root, 1) {
            tracing::warn!("no backup before naming places: {e}");
        }

        let total = rows.len() as u64;
        let mut done = 0u64;
        let mut updated = 0u64;
        let mut cleared = 0u64;
        job.step("Naming places", 0, total);
        for chunk in rows.chunks(200) {
            job.check()?;
            let mut db = self.db.blocking_lock();
            let tx = db.conn.transaction()?;
            {
                let mut set_place = tx.prepare(
                    "UPDATE photos SET location_city = ?1, location_country = ?2 WHERE id = ?3",
                )?;
                let mut clear_place = tx.prepare(
                    "UPDATE photos SET location_city = NULL, location_country = NULL WHERE id = ?1",
                )?;
                for &(id, lat, lon) in chunk {
                    match geocoder.reverse_geocode(lat, lon) {
                        Some(found) => {
                            set_place.execute(rusqlite::params![found.city, found.country, id])?;
                            updated += 1;
                        }
                        None if force_refresh => {
                            clear_place.execute([id])?;
                            cleared += 1;
                        }
                        None => {}
                    }
                }
            }
            tx.commit()?;
            done += chunk.len() as u64;
            job.step("Naming places", done, total);
        }
        job.check()?;
        // Only record the version once every photo is done, so a stopped run
        // carries on next time.
        if force_refresh {
            self.record_geocoding_version(version)?;
        }
        self.clear_places_cache();
        self.note_looked();
        Ok((updated, cleared))
    }

    fn record_geocoding_version(&self, version: &str) -> Result<()> {
        let db = self.db.blocking_lock();
        db.conn.execute(
            "INSERT INTO library_meta (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            rusqlite::params![GEOCODING_VERSION_KEY, version],
        )?;
        Ok(())
    }

    /// Whether the library has photos in Israel and the finer Israeli village
    /// list isn't installed yet (and isn't already downloading or backed off).
    pub fn needs_detailed_country(&self) -> bool {
        if std::env::var_os("WAYLEAF_OFFLINE").is_some() {
            return false;
        }
        let geonames = smriti::db::geonames::geonames_db_path();
        if !geonames.is_file() {
            return false;
        }
        if places::installed(&places::places_db_path())
            .iter()
            .any(|c| c.code == DETAILED_COUNTRY)
        {
            return false;
        }
        {
            let state = places_download();
            if state.running
                || state
                    .failed
                    .get(DETAILED_COUNTRY)
                    .is_some_and(|t| t.elapsed() < PLACES_RETRY_AFTER)
            {
                return false;
            }
        }
        let Ok(geo) = GeocodingService::new(&geonames) else {
            return false;
        };
        places::countries_with_photos(&self.conn(), &geo)
            .iter()
            .any(|(code, _)| code == DETAILED_COUNTRY)
    }

    /// Download Israel's GeoNames place list once when the library has photos
    /// there, so Israeli photos get village names instead of big cities.
    /// Returns `Ok(true)` when newly installed, `Ok(false)` when already
    /// present, not needed, offline, or backed off.
    pub fn ensure_detailed_country(&self) -> Result<bool> {
        if std::env::var_os("WAYLEAF_OFFLINE").is_some() {
            return Ok(false);
        }
        let geonames = smriti::db::geonames::geonames_db_path();
        let Ok(geo) = GeocodingService::new(&geonames) else {
            return Ok(false);
        };
        let has_country = places::countries_with_photos(&self.conn(), &geo)
            .iter()
            .any(|(code, _)| code == DETAILED_COUNTRY);
        drop(geo);
        if !has_country {
            return Ok(false);
        }

        let db = places::places_db_path();
        if places::installed(&db)
            .iter()
            .any(|c| c.code == DETAILED_COUNTRY)
        {
            return Ok(false);
        }

        {
            let mut state = places_download();
            if state.running
                || state
                    .failed
                    .get(DETAILED_COUNTRY)
                    .is_some_and(|t| t.elapsed() < PLACES_RETRY_AFTER)
            {
                return Ok(false);
            }
            state.running = true;
        }
        struct Running;
        impl Drop for Running {
            fn drop(&mut self) {
                places_download().running = false;
            }
        }
        let _guard = Running;

        tracing::info!("places: downloading {DETAILED_COUNTRY}");
        match places::fetch_country(&db, DETAILED_COUNTRY) {
            Ok(n) => {
                places_download().failed.remove(DETAILED_COUNTRY);
                tracing::info!("places: {DETAILED_COUNTRY} installed, {n} places");
                Ok(true)
            }
            Err(DownloadError::Offline(e)) => {
                places_download()
                    .failed
                    .insert(DETAILED_COUNTRY.to_string(), Instant::now());
                tracing::info!("places: offline, trying later: {e}");
                Ok(false)
            }
            Err(DownloadError::Failed(e)) => {
                places_download()
                    .failed
                    .insert(DETAILED_COUNTRY.to_string(), Instant::now());
                tracing::warn!("places: {DETAILED_COUNTRY} failed: {e}");
                Ok(false)
            }
        }
    }

    /// Read dates and places from every present photo file again, except
    /// those with details from a Google Takeout. Leaves favourites, named
    /// people and trips alone. After a stop, carries on with the photos that
    /// were left.
    pub async fn reread_all(self: Arc<Self>, job: Handle) -> Result<u64> {
        let this = self.clone();
        let watch = job.clone();
        let present = tokio::task::spawn_blocking(move || -> Result<u64> {
            if this.under_way(Step::Details).is_some() {
                return Ok(this.photo_count() as u64);
            }
            if let Err(e) = Database::backup(&this.root, 1) {
                tracing::warn!("no backup before reading photos again: {e}");
            }
            let rows: Vec<(i64, String)> = {
                let conn = this.conn();
                let mut stmt = conn.prepare(
                    // Google Photos knew more than the files it handed out: what
                    // came with a Takeout isn't in them to be read again.
                    "SELECT id, file_path FROM photos
                     WHERE is_trashed = FALSE AND media_type = 'photo'
                       AND COALESCE(date_taken_source, '') != 'google_takeout'
                       AND file_path NOT IN (SELECT file_path FROM google_takeout_items
                                             WHERE metadata_json IS NOT NULL)
                     ORDER BY id",
                )?;
                let mapped = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
                mapped.collect::<rusqlite::Result<_>>()?
            };
            let total = rows.len() as u64;
            watch.step("Checking photo files", 0, total);
            let mut ids = Vec::with_capacity(rows.len());
            for (i, (id, rel)) in rows.into_iter().enumerate() {
                if i % 200 == 0 {
                    watch.check()?;
                    watch.step("Checking photo files", i as u64, total);
                }
                if safe_join_relative(&this.root, &rel).is_ok_and(|p| p.is_file()) {
                    ids.push(id);
                }
            }
            watch.check()?;
            for chunk in ids.chunks(500) {
                watch.check()?;
                let mut db = this.db.blocking_lock();
                let tx = db.conn.transaction()?;
                {
                    let mut stmt =
                        tx.prepare("UPDATE photos SET metadata_extracted = FALSE WHERE id = ?1")?;
                    for &id in chunk {
                        stmt.execute([id])?;
                    }
                }
                tx.commit()?;
            }
            this.begin(Step::Details)?;
            Ok(ids.len() as u64)
        })
        .await??;
        job.check()?;

        if present > 0 {
            let (progress, details) = smriti::services::metadata_processor::start_metadata_job(
                self.root.clone(),
                self.db.clone(),
                job.cancel.clone(),
            );
            while let Ok(p) = progress.recv().await {
                if p.stage.as_deref() == Some("error") {
                    bail!(p
                        .message
                        .unwrap_or_else(|| "Photo details couldn't be read".into()));
                }
                job.step("Reading dates and places", p.done, p.total);
            }
            details.await?;
            job.check()?;
        }

        let this = self.clone();
        tokio::task::spawn_blocking(move || this.step_done(Step::Details)).await??;
        self.clear_places_cache();
        self.note_looked_async().await;
        Ok(present)
    }

    /// Thumbnails, then sharpness and look-alikes measured from them.
    fn prepare_photos(&self, job: &Handle) -> Result<()> {
        let mut failed: HashSet<i64> = HashSet::new();
        let total: i64 = self.db.blocking_lock().conn.query_row(
            "SELECT COUNT(*) FROM photos WHERE thumbnailed = FALSE AND is_trashed = FALSE
             AND media_type = 'photo'",
            [],
            |r| r.get(0),
        )?;
        let mut done = 0u64;
        let mut last_id = 0i64;
        loop {
            job.check()?;
            job.step("Making small copies", done, total.max(0) as u64);
            // By id, so one that can't be read is passed once and not again.
            let chunk: Vec<(i64, String, String, i32)> = {
                let db = self.db.blocking_lock();
                let mut stmt = db.conn.prepare(
                    "SELECT id, file_path, file_hash, COALESCE(orientation, 1) FROM photos
                     WHERE thumbnailed = FALSE AND is_trashed = FALSE AND media_type = 'photo'
                       AND id > ?1 ORDER BY id LIMIT 48",
                )?;
                let rows = stmt.query_map([last_id], |r| {
                    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
                })?;
                rows.collect::<rusqlite::Result<_>>()?
            };
            let Some(last) = chunk.last() else { break };
            last_id = last.0;
            let work: Vec<(PathBuf, String, i32)> = chunk
                .iter()
                .map(|(_, path, hash, turn)| {
                    let at = safe_join_relative(&self.root, path).unwrap_or_default();
                    (at, hash.clone(), *turn)
                })
                .collect();
            let results = self.thumbs.generate_background_batch(
                &work,
                ThumbnailSize::Medium,
                false,
                &job.cancel,
            );
            let mut db = self.db.blocking_lock();
            let tx = db.conn.transaction()?;
            for ((id, path, hash, _), result) in chunk.iter().zip(results) {
                match result {
                    Some(Ok(_)) => {
                        self.failures.clear(*id);
                        tx.execute(
                            "UPDATE photos SET thumbnail_path = ?1, thumbnailed = TRUE
                             WHERE id = ?2 AND file_hash = ?3",
                            rusqlite::params![saved_thumbnail(hash), id, hash],
                        )?;
                    }
                    Some(Err(e)) => {
                        let reason = self.failures.record(*id, path, &e);
                        tracing::debug!("no small copy of photo {id}: {reason}");
                        failed.insert(*id);
                    }
                    None => {}
                }
            }
            tx.commit()?;
            done += chunk.len() as u64;
        }
        if !failed.is_empty() {
            let ids: Vec<i64> = failed.iter().copied().collect();
            let reasons: Vec<String> = self
                .failures
                .counts_for(&ids)
                .into_iter()
                .take(5)
                .map(|(text, n)| format!("{text} ({n})"))
                .collect();
            if reasons.is_empty() {
                tracing::warn!("{} photos couldn't be opened", failed.len());
            } else {
                tracing::warn!(
                    "{} photos couldn't be opened: {}",
                    failed.len(),
                    reasons.join("; ")
                );
            }
        }

        // On a connection of their own: these take a while on a new library
        // and nothing else should wait for them.
        let conn = smriti::db::open_secondary(&smriti::db::db_path_for(&self.root))?;
        let mut measured = 0u64;
        loop {
            job.check()?;
            job.step("Checking sharpness", measured, total.max(0) as u64);
            match smriti::services::quality::measure_pending(&conn, &self.root, 200) {
                Ok(0) => break,
                Ok(n) => measured += n as u64,
                Err(e) => bail!("{e}"),
            }
        }
        job.step("Finding look-alikes", 0, 0);
        smriti::services::duplicate_detector::DuplicateDetector::find_perceptual_duplicates_with_progress(
            &conn,
            &self.root,
            &HashSet::new(),
            Some(&job.cancel),
            |_| {},
        )?;
        Ok(())
    }

    /// Look at every photo with the on-device visual model, when it is
    /// installed: scenes and things, for picking photos and telling a beach
    /// week from a city break.
    pub fn look(&self, job: &Handle) -> Result<()> {
        if !SemanticSearchService::model_assets_installed() {
            return Ok(());
        }
        let search = SemanticSearchService::new(&self.root);
        let mut conn = smriti::db::open_secondary(&smriti::db::db_path_for(&self.root))?;
        let (looked, by_another): (bool, bool) = conn.query_row(
            "SELECT COUNT(*) > 0, COALESCE(SUM(model_key != ?1), 0) > 0
             FROM semantic_index_state WHERE status = 'indexed'",
            [SEMANTIC_MODEL_KEY],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        if !looked {
            self.step_done(Step::Look)?;
        } else if by_another && self.step_outdated(Step::Look) {
            // A new model has every photo to look at. That can take hours,
            // so it waits until the person asks for it.
            return Ok(());
        }
        let total = search.index_stats(&conn)?.pending;
        if total > 0 {
            job.step(LOOKING, 0, total);
            let mut runner = SemanticSearchService::image_runner().map_err(|e| anyhow!("{e}"))?;
            let mut done = 0;
            look_at_waiting(&search, &mut conn, &mut runner, job, |n| {
                done += n;
                job.step(LOOKING, done, total);
            })?;
        }
        let unlabelled: i64 = conn.query_row(
            "SELECT COUNT(*) FROM semantic_index_state s WHERE s.status = 'indexed'
               AND NOT EXISTS (SELECT 1 FROM photo_scenes x WHERE x.photo_id = s.photo_id)",
            [],
            |r| r.get(0),
        )?;
        if unlabelled > 0 {
            name_what_is_seen(&conn, &search, job)?;
        }
        Ok(())
    }

    /// Look at every photo anew, also those looked at before. What was seen
    /// in a photo stays until it has been looked at again, and after a stop
    /// it carries on with the ones that are left.
    pub fn look_again(&self, job: &Handle) -> Result<u64> {
        if !crate::ai::eye_ready() {
            bail!("Wayleaf can't see what photos show yet. Settings has the download for that.");
        }
        let search = SemanticSearchService::new(&self.root);
        let mut runner = SemanticSearchService::image_runner().map_err(|e| anyhow!("{e}"))?;
        let looked = self.go_over_again(job, |conn, tell| {
            look_at_waiting(&search, conn, &mut runner, job, tell)
        })?;
        let conn = smriti::db::open_secondary(&smriti::db::db_path_for(&self.root))?;
        conn.execute_batch("BEGIN; DELETE FROM photo_scenes; DELETE FROM photo_concepts; COMMIT;")?;
        name_what_is_seen(&conn, &search, job)?;
        self.step_done(Step::Look)?;
        Ok(looked)
    }

    /// Hand every photo not looked at since the going over began to `look`,
    /// a few at a time. `look` does all that are waiting, and says how many.
    fn go_over_again(
        &self,
        job: &Handle,
        mut look: impl FnMut(&mut Connection, &mut dyn FnMut(u64)) -> Result<()>,
    ) -> Result<u64> {
        const LEFT: &str = "FROM semantic_index_state s JOIN photos p ON p.id = s.photo_id
             WHERE s.model_key = ?1 AND s.status IN ('indexed', 'failed')
               AND s.updated_at < ?2 AND p.is_trashed = FALSE";
        let since = match self.under_way(Step::Look) {
            Some(since) => since,
            None => self.begin(Step::Look)?,
        };
        let mut conn = smriti::db::open_secondary(&smriti::db::db_path_for(&self.root))?;
        let key = rusqlite::params![SEMANTIC_MODEL_KEY, since];
        let left: u64 = conn.query_row(&format!("SELECT COUNT(*) {LEFT}"), key, |r| {
            r.get::<_, i64>(0)
        })? as u64;
        let waiting = SemanticSearchService::new(&self.root)
            .index_stats(&conn)?
            .pending;
        let total = (self.photo_count() as u64).max(left + waiting);
        let mut done = total - left - waiting;
        job.step(LOOKING, done, total);
        // By number, so this ends even if the clock was set back.
        let mut last = 0i64;
        loop {
            job.check()?;
            look(&mut conn, &mut |n| {
                done += n;
                job.step(LOOKING, done.min(total), total);
            })?;
            let some: Vec<i64> = conn
                .prepare(&format!(
                    "SELECT s.photo_id {LEFT} AND s.photo_id > ?3 ORDER BY s.photo_id LIMIT 16"
                ))?
                .query_map(rusqlite::params![SEMANTIC_MODEL_KEY, since, last], |r| {
                    r.get(0)
                })?
                .collect::<rusqlite::Result<_>>()?;
            let Some(&end) = some.last() else { break };
            last = end;
            job.check()?;
            let tx = conn.transaction()?;
            for id in &some {
                tx.execute(
                    "UPDATE semantic_index_state SET status = 'pending'
                     WHERE photo_id = ?1 AND model_key = ?2",
                    rusqlite::params![id, SEMANTIC_MODEL_KEY],
                )?;
            }
            tx.commit()?;
        }
        Ok(total)
    }

    pub fn close(&self) {
        if let Ok(db) = self.db.try_lock() {
            db.checkpoint_truncate();
        }
    }
}

const LOOKING: &str = "Looking at photos on this computer";

/// Look at every photo that waits for it. `tell` hears how many were done.
fn look_at_waiting(
    search: &SemanticSearchService,
    conn: &mut Connection,
    runner: &mut SemanticImageRunner,
    job: &Handle,
    mut tell: impl FnMut(u64),
) -> Result<()> {
    let never = AtomicBool::new(false);
    loop {
        job.check()?;
        let out = search
            .index_next_batch(conn, runner, 16, &never)
            .map_err(|e| anyhow!("{e}"))?;
        if out.done {
            return Ok(());
        }
        tell(out.processed);
    }
}

fn name_what_is_seen(
    conn: &Connection,
    search: &SemanticSearchService,
    job: &Handle,
) -> Result<()> {
    use smriti::services::{concepts, scenes};
    job.step("Naming what's in them", 0, 0);
    let mut text = SemanticSearchService::model_runner().map_err(|e| anyhow!("{e}"))?;
    let scene = scenes::SceneModel::new(&mut text).map_err(|e| anyhow!("{e}"))?;
    scenes::label_pending(conn, search, &scene).map_err(|e| anyhow!("{e}"))?;
    let concept = concepts::ConceptModel::new(&mut text).map_err(|e| anyhow!("{e}"))?;
    concepts::label_pending(conn, search, &concept).map_err(|e| anyhow!("{e}"))?;
    Ok(())
}

/// The towns of the world, remembering spots already asked about.
struct Places {
    towns: GeocodingService,
    known: HashMap<(i32, i32), Option<(String, String)>>,
}

impl Places {
    fn open() -> Option<Self> {
        let file = smriti::db::geonames::geonames_db_path();
        file.is_file()
            .then(|| GeocodingService::new(&file).ok())?
            .map(|towns| Self {
                towns,
                known: HashMap::new(),
            })
    }

    /// The town at a spot, or `None` in Israel, where the index's own name
    /// is the finer one, and far from everywhere.
    fn at(&mut self, lat: f64, lon: f64) -> Option<(String, String)> {
        const FAR_KM: f64 = 60.0;
        let spot = ((lat * 200.0).round() as i32, (lon * 200.0).round() as i32);
        if let Some(known) = self.known.get(&spot) {
            return known.clone();
        }
        let detailed = self.towns.country_code_at(lat, lon).as_deref() == Some(DETAILED_COUNTRY);
        let found = (!detailed)
            .then(|| self.towns.nearest_place(lat, lon, FAR_KM))
            .flatten()
            .map(|p| (p.name, p.country));
        self.known.insert(spot, found.clone());
        found
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Seen {
    pub scene: Option<String>,
    pub things: Vec<String>,
}

/// As Smriti records it, so both find the same file.
fn saved_thumbnail(hash: &str) -> String {
    format!(
        ".photovault/thumbnails/medium/v2/{}/{hash}.jpg",
        &hash[..2.min(hash.len())]
    )
}

fn leave_out(conn: &Connection, root: &Path, folder: &Path) -> Result<()> {
    let (Ok(root), Ok(folder)) = (root.canonicalize(), folder.canonicalize()) else {
        return Ok(());
    };
    let Ok(inside) = folder.strip_prefix(&root) else {
        return Ok(());
    };
    let relative = smriti::services::path_util::relative_path_for_storage(inside);
    if relative.is_empty() {
        return Ok(());
    }
    let repo = ExcludedFolderRepo::new(conn);
    if !repo.relative_paths()?.contains(&relative) {
        repo.insert_and_remove_indexed(&relative)?;
    }
    Ok(())
}

/// A folder for the folder picker.
#[derive(Debug, Serialize)]
pub struct Folder {
    pub name: String,
    pub path: String,
    /// Smriti has an index there already.
    pub indexed: bool,
}

#[derive(Debug, Serialize)]
pub struct Folders {
    /// Empty at the top, where the drives are.
    pub path: String,
    pub parent: Option<String>,
    pub folders: Vec<Folder>,
}

/// What's inside a folder, or the drives when none is given.
pub fn folders(path: Option<&Path>) -> Result<Folders> {
    let Some(path) = path else {
        return Ok(Folders {
            path: String::new(),
            parent: None,
            folders: drives(),
        });
    };
    let mut folders: Vec<Folder> = std::fs::read_dir(path)
        .with_context(|| format!("{} can't be opened", path.display()))?
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            let hidden = name.starts_with('.')
                || name.starts_with('$')
                || name == "System Volume Information";
            (!hidden).then(|| folder(&e.path(), name))
        })
        .collect();
    folders.sort_by_key(|f| f.name.to_lowercase());
    Ok(Folders {
        path: path.display().to_string(),
        // Above a drive's top folder are the drives.
        parent: Some(
            path.parent()
                .map(|p| p.display().to_string())
                .unwrap_or_default(),
        ),
        folders,
    })
}

fn folder(path: &Path, name: String) -> Folder {
    Folder {
        name,
        indexed: smriti::db::db_path_for(path).is_file(),
        path: path.display().to_string(),
    }
}

#[cfg(windows)]
fn drives() -> Vec<Folder> {
    ('A'..='Z')
        .map(|letter| PathBuf::from(format!("{letter}:\\")))
        // A and B were floppies: asking for them can hang for seconds.
        .filter(|p| p > Path::new("B:\\") && p.is_dir())
        .map(|p| folder(&p, p.display().to_string()))
        .collect()
}

#[cfg(not(windows))]
fn drives() -> Vec<Folder> {
    let mut out: Vec<Folder> = Vec::new();
    if let Some(home) = dirs::home_dir() {
        out.push(folder(&home, "Home".into()));
    }
    for base in ["/media", "/run/media", "/mnt", "/Volumes"] {
        if Path::new(base).is_dir() {
            out.push(folder(Path::new(base), base.into()));
        }
    }
    out.push(folder(Path::new("/"), "/".into()));
    out
}

/// Stop a scan from outside, for shutting down.
pub fn stop(cancel: &AtomicBool) {
    cancel.store(true, Ordering::Relaxed);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A library of photos that were all looked at a while ago.
    fn looked_at(photos: i64) -> (Library, tempfile::TempDir) {
        let root = tempfile::tempdir().unwrap();
        let library = Library::open(root.path(), &[]).unwrap();
        for id in 1..=photos {
            let conn = library.conn();
            conn.execute(
                "INSERT INTO photos (id, file_path, file_name, file_hash, file_size, media_type)
                 VALUES (?1, ?1 || '.jpg', ?1 || '.jpg', 'hash' || ?1, 1, 'photo')",
                [id],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO semantic_index_state (photo_id, model_key, status, updated_at)
                 VALUES (?1, ?2, 'indexed', '2026-01-01 00:00:00')",
                rusqlite::params![id, SEMANTIC_MODEL_KEY],
            )
            .unwrap();
        }
        (library, root)
    }

    /// Looks at everything that waits, as the model would, and notes which.
    fn look(conn: &Connection, seen: &mut Vec<i64>) -> u64 {
        let ids: Vec<i64> = conn
            .prepare("SELECT photo_id FROM semantic_index_state WHERE status = 'pending'")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        conn.execute(
            "UPDATE semantic_index_state SET status = 'indexed', updated_at = '2999-01-01 00:00:00'
             WHERE status = 'pending'",
            [],
        )
        .unwrap();
        seen.extend(&ids);
        ids.len() as u64
    }

    #[test]
    fn looking_again_stops_and_carries_on() {
        let (library, _root) = looked_at(50);
        assert!(!library.step_outdated(Step::Look));
        let mut seen = Vec::new();
        let job = Handle::quiet();
        let stopped = library.go_over_again(&job, |conn, tell| {
            tell(look(conn, &mut seen));
            if seen.len() >= 20 {
                job.cancel.store(true, Ordering::Relaxed);
            }
            Ok(())
        });
        assert!(stopped.is_err());
        assert!((20..50).contains(&seen.len()), "{}", seen.len());
        // Those it didn't get to are still known as they were.
        let known: i64 = library
            .conn()
            .query_row(
                "SELECT COUNT(*) FROM semantic_index_state WHERE status = 'indexed'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(known, 50);
        assert!(library.under_way(Step::Look).is_some());

        library
            .go_over_again(&Handle::quiet(), |conn, tell| {
                tell(look(conn, &mut seen));
                Ok(())
            })
            .unwrap();
        seen.sort();
        assert_eq!(seen, (1..=50).collect::<Vec<_>>(), "each photo once");
    }
}
