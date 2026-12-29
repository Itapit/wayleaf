//! Adding new photos into the library folder safely.
//!
//! Until this module, Wayleaf only read the photo folder. Here it may add new
//! files to it, and only this way:
//! - Existing files are never overwritten, moved, or modified.
//! - A photo already in the library by full-file SHA-256 content hash is reused
//!   and not copied again.
//! - Every copy streams to a hidden `.part` file first, syncs to disk, and
//!   atomically claims an unused final name. An interrupted copy or full drive
//!   deletes `.part` and never leaves a half-copied file under a final name.
//! - What was copied before a failure or a stop still goes into the trip, and
//!   adding the same files again finds them instead of copying them twice.

use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{anyhow, bail, Context, Result};
use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::app::App;
use crate::engine::{Library, Photo};
use crate::jobs::{Event, Handle};
use crate::paths::write_replace;
use crate::story;

pub const FOLDER_LAYOUT_KEY: &str = "wayleaf.folder_layout";
/// Maximum single photo file size accepted over local HTTP (256 MB).
pub const MAX_FILE_BYTES: usize = 256 * 1024 * 1024;

const MONTH_NAMES: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

const SUPPORTED_PHOTO_EXTS: &[&str] = &[
    "jpg", "jpeg", "png", "webp", "heic", "heif", "gif", "bmp", "tif", "tiff", "avif", "dng",
    "cr2", "cr3", "nef", "arw", "orf", "rw2", "raf", "pef", "srw", "raw",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FolderLayout {
    /// e.g. `2026/07`
    YearMonthNumber,
    /// e.g. `2026/July`
    YearMonthName,
}

impl FolderLayout {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::YearMonthNumber => "year_month_number",
            Self::YearMonthName => "year_month_name",
        }
    }

    pub fn from_meta(value: &str) -> Option<Self> {
        match value {
            "year_month_number" => Some(Self::YearMonthNumber),
            "year_month_name" => Some(Self::YearMonthName),
            _ => None,
        }
    }

    pub fn subfolder(self, date: Option<NaiveDate>) -> PathBuf {
        let Some(date) = date else {
            return PathBuf::from("No date");
        };
        let year = format!("{:04}", date.year());
        let month = match self {
            Self::YearMonthNumber => format!("{:02}", date.month()),
            Self::YearMonthName => MONTH_NAMES[(date.month() - 1) as usize].to_string(),
        };
        PathBuf::from(year).join(month)
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct LayoutInfo {
    pub saved: Option<FolderLayout>,
    pub detected: Option<FolderLayout>,
    pub effective: Option<FolderLayout>,
    pub prefix: Option<String>,
    pub example_number: String,
    pub example_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StagedFile {
    pub seq: u64,
    pub name: String,
    pub size: u64,
    pub content_hash: String,
    /// Real capture date from EXIF or filename (never mtime).
    pub date: Option<NaiveDate>,
    /// Existing library photo ID when content hash already matched.
    pub duplicate_photo_id: Option<i64>,
    /// Relative path inside the batch directory when a file was kept for copying.
    pub stored: Option<String>,
    /// The file's own time where it came from, in milliseconds since 1970.
    #[serde(default)]
    pub modified: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ImportSummary {
    pub copied: usize,
    pub reused: usize,
    pub attached: usize,
    /// Files that didn't make it into the photo folder.
    pub left_out: usize,
    /// What the person should know, when not everything went in.
    pub message: Option<String>,
}

pub fn is_supported_photo(name: &str) -> bool {
    let ext = name
        .rsplit(['/', '\\'])
        .next()
        .and_then(|base| base.rsplit_once('.').map(|(_, e)| e))
        .map(|e| e.to_ascii_lowercase())
        .unwrap_or_default();
    SUPPORTED_PHOTO_EXTS.contains(&ext.as_str())
}

/// Turn any incoming filename into a safe single-segment filename for Windows
/// and Linux, preserving its extension.
pub fn sanitize_filename(raw: &str) -> String {
    let base = raw.rsplit(['/', '\\']).next().unwrap_or("").trim();
    let mut cleaned: String = base
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') {
                '_'
            } else {
                c
            }
        })
        .collect();
    cleaned = cleaned
        .trim_start_matches('.')
        .trim_end_matches(['.', ' '])
        .to_string();
    if cleaned.is_empty() {
        return "photo.jpg".to_string();
    }
    let (stem, ext) = match cleaned.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() && !e.is_empty() && e.len() <= 10 => (s, Some(e)),
        _ => (cleaned.as_str(), None),
    };
    let stem_clean = stem.trim_end_matches(['.', ' ']);
    let upper = stem_clean.to_ascii_uppercase();
    let reserved = matches!(
        upper.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    );
    let mut safe_stem: String = if stem_clean.is_empty() || reserved {
        format!("photo_{stem_clean}")
    } else {
        stem_clean.to_string()
    }
    .chars()
    .take(120)
    .collect();
    safe_stem = safe_stem.trim_end_matches(['.', ' ']).to_string();
    if safe_stem.is_empty() {
        safe_stem = "photo".to_string();
    }
    match ext {
        Some(e) => format!("{safe_stem}.{e}"),
        None => safe_stem,
    }
}

fn is_year(seg: &str) -> bool {
    seg.len() == 4
        && seg.bytes().all(|b| b.is_ascii_digit())
        && seg.parse::<i32>().is_ok_and(|y| (1970..=2100).contains(&y))
}

fn is_month_number(seg: &str) -> bool {
    seg.len() == 2 && matches!(seg.parse::<u32>(), Ok(1..=12))
}

fn is_month_name(seg: &str) -> bool {
    MONTH_NAMES.iter().any(|m| m.eq_ignore_ascii_case(seg))
}

fn inspect_layout_parts(
    parts: &[&str],
    num_count: &mut usize,
    name_count: &mut usize,
    prefixes: &mut HashMap<Option<String>, usize>,
) {
    if parts.len() >= 2 && is_year(parts[0]) {
        if is_month_number(parts[1]) {
            *num_count += 1;
            *prefixes.entry(None).or_default() += 1;
            return;
        }
        if is_month_name(parts[1]) {
            *name_count += 1;
            *prefixes.entry(None).or_default() += 1;
            return;
        }
    }
    if parts.len() >= 3 && !parts[0].starts_with('.') && is_year(parts[1]) {
        if is_month_number(parts[2]) {
            *num_count += 1;
            *prefixes.entry(Some(parts[0].to_string())).or_default() += 1;
        } else if is_month_name(parts[2]) {
            *name_count += 1;
            *prefixes.entry(Some(parts[0].to_string())).or_default() += 1;
        }
    }
}

/// Detect whether the library organizes photos as `2026/07` or `2026/July`,
/// and whether existing folders sit under a common top folder (e.g. `Photos`).
pub fn detect_layout(library: &Library) -> LayoutInfo {
    let saved = library
        .get_meta(FOLDER_LAYOUT_KEY)
        .and_then(|v| FolderLayout::from_meta(&v));

    let mut num_count = 0usize;
    let mut name_count = 0usize;
    let mut prefixes: HashMap<Option<String>, usize> = HashMap::new();

    {
        let conn = library.conn();
        if let Ok(mut stmt) = conn.prepare(
            "SELECT file_path FROM photos WHERE is_trashed = FALSE AND media_type = 'photo'",
        ) {
            if let Ok(rows) = stmt.query_map([], |r| r.get::<_, String>(0)) {
                for path in rows.flatten() {
                    let parts: Vec<&str> = path.split(['/', '\\']).collect();
                    inspect_layout_parts(&parts, &mut num_count, &mut name_count, &mut prefixes);
                }
            }
        };
    }

    // Also inspect top-level year folders on disk if DB had no matching paths yet.
    if num_count == 0 && name_count == 0 {
        if let Ok(entries) = fs::read_dir(&library.root) {
            for entry in entries.flatten() {
                if !entry.file_type().is_ok_and(|t| t.is_dir()) {
                    continue;
                }
                let y = entry.file_name().to_string_lossy().to_string();
                if !is_year(&y) {
                    continue;
                }
                if let Ok(months) = fs::read_dir(entry.path()) {
                    for m in months.flatten() {
                        if !m.file_type().is_ok_and(|t| t.is_dir()) {
                            continue;
                        }
                        let mn = m.file_name().to_string_lossy().to_string();
                        inspect_layout_parts(
                            &[y.as_str(), mn.as_str()],
                            &mut num_count,
                            &mut name_count,
                            &mut prefixes,
                        );
                    }
                }
            }
        }
    }

    let total = num_count + name_count;
    let detected = if total == 0 {
        None
    } else if num_count * 5 >= total * 4 {
        Some(FolderLayout::YearMonthNumber)
    } else if name_count * 5 >= total * 4 {
        Some(FolderLayout::YearMonthName)
    } else {
        None
    };

    let prefix = prefixes
        .into_iter()
        .max_by_key(|(_, count)| *count)
        .and_then(|(p, count)| (total > 0 && count * 5 >= total * 4).then_some(p))
        .flatten();

    let (example_number, example_name) = match &prefix {
        Some(p) => (format!("{p}/2026/07"), format!("{p}/2026/July")),
        None => ("2026/07".to_string(), "2026/July".to_string()),
    };

    LayoutInfo {
        saved,
        detected,
        effective: saved.or(detected),
        prefix,
        example_number,
        example_name,
    }
}

pub fn save_layout(library: &Library, layout: FolderLayout) -> Result<()> {
    library.set_meta(FOLDER_LAYOUT_KEY, layout.as_str())
}

/// The time a browser gives for a file, in milliseconds since 1970.
fn browser_time(ms: i64) -> Option<SystemTime> {
    let ms = u64::try_from(ms).ok().filter(|ms| *ms > 0)?;
    UNIX_EPOCH.checked_add(Duration::from_millis(ms))
}

/// The file time for a new copy. Smriti dates a photo that has no date of its
/// own by it, so a day the person chose goes there, or the photo would count as
/// taken on the day it was copied.
fn time_for_copy(chosen: Option<NaiveDate>, modified: Option<i64>) -> Option<SystemTime> {
    let own = modified.and_then(browser_time);
    let Some(day) = chosen else { return own };
    let on_that_day =
        |t: &SystemTime| chrono::DateTime::<chrono::Utc>::from(*t).date_naive() == day;
    own.filter(on_that_day)
        .or_else(|| Some(day.and_hms_opt(12, 0, 0)?.and_utc().into()))
}

/// Extract a photo's real capture date from EXIF or its filename, or at least
/// the date a camera or an editor wrote into it last.
/// Deliberately ignores file `mtime`, because a newly copied or downloaded
/// file's `mtime` is today rather than when the photo was taken.
pub fn extract_capture_date(path: &Path) -> Option<NaiveDate> {
    let meta = smriti::services::exif_extractor::ExifExtractor::extract(path);
    match meta.date_taken_source.as_deref() {
        Some("exif" | "exif_digitized" | "filename" | "file_meta") => {
            meta.date_taken.map(|dt| dt.date_naive())
        }
        _ => None,
    }
}

/// Stream-hash a file with full-file SHA-256 (matching Smriti's `content_hash`).
pub fn sha256_file(path: &Path) -> Result<(String, u64)> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    let mut size = 0u64;
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        size += n as u64;
    }
    Ok((format!("{:x}", hasher.finalize()), size))
}

/// Check whether a photo with this exact full-file SHA-256 content hash already
/// exists in the library. Only reads disk for existing files of the exact same
/// byte size whose `content_hash` hasn't been cached yet.
pub fn find_existing_by_content_hash(
    library: &Library,
    content_hash: &str,
    file_size: u64,
) -> Result<Option<i64>> {
    // 1. Fast path: already cached in photos.content_hash.
    {
        let conn = library.conn();
        if let Ok(id) = conn.query_row(
            "SELECT id FROM photos WHERE content_hash = ?1 AND is_trashed = FALSE LIMIT 1",
            [content_hash],
            |r| r.get::<_, i64>(0),
        ) {
            return Ok(Some(id));
        }
    }

    // 2. Narrow by exact byte size, hash uncached candidates once, and cache.
    let candidates: Vec<(i64, String, Option<String>)> = {
        let conn = library.conn();
        let mut stmt = conn.prepare(
            "SELECT id, file_path, content_hash FROM photos
             WHERE file_size = ?1 AND is_trashed = FALSE
             ORDER BY id",
        )?;
        let rows = stmt.query_map([file_size as i64], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })?;
        rows.collect::<rusqlite::Result<_>>()?
    };

    for (id, rel_path, cached) in candidates {
        if let Some(existing) = cached {
            if existing == content_hash {
                return Ok(Some(id));
            }
            continue;
        }
        let Ok(disk_path) =
            smriti::services::path_util::safe_join_relative(&library.root, &rel_path)
        else {
            continue;
        };
        if !disk_path.is_file() {
            continue;
        }
        if let Ok((disk_hash, _)) = sha256_file(&disk_path) {
            let _ = library.cache_content_hash(id, &disk_hash);
            if disk_hash == content_hash {
                return Ok(Some(id));
            }
        }
    }
    Ok(None)
}

fn is_disk_full(err: &io::Error) -> bool {
    if err.kind() == io::ErrorKind::StorageFull {
        return true;
    }
    matches!(err.raw_os_error(), Some(28 | 112))
}

/// No use trying the next photo after this.
#[derive(Debug)]
struct DriveFull;

impl std::fmt::Display for DriveFull {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "The drive is full. Free some space and try again.")
    }
}

impl std::error::Error for DriveFull {}

fn map_write_error(err: io::Error) -> anyhow::Error {
    if is_disk_full(&err) {
        anyhow!(DriveFull)
    } else {
        anyhow!("A photo could not be copied: {err}")
    }
}

/// Remove a `.part` file automatically if a copy fails, is stopped, or panics.
struct PartGuard {
    path: PathBuf,
    armed: bool,
}

impl PartGuard {
    fn new(path: PathBuf) -> Self {
        Self { path, armed: true }
    }
    fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for PartGuard {
    fn drop(&mut self) {
        if self.armed {
            let _ = fs::remove_file(&self.path);
        }
    }
}

fn numbered_name(preferred: &str, n: usize) -> String {
    if n == 1 {
        return preferred.to_string();
    }
    match preferred.rsplit_once('.') {
        Some((stem, ext)) => format!("{stem}-{n}.{ext}"),
        None => format!("{preferred}-{n}"),
    }
}

/// Give a finished `.part` file its final name, or say `AlreadyExists`. Never
/// replaces a file.
type Claim = fn(&Path, &Path) -> io::Result<()>;

/// A move that refuses to replace, on every kind of drive.
#[cfg(windows)]
fn claim_name(part: &Path, target: &Path) -> io::Result<()> {
    use windows::core::HSTRING;
    use windows::Win32::Storage::FileSystem::{MoveFileExW, MOVEFILE_WRITE_THROUGH};
    let (from, to) = (HSTRING::from(part), HSTRING::from(target));
    unsafe { MoveFileExW(&from, &to, MOVEFILE_WRITE_THROUGH) }
        .map_err(|_| io::Error::last_os_error())
}

#[cfg(not(windows))]
fn claim_name(part: &Path, target: &Path) -> io::Result<()> {
    claim_by_link(part, target, |part, target| fs::hard_link(part, target))
}

/// A hard link is made whole or not at all, and never over another file. Drives
/// formatted as exFAT or FAT have none, and each system says so with another
/// error, so any refusal but these two means trying without.
#[cfg_attr(windows, allow(dead_code))]
fn claim_by_link(
    part: &Path,
    target: &Path,
    link: impl Fn(&Path, &Path) -> io::Result<()>,
) -> io::Result<()> {
    match link(part, target) {
        Ok(()) => {
            let _ = fs::remove_file(part);
            Ok(())
        }
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists || is_disk_full(&e) => Err(e),
        Err(_) => {
            // Take the name with an empty file of our own: that fails when the
            // name is in use. Then only our own file is replaced.
            OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(target)?;
            fs::rename(part, target).inspect_err(|_| {
                let _ = fs::remove_file(target);
            })
        }
    }
}

/// Where a copied photo ended up.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Placed {
    pub path: PathBuf,
    /// The same photo was there already, so nothing was added.
    pub was_there: bool,
}

/// Stream bytes into a hidden `.part` file in `dest_dir`, sync to disk, and
/// atomically claim an unused final filename (`name.ext`, `name-2.ext`, ...).
/// Never overwrites an existing file and never leaves a half-copied file under
/// its final name. When the same photo already has one of those names, that one
/// is used.
pub fn copy_reader_into_dir(
    reader: impl Read,
    dest_dir: &Path,
    preferred_name: &str,
    time: Option<SystemTime>,
    cancel: &AtomicBool,
) -> Result<Placed> {
    copy_and_claim(reader, dest_dir, preferred_name, time, cancel, claim_name)
}

fn copy_and_claim(
    mut reader: impl Read,
    dest_dir: &Path,
    preferred_name: &str,
    time: Option<SystemTime>,
    cancel: &AtomicBool,
    claim: Claim,
) -> Result<Placed> {
    fs::create_dir_all(dest_dir).map_err(map_write_error)?;
    let safe = sanitize_filename(preferred_name);

    let (part, mut file) = loop {
        let candidate = dest_dir.join(format!(".wayleaf-copy-{:08x}.part", rand::random::<u32>()));
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(file) => break (candidate, file),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(map_write_error(e)),
        }
    };
    let mut guard = PartGuard::new(part.clone());
    let mut hasher = Sha256::new();
    let mut size = 0u64;
    let mut buf = [0u8; 64 * 1024];
    loop {
        if cancel.load(Ordering::Relaxed) {
            bail!("Stopped");
        }
        let n = reader.read(&mut buf).map_err(map_write_error)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        size += n as u64;
        file.write_all(&buf[..n]).map_err(map_write_error)?;
    }
    if let Some(time) = time {
        // Before it has its name, so the photo is never seen with another date.
        if let Err(e) = file.set_modified(time) {
            tracing::warn!("a copy kept today's file time: {e}");
        }
    }
    file.sync_all().map_err(map_write_error)?;
    drop(file);
    let hash = format!("{:x}", hasher.finalize());

    for n in 1..10_000 {
        if cancel.load(Ordering::Relaxed) {
            bail!("Stopped");
        }
        let target = dest_dir.join(numbered_name(&safe, n));
        match claim(&part, &target) {
            Ok(()) => {
                guard.disarm();
                return Ok(Placed {
                    path: target,
                    was_there: false,
                });
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                let same = fs::metadata(&target).is_ok_and(|m| m.is_file() && m.len() == size)
                    && sha256_file(&target).is_ok_and(|(there, _)| there == hash);
                if same {
                    return Ok(Placed {
                        path: target,
                        was_there: true,
                    });
                }
            }
            Err(e) => return Err(map_write_error(e)),
        }
    }
    bail!("Too many photos with the name {safe}")
}

pub fn safe_copy_into_library(
    src: &Path,
    dest_dir: &Path,
    preferred_name: &str,
    time: Option<SystemTime>,
    cancel: &AtomicBool,
) -> Result<Placed> {
    let file = File::open(src).with_context(|| format!("{preferred_name} could not be read"))?;
    copy_reader_into_dir(file, dest_dir, preferred_name, time, cancel)
}

pub fn staging_root(data_dir: &Path) -> PathBuf {
    data_dir.join("staging")
}

/// Remove abandoned staging directories from previous runs.
pub fn clean_stale_staging(data_dir: &Path) {
    let root = staging_root(data_dir);
    if root.is_dir() {
        let _ = fs::remove_dir_all(&root);
    }
}

pub fn new_batch_id() -> String {
    use rand::Rng;
    let mut rng = rand::rng();
    (0..20)
        .map(|_| {
            let c = char::from(rng.sample(rand::distr::Alphanumeric));
            c.to_ascii_lowercase()
        })
        .collect()
}

pub fn batch_dir(data_dir: &Path, batch_id: &str) -> Result<PathBuf> {
    let ok = !batch_id.is_empty()
        && batch_id.len() <= 40
        && batch_id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit());
    if !ok {
        bail!("That photo batch is no longer available");
    }
    Ok(staging_root(data_dir).join(batch_id))
}

pub fn create_batch(data_dir: &Path) -> Result<String> {
    let id = new_batch_id();
    fs::create_dir_all(batch_dir(data_dir, &id)?)?;
    Ok(id)
}

pub fn remove_batch(data_dir: &Path, batch_id: &str) {
    if let Ok(dir) = batch_dir(data_dir, batch_id) {
        let _ = fs::remove_dir_all(dir);
    }
}

/// Stream one incoming file into a staging batch, hashing it on the fly,
/// reading its real capture date, and checking if its content is already in
/// the library.
pub fn stage_file_from_reader(
    data_dir: &Path,
    batch_id: &str,
    seq: u64,
    original_name: &str,
    mut reader: impl Read,
    library: &Library,
) -> Result<StagedFile> {
    let safe_name = sanitize_filename(original_name);
    if !is_supported_photo(&safe_name) {
        bail!("{safe_name} is not a supported photo file");
    }
    let dir = batch_dir(data_dir, batch_id)?;
    if !dir.is_dir() {
        bail!("That photo batch is no longer available");
    }
    let item_dir = dir.join(format!("{seq:06}"));
    fs::create_dir_all(&item_dir)?;

    let part = item_dir.join(format!(".{safe_name}.part"));
    let mut guard = PartGuard::new(part.clone());
    let mut file = File::create(&part).map_err(map_write_error)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    let mut size = 0u64;
    loop {
        let n = reader
            .read(&mut buf)
            .with_context(|| format!("{safe_name} could not be read"))?;
        if n == 0 {
            break;
        }
        size += n as u64;
        if size > MAX_FILE_BYTES as u64 {
            bail!("{safe_name} is larger than 256 MB");
        }
        hasher.update(&buf[..n]);
        file.write_all(&buf[..n]).map_err(map_write_error)?;
    }
    if size == 0 {
        bail!("{safe_name} is empty");
    }
    file.flush().map_err(map_write_error)?;
    drop(file);

    let staged_path = item_dir.join(&safe_name);
    fs::rename(&part, &staged_path).map_err(map_write_error)?;
    guard.disarm();

    let content_hash = format!("{:x}", hasher.finalize());
    finalize_staged(
        &dir,
        &item_dir,
        seq,
        safe_name,
        size,
        content_hash,
        &staged_path,
        None,
        library,
    )
}

/// Async streaming version of [`stage_file_from_reader`] for local HTTP uploads
/// so large files (or 500 files at once) never buffer in RAM.
pub async fn stage_file_stream<S, B, E>(
    data_dir: PathBuf,
    batch_id: String,
    seq: u64,
    original_name: String,
    modified: Option<i64>,
    mut stream: S,
    library: Arc<Library>,
) -> Result<StagedFile>
where
    S: futures::Stream<Item = std::result::Result<B, E>> + Unpin,
    B: AsRef<[u8]>,
    E: std::fmt::Display,
{
    use futures::StreamExt;
    use tokio::io::AsyncWriteExt;

    let safe_name = sanitize_filename(&original_name);
    if !is_supported_photo(&safe_name) {
        bail!("{safe_name} is not a supported photo file");
    }
    let dir = batch_dir(&data_dir, &batch_id)?;
    if !dir.is_dir() {
        bail!("That photo batch is no longer available");
    }
    let item_dir = dir.join(format!("{seq:06}"));
    tokio::fs::create_dir_all(&item_dir).await?;

    let part = item_dir.join(format!(".{safe_name}.part"));
    let mut guard = PartGuard::new(part.clone());
    let mut file = tokio::fs::File::create(&part)
        .await
        .map_err(map_write_error)?;
    let mut hasher = Sha256::new();
    let mut size = 0u64;
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| anyhow!("{safe_name} could not be read: {e}"))?;
        let bytes = chunk.as_ref();
        size += bytes.len() as u64;
        if size > MAX_FILE_BYTES as u64 {
            bail!("{safe_name} is larger than 256 MB");
        }
        hasher.update(bytes);
        file.write_all(bytes).await.map_err(map_write_error)?;
    }
    if size == 0 {
        bail!("{safe_name} is empty");
    }
    file.flush().await.map_err(map_write_error)?;
    drop(file);

    let staged_path = item_dir.join(&safe_name);
    tokio::fs::rename(&part, &staged_path)
        .await
        .map_err(map_write_error)?;
    guard.disarm();

    let content_hash = format!("{:x}", hasher.finalize());
    tokio::task::spawn_blocking(move || {
        finalize_staged(
            &dir,
            &item_dir,
            seq,
            safe_name,
            size,
            content_hash,
            &staged_path,
            modified,
            &library,
        )
    })
    .await?
}

#[allow(clippy::too_many_arguments)]
fn finalize_staged(
    dir: &Path,
    item_dir: &Path,
    seq: u64,
    safe_name: String,
    size: u64,
    content_hash: String,
    staged_path: &Path,
    modified: Option<i64>,
    library: &Library,
) -> Result<StagedFile> {
    if let Some(time) = modified.and_then(browser_time) {
        // Weighed against a date an editor wrote, as it will be in the library.
        let _ = OpenOptions::new()
            .write(true)
            .open(staged_path)
            .and_then(|f| f.set_modified(time));
    }
    let date = extract_capture_date(staged_path);
    let duplicate_photo_id = find_existing_by_content_hash(library, &content_hash, size)?;

    // The library may know more than the file does.
    let known = duplicate_photo_id.and_then(|id| library.photos(&[id]).ok()?.pop()?.taken);
    let date = known.map(|t| t.date()).or(date);

    let stored = if duplicate_photo_id.is_some() {
        // Already in the library: drop the staged copy right away.
        let _ = fs::remove_dir_all(item_dir);
        None
    } else {
        Some(format!("{seq:06}/{safe_name}"))
    };

    let entry = StagedFile {
        seq,
        name: safe_name,
        size,
        content_hash,
        date,
        duplicate_photo_id,
        stored,
        modified,
    };
    write_replace(
        &dir.join(format!("{seq:06}.json")),
        &serde_json::to_vec(&entry)?,
    )?;
    Ok(entry)
}

pub fn list_staged(data_dir: &Path, batch_id: &str) -> Result<Vec<StagedFile>> {
    let dir = batch_dir(data_dir, batch_id)?;
    if !dir.is_dir() {
        bail!("That photo batch is no longer available");
    }
    let mut items = Vec::new();
    for entry in fs::read_dir(&dir)?.flatten() {
        let path = entry.path();
        if path.extension().is_some_and(|e| e == "json") {
            let bytes = fs::read(&path)?;
            let item: StagedFile = serde_json::from_slice(&bytes)?;
            items.push(item);
        }
    }
    items.sort_by_key(|i| i.seq);
    Ok(items)
}

/// Everything one batch brought into the photo folder, also when it ended early.
#[derive(Default)]
struct Brought {
    total: usize,
    reused_ids: Vec<(i64, Option<NaiveDate>)>,
    /// Path in the library, content hash and chosen day.
    files: Vec<(String, String, Option<NaiveDate>)>,
    /// How many of `files` are new; the rest were there from before.
    copied: usize,
    /// The same photo a second time in the batch.
    doubles: usize,
    /// What went wrong with the first photo that couldn't be added.
    why: Option<String>,
}

impl Brought {
    fn failed(&mut self, name: &str, e: &anyhow::Error) {
        tracing::warn!("{name} wasn't added: {e:#}");
        self.why.get_or_insert_with(|| {
            if e.is::<DriveFull>() {
                e.to_string()
            } else {
                format!("{name} could not be copied")
            }
        });
    }

    fn in_folder(&self) -> usize {
        self.reused_ids.len() + self.files.len()
    }
}

/// Copy a batch into the photo folder. One bad file doesn't keep the others
/// out; a full drive or a stop ends it, with what is already in still counted.
fn bring_in(
    library: &Library,
    data_dir: &Path,
    batch_id: &str,
    layout_choice: Option<FolderLayout>,
    undated_day: Option<NaiveDate>,
    job: &Handle,
) -> Result<Brought> {
    let info = detect_layout(library);
    let layout = match layout_choice {
        Some(chosen) => {
            save_layout(library, chosen)?;
            chosen
        }
        None => info.effective.unwrap_or(FolderLayout::YearMonthNumber),
    };
    let staged = list_staged(data_dir, batch_id)?;
    let dir = batch_dir(data_dir, batch_id)?;
    let total = staged.len();
    job.step("Adding photos", 0, total as u64);

    let mut out = Brought {
        total,
        ..Default::default()
    };
    // By content, with its number in the library when it has one already.
    let mut seen: HashMap<String, Option<i64>> = HashMap::new();
    for (idx, item) in staged.into_iter().enumerate() {
        if job.stopped() {
            break;
        }
        let chosen_day = undated_day.filter(|_| item.date.is_none());
        let known = match (item.duplicate_photo_id, seen.get(&item.content_hash)) {
            (Some(id), _) => Some(id),
            // Twice in this batch: once is enough.
            (None, Some(None)) => {
                out.doubles += 1;
                continue;
            }
            (None, Some(Some(id))) => Some(*id),
            (None, None) => {
                match find_existing_by_content_hash(library, &item.content_hash, item.size) {
                    Ok(id) => id,
                    Err(e) => {
                        out.failed(&item.name, &e);
                        continue;
                    }
                }
            }
        };
        if let Some(id) = known {
            out.reused_ids.push((id, chosen_day));
            seen.insert(item.content_hash, Some(id));
        } else {
            let mut dest_dir = library.root.clone();
            if let Some(prefix) = &info.prefix {
                dest_dir.push(prefix);
            }
            dest_dir.push(layout.subfolder(item.date.or(undated_day)));
            let src = dir.join(item.stored.as_deref().unwrap_or(&item.name));
            let time = time_for_copy(chosen_day, item.modified);
            match safe_copy_into_library(&src, &dest_dir, &item.name, time, &job.cancel) {
                Ok(placed) => {
                    let rel = placed
                        .path
                        .strip_prefix(&library.root)
                        .map(smriti::services::path_util::relative_path_for_storage)
                        .unwrap_or_default();
                    out.copied += usize::from(!placed.was_there);
                    out.files.push((rel, item.content_hash.clone(), chosen_day));
                    seen.insert(item.content_hash, None);
                    let _ = fs::remove_file(&src);
                }
                Err(_) if job.stopped() => break,
                Err(e) => {
                    out.failed(&item.name, &e);
                    if e.is::<DriveFull>() {
                        break;
                    }
                }
            }
        }
        job.step("Adding photos", (idx + 1) as u64, total as u64);
    }
    remove_batch(data_dir, batch_id);
    Ok(out)
}

fn photos(n: usize) -> String {
    match n {
        1 => "1 photo".into(),
        n => format!("{n} photos"),
    }
}

/// Copy staged files into the library folder (reusing duplicates by content
/// hash), scan new files into Smriti's index, and attach all photos to `trip_id`.
pub async fn commit_batch(
    app: App,
    library: Arc<Library>,
    trip_id: String,
    batch_id: String,
    layout_choice: Option<FolderLayout>,
    undated_day: Option<NaiveDate>,
    job: Handle,
) -> Result<ImportSummary> {
    let data_dir = app.paths.data.clone();
    let lib = library.clone();
    let watch = job.clone();
    let brought = tokio::task::spawn_blocking(move || {
        bring_in(
            &lib,
            &data_dir,
            &batch_id,
            layout_choice,
            undated_day,
            &watch,
        )
    })
    .await??;

    let stopped = job.stopped();
    let in_folder = brought.in_folder();
    if in_folder == 0 {
        job.check()?;
        bail!(brought
            .why
            .unwrap_or_else(|| "There were no photos to add".into()));
    }
    let copied = brought.copied;
    let left_out = brought.total - in_folder - brought.doubles;
    let why = brought.why.clone();

    // From here on, a stop no longer applies: what is in the folder goes into
    // the trip, or nobody would know it is there.
    let new_files = !brought.files.is_empty();
    let attached = attach(&app, &library, &trip_id, brought, job.unstoppable())
        .await
        .with_context(|| {
            format!(
                "{} copied into your photo folder, but not added to the trip. Try again: nothing is copied twice",
                photos(in_folder)
            )
        })?;

    if new_files && !stopped {
        // Small copies can also be made later, so this may fail or be stopped.
        if let Err(e) = library.clone().prepare(job.clone()).await {
            tracing::warn!("small copies of the new photos have to wait: {e:#}");
        }
        app.jobs.send(Event::Library);
    }

    let message = (left_out > 0).then(|| {
        let start = if stopped { "Stopped. " } else { "" };
        let why = why.map(|w| format!(" {}.", w.trim_end_matches('.')));
        format!(
            "{start}{} added, {left_out} left out.{}",
            photos(in_folder),
            why.unwrap_or_default()
        )
    });
    Ok(ImportSummary {
        copied,
        reused: in_folder - copied,
        attached,
        left_out,
        message,
    })
}

/// Read what was brought in and put it into the trip.
async fn attach(
    app: &App,
    library: &Arc<Library>,
    trip_id: &str,
    brought: Brought,
    job: Handle,
) -> Result<usize> {
    if !brought.files.is_empty() {
        library.clone().read_new(job).await?;
        app.jobs.send(Event::Library);
    }
    let (own, lib, id) = (app.clone(), library.clone(), trip_id.to_string());
    let attached = tokio::task::spawn_blocking(move || -> Result<usize> {
        let mut to_attach: Vec<(Photo, Option<NaiveDate>)> = Vec::new();
        let reused_only_ids: Vec<i64> = brought.reused_ids.iter().map(|(id, _)| *id).collect();
        let reused_map: HashMap<i64, Photo> = lib
            .photos(&reused_only_ids)?
            .into_iter()
            .map(|p| (p.id, p))
            .collect();
        for (id, explicit) in brought.reused_ids {
            if let Some(photo) = reused_map.get(&id) {
                to_attach.push((photo.clone(), explicit));
            }
        }
        let mut unread = 0usize;
        let mut hashes = Vec::with_capacity(brought.files.len());
        for (rel_path, hash, explicit) in brought.files {
            if let Some(photo) = lib.find_by_path(&rel_path) {
                hashes.push((photo.id, hash));
                to_attach.push((photo, explicit));
            } else {
                unread += 1;
            }
        }
        let _ = lib.cache_content_hashes(&hashes);
        if to_attach.is_empty() && unread > 0 {
            bail!("the new photos couldn't be read");
        }
        let mut count = 0usize;
        own.trips.change(&id, None, |trip| {
            let tracks = own
                .trips
                .folder(&trip.id)
                .map(|f| story::read_tracks(&f, trip))
                .unwrap_or_default();
            count = story::attach_photos(&lib, trip, &to_attach, &tracks)?;
            Ok(())
        })?;
        Ok(count)
    })
    .await??;
    app.jobs.send(Event::Library);
    app.jobs.send(Event::Trip {
        id: trip_id.to_string(),
    });
    Ok(attached)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FailingReader {
        err_kind: io::ErrorKind,
        sent: bool,
    }

    impl Read for FailingReader {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            if !self.sent {
                self.sent = true;
                let data = b"partial-image-bytes";
                let n = data.len().min(buf.len());
                buf[..n].copy_from_slice(&data[..n]);
                return Ok(n);
            }
            Err(io::Error::new(self.err_kind, "no space left on device"))
        }
    }

    #[test]
    fn full_drive_leaves_no_partial_file_and_says_so_plainly() {
        let dir = tempfile::tempdir().unwrap();
        let cancel = AtomicBool::new(false);
        let reader = FailingReader {
            err_kind: io::ErrorKind::StorageFull,
            sent: false,
        };
        let err = copy_reader_into_dir(reader, dir.path(), "sunset.jpg", None, &cancel)
            .err()
            .unwrap();
        assert!(
            err.to_string().contains("drive is full"),
            "unexpected error: {err}"
        );
        // Zero files left behind — neither `.part` nor `sunset.jpg`.
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    #[test]
    fn interrupted_copy_leaves_no_partial_file() {
        let dir = tempfile::tempdir().unwrap();
        let cancel = AtomicBool::new(true);
        let err = copy_reader_into_dir(&b"hello"[..], dir.path(), "trip.jpg", None, &cancel)
            .err()
            .unwrap();
        assert!(err.to_string().contains("Stopped"));
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    fn links_refused(part: &Path, target: &Path) -> io::Result<()> {
        // What Linux says on exFAT. Windows says "Incorrect function" there.
        claim_by_link(part, target, |_, _| Err(io::Error::from_raw_os_error(1)))
    }

    fn copied(claim: Claim, bytes: &[u8], dir: &Path) -> Placed {
        let cancel = AtomicBool::new(false);
        copy_and_claim(bytes, dir, "sea.jpg", None, &cancel, claim).unwrap()
    }

    #[test]
    fn copies_without_hard_links_and_never_replaces() {
        for claim in [claim_name as Claim, links_refused] {
            let dir = tempfile::tempdir().unwrap();
            let first = copied(claim, b"one", dir.path());
            let second = copied(claim, b"two", dir.path());
            assert_eq!(first.path, dir.path().join("sea.jpg"));
            assert_eq!(second.path, dir.path().join("sea-2.jpg"));
            assert!(!first.was_there && !second.was_there);
            // The same photo again is found, whichever name it has.
            for bytes in [b"one", b"two"] {
                assert!(copied(claim, bytes, dir.path()).was_there);
            }
            assert_eq!(fs::read(&first.path).unwrap(), b"one");
            assert_eq!(fs::read(&second.path).unwrap(), b"two");
            assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
        }
    }

    #[test]
    fn a_name_that_cannot_be_taken_leaves_nothing_behind() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("sea.jpg");
        assert!(links_refused(&dir.path().join("gone.part"), &target).is_err());
        assert!(!target.exists());
        let full = claim_by_link(&dir.path().join("a.part"), &target, |_, _| {
            Err(io::ErrorKind::StorageFull.into())
        });
        assert!(is_disk_full(&full.unwrap_err()));
        assert!(!target.exists());
    }

    #[test]
    fn a_copy_gets_the_chosen_day_or_the_files_own_time() {
        let day = NaiveDate::from_ymd_opt(2019, 7, 5).unwrap();
        let of = |t: Option<SystemTime>| chrono::DateTime::<chrono::Utc>::from(t.unwrap());
        assert_eq!(of(time_for_copy(Some(day), None)).date_naive(), day);
        // 2026-04-04 is another day; 08:30 on the chosen one is kept.
        assert_eq!(
            of(time_for_copy(Some(day), Some(1_775_300_000_000))).date_naive(),
            day
        );
        let morning = day.and_hms_opt(8, 30, 0).unwrap().and_utc();
        assert_eq!(
            of(time_for_copy(Some(day), Some(morning.timestamp_millis()))),
            morning
        );
        assert_eq!(
            of(time_for_copy(None, Some(morning.timestamp_millis()))),
            morning
        );
        assert_eq!(time_for_copy(None, None), None);
    }

    #[test]
    fn sanitize_handles_windows_reserved_and_paths() {
        assert_eq!(sanitize_filename("../../CON.jpg"), "photo_CON.jpg");
        assert_eq!(sanitize_filename("C:\\Photos\\a:b*c?.heic"), "a_b_c_.heic");
        assert!(is_supported_photo("IMG_1234.HEIC"));
        assert!(is_supported_photo("IMG_1234.heif"));
        assert!(!is_supported_photo("notes.txt"));
    }
}
