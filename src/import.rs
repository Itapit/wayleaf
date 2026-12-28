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

use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use anyhow::{anyhow, bail, Context, Result};
use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::app::App;
use crate::engine::{Library, Photo};
use crate::jobs::{Event, Handle};
use crate::paths::write_atomic;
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
}

#[derive(Debug, Clone, Serialize)]
pub struct ImportSummary {
    pub copied: usize,
    pub reused: usize,
    pub attached: usize,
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

/// Extract a photo's real capture date from EXIF or its filename.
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

fn map_write_error(err: io::Error) -> anyhow::Error {
    if is_disk_full(&err) {
        anyhow!("The drive is full. Free some space and try again.")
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

/// Stream bytes into a hidden `.part` file in `dest_dir`, sync to disk, and
/// atomically claim an unused final filename (`name.ext`, `name-2.ext`, ...).
/// Never overwrites an existing file and never leaves a half-copied file under
/// its final name.
pub fn copy_reader_into_dir(
    mut reader: impl Read,
    dest_dir: &Path,
    preferred_name: &str,
    cancel: &AtomicBool,
) -> Result<PathBuf> {
    fs::create_dir_all(dest_dir).map_err(map_write_error)?;
    let safe = sanitize_filename(preferred_name);

    let part_path = loop {
        let candidate = dest_dir.join(format!(".wayleaf-copy-{:08x}.part", rand::random::<u32>()));
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(mut file) => {
                let guard = PartGuard::new(candidate.clone());
                let mut buf = [0u8; 64 * 1024];
                loop {
                    if cancel.load(Ordering::Relaxed) {
                        bail!("Stopped");
                    }
                    let n = reader.read(&mut buf).map_err(map_write_error)?;
                    if n == 0 {
                        break;
                    }
                    file.write_all(&buf[..n]).map_err(map_write_error)?;
                }
                if cancel.load(Ordering::Relaxed) {
                    bail!("Stopped");
                }
                file.sync_all().map_err(map_write_error)?;
                drop(file);
                // Keep guard alive until the final name is claimed below.
                break (candidate, guard);
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(map_write_error(e)),
        }
    };
    let (part, mut guard) = part_path;

    for n in 1..10_000 {
        if cancel.load(Ordering::Relaxed) {
            bail!("Stopped");
        }
        let target = dest_dir.join(numbered_name(&safe, n));
        // `hard_link` is atomic and fails with AlreadyExists if `target` exists,
        // guaranteeing we never overwrite an existing file.
        match fs::hard_link(&part, &target) {
            Ok(()) => {
                guard.disarm();
                let _ = fs::remove_file(&part);
                return Ok(target);
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) if e.kind() == io::ErrorKind::Unsupported => {
                // FAT32 / exFAT does not support hard links: check first, then rename.
                if target.exists() {
                    continue;
                }
                fs::rename(&part, &target).map_err(map_write_error)?;
                guard.disarm();
                return Ok(target);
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
    cancel: &AtomicBool,
) -> Result<PathBuf> {
    let file = File::open(src).with_context(|| format!("Could not read {}", src.display()))?;
    copy_reader_into_dir(file, dest_dir, preferred_name, cancel)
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
        let n = reader.read(&mut buf)?;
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
        let chunk = chunk.map_err(|e| anyhow!("Could not read {safe_name}: {e}"))?;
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
    library: &Library,
) -> Result<StagedFile> {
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
    };
    write_atomic(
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
    let lib_for_copy = library.clone();
    let watch = job.clone();
    let batch_for_copy = batch_id.clone();

    struct CopyOutcome {
        reused_ids: Vec<(i64, Option<NaiveDate>)>,
        copied: Vec<(String, String, Option<NaiveDate>)>,
    }

    let outcome = tokio::task::spawn_blocking(move || -> Result<CopyOutcome> {
        let info = detect_layout(&lib_for_copy);
        let layout = match layout_choice {
            Some(chosen) => {
                save_layout(&lib_for_copy, chosen)?;
                chosen
            }
            None => info.effective.unwrap_or(FolderLayout::YearMonthNumber),
        };
        let staged = list_staged(&data_dir, &batch_for_copy)?;
        let dir = batch_dir(&data_dir, &batch_for_copy)?;
        let total = staged.len() as u64;
        watch.step("Adding photos", 0, total);

        let mut reused_ids: Vec<(i64, Option<NaiveDate>)> = Vec::new();
        let mut copied: Vec<(String, String, Option<NaiveDate>)> = Vec::new();
        let mut seen_in_batch: HashMap<String, Option<i64>> = HashMap::new();

        for (idx, item) in staged.into_iter().enumerate() {
            watch.check()?;
            let explicit_day = if item.date.is_none() {
                undated_day
            } else {
                None
            };
            if let Some(existing_id) = item.duplicate_photo_id {
                reused_ids.push((existing_id, explicit_day));
                seen_in_batch
                    .entry(item.content_hash)
                    .or_insert(Some(existing_id));
            } else if let Some(prev) = seen_in_batch.get(&item.content_hash) {
                if let Some(id) = *prev {
                    reused_ids.push((id, explicit_day));
                }
            } else if let Some(existing_id) =
                find_existing_by_content_hash(&lib_for_copy, &item.content_hash, item.size)?
            {
                reused_ids.push((existing_id, explicit_day));
                seen_in_batch.insert(item.content_hash, Some(existing_id));
            } else if let Some(rel_staged) = &item.stored {
                let src = dir.join(rel_staged);
                if !src.is_file() {
                    continue;
                }
                let folder_date = item.date.or(undated_day);
                let mut dest_dir = lib_for_copy.root.clone();
                if let Some(prefix) = &info.prefix {
                    dest_dir.push(prefix);
                }
                dest_dir.push(layout.subfolder(folder_date));

                let final_path =
                    safe_copy_into_library(&src, &dest_dir, &item.name, &watch.cancel)?;
                let rel = final_path
                    .strip_prefix(&lib_for_copy.root)
                    .map(smriti::services::path_util::relative_path_for_storage)
                    .unwrap_or_default();
                copied.push((rel, item.content_hash.clone(), explicit_day));
                seen_in_batch.insert(item.content_hash, None);
                let _ = fs::remove_file(&src);
            }
            watch.step("Adding photos", (idx + 1) as u64, total);
        }
        remove_batch(&data_dir, &batch_for_copy);
        Ok(CopyOutcome { reused_ids, copied })
    })
    .await??;

    job.check()?;

    let copied_count = outcome.copied.len();
    let reused_count = outcome.reused_ids.len();

    if copied_count > 0 {
        library.clone().scan(job.clone()).await?;
        job.check()?;
        app.jobs.send(Event::Library);
    }

    let app_attach = app.clone();
    let lib_attach = library.clone();
    let trip_id_attach = trip_id.clone();
    let attached = tokio::task::spawn_blocking(move || -> Result<usize> {
        let mut to_attach: Vec<(Photo, Option<NaiveDate>)> = Vec::new();
        let reused_only_ids: Vec<i64> = outcome.reused_ids.iter().map(|(id, _)| *id).collect();
        let reused_map: HashMap<i64, Photo> = lib_attach
            .photos(&reused_only_ids)?
            .into_iter()
            .map(|p| (p.id, p))
            .collect();
        for (id, explicit) in outcome.reused_ids {
            if let Some(photo) = reused_map.get(&id) {
                to_attach.push((photo.clone(), explicit));
            }
        }
        for (rel_path, hash, explicit) in outcome.copied {
            if let Some(photo) = lib_attach.find_by_path(&rel_path) {
                let _ = lib_attach.cache_content_hash(photo.id, &hash);
                to_attach.push((photo, explicit));
            }
        }
        let mut count = 0usize;
        app_attach.trips.change(&trip_id_attach, None, |trip| {
            let tracks = app_attach
                .trips
                .folder(&trip.id)
                .map(|f| story::read_tracks(&f, trip))
                .unwrap_or_default();
            count = story::attach_photos(&lib_attach, trip, &to_attach, &tracks)?;
            Ok(())
        })?;
        Ok(count)
    })
    .await??;

    app.jobs.send(Event::Library);
    app.jobs.send(Event::Trip { id: trip_id });

    Ok(ImportSummary {
        copied: copied_count,
        reused: reused_count,
        attached,
    })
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
        let err = copy_reader_into_dir(reader, dir.path(), "sunset.jpg", &cancel)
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
        let err = copy_reader_into_dir(&b"hello"[..], dir.path(), "trip.jpg", &cancel)
            .err()
            .unwrap();
        assert!(err.to_string().contains("Stopped"));
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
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
