//! Privacy-safe reasons why a photo could not be opened.
//!
//! Nothing personal enters any message built here: no paths, drive letters,
//! file names, folder names, dates, places, people names, or camera strings.

use std::collections::HashMap;
use std::sync::Mutex;

use serde::Serialize;

/// Known media extensions allowed in reports and error details.
/// Anything else is grouped under `"other"` so unusual suffixes can never leak
/// words from a file name.
pub const KNOWN_TYPES: &[&str] = &[
    "jpg", "jpeg", "png", "webp", "heic", "heif", "gif", "bmp", "tif", "tiff", "avif", "dng",
    "cr2", "cr3", "nef", "arw", "orf", "rw2", "raf", "pef", "srw", "raw", "psd", "mp4", "mov",
    "avi", "mkv", "3gp", "m4v", "mts", "webm",
];

const MAX_RECORDED: usize = 5_000;
const MAX_DETAIL_LEN: usize = 140;

/// Return an allowlisted lowercase file type, or `"other"`.
pub fn safe_file_type(path: &str) -> String {
    let ext = path
        .rsplit(['/', '\\'])
        .next()
        .and_then(|name| name.rsplit_once('.').map(|(_, e)| e))
        .map(|e| e.to_ascii_lowercase())
        .unwrap_or_default();
    if KNOWN_TYPES.contains(&ext.as_str()) {
        ext
    } else {
        "other".to_string()
    }
}

/// Remove paths, drive letters, quoted file names and non-ASCII text from a
/// decoder error so it is safe to show and copy without private details.
pub fn sanitize_error(raw: &str) -> String {
    let flat = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    let lower = flat.to_ascii_lowercase();

    if lower.contains("decoder crashed") {
        return "Decoder crashed while reading this file".to_string();
    }
    if lower.contains("heic support not compiled in") {
        return "HEIC decoder is not included in this build".to_string();
    }
    if lower.contains("raw support not compiled in") {
        return "RAW decoder is not included in this build".to_string();
    }
    if lower.contains("raw has no embedded jpeg preview") {
        return "RAW file has no embedded preview".to_string();
    }
    if lower.contains("embedded jpeg preview") {
        return "RAW embedded preview could not be decoded".to_string();
    }
    if lower.contains("raw preview lookup failed") {
        return "Could not read RAW preview".to_string();
    }
    if lower.contains("non-utf8 heic path") {
        return "File path could not be read".to_string();
    }
    if lower.contains("admission timed out") {
        return "Timed out while waiting to open this file".to_string();
    }
    if lower.contains("decode timed out after") {
        if let Some(secs) = extract_timeout_secs(&lower) {
            return format!("Decode timed out after {secs}s");
        }
        return "Decode timed out".to_string();
    }
    if lower.contains("timed out before decode") {
        return "Timed out before decoding this file".to_string();
    }
    if lower.contains("timed out after decode") {
        return "Timed out after decoding this file".to_string();
    }
    if lower.contains("timed out after resize") {
        return "Timed out while resizing this file".to_string();
    }
    if lower.contains("heic open failed")
        || lower.contains("heic read failed")
        || lower.contains("failed to open image")
        || lower.contains("no such file")
        || lower.contains("cannot find the file")
        || lower.contains("permission denied")
        || lower.contains("access is denied")
        || lower.contains("os error 2")
        || lower.contains("os error 3")
        || lower.contains("os error 5")
    {
        return safe_io_reason(&flat, &lower);
    }

    for prefix in [
        "HEIC container:",
        "HEIC primary_image_handle:",
        "HEIC decode:",
        "HEIC:",
        "Failed to decode image:",
        "Failed to guess image format:",
        "Failed to encode thumbnail:",
    ] {
        if let Some(rest) = flat.strip_prefix(prefix) {
            let cleaned = scrub_ascii(rest, MAX_DETAIL_LEN);
            return if cleaned.is_empty() {
                prefix.trim_end_matches(':').to_string()
            } else {
                format!("{prefix} {cleaned}")
            };
        }
    }

    let cleaned = scrub_ascii(&flat, 120);
    if cleaned.is_empty() {
        "Could not open this file".to_string()
    } else {
        cleaned
    }
}

fn extract_timeout_secs(lower: &str) -> Option<u32> {
    let after = lower.split("after ").nth(1)?;
    let digits: String = after.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse().ok()
}

fn safe_io_reason(raw: &str, lower: &str) -> String {
    if lower.contains("notfound")
        || lower.contains("no such file")
        || lower.contains("cannot find the file")
        || lower.contains("os error 2")
        || lower.contains("os error 3")
    {
        return "File not found".to_string();
    }
    if lower.contains("permissiondenied")
        || lower.contains("permission denied")
        || lower.contains("access is denied")
        || lower.contains("os error 5")
    {
        return "Permission denied".to_string();
    }
    if let (Some(open), Some(close)) = (raw.find('('), raw.find(')')) {
        if close > open + 1 {
            let kind = &raw[open + 1..close];
            if kind.chars().all(|c| c.is_ascii_alphanumeric()) {
                return format!("Could not read file ({kind})");
            }
        }
    }
    "Could not read file".to_string()
}

fn scrub_ascii(text: &str, max_len: usize) -> String {
    // Strip quoted segments that look like file paths before splitting tokens.
    let mut no_quoted_paths = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\'' || ch == '"' {
            let mut inner = String::new();
            let mut closed = false;
            for next in chars.by_ref() {
                if next == ch {
                    closed = true;
                    break;
                }
                inner.push(next);
            }
            if !closed || inner.contains('/') || inner.contains('\\') || !inner.is_ascii() {
                no_quoted_paths.push(' ');
            } else {
                no_quoted_paths.push_str(&inner);
            }
        } else {
            no_quoted_paths.push(ch);
        }
    }

    let mut parts = Vec::new();
    for token in no_quoted_paths.split_whitespace() {
        let lower = token.to_ascii_lowercase();
        // Drop anything that looks like a Windows or Unix path, UNC path, or file name.
        if token.contains('/')
            || token.contains('\\')
            || lower.starts_with("\\\\")
            || is_drive_prefix(token)
            || !token.is_ascii()
            || looks_like_filename(&lower)
        {
            continue;
        }
        let clean: String = token
            .chars()
            .filter(|c| c.is_ascii() && (0x20..=0x7E).contains(&(*c as u32)))
            .collect();
        if !clean.is_empty() {
            parts.push(clean);
        }
    }

    let mut out = parts.join(" ");
    while out.contains("  ") {
        out = out.replace("  ", " ");
    }
    let out = out
        .trim()
        .trim_matches(|c: char| matches!(c, ':' | ',' | ';' | '.'));
    let mut result = out.to_string();
    if result.len() > max_len {
        result.truncate(max_len);
        result = result.trim_end().to_string();
    }
    result
}

fn is_drive_prefix(token: &str) -> bool {
    let bytes = token.as_bytes();
    bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
}

fn looks_like_filename(lower: &str) -> bool {
    let trimmed = lower.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '.');
    let Some((_, ext)) = trimmed.rsplit_once('.') else {
        return false;
    };
    KNOWN_TYPES.contains(&ext)
}

/// Safe explanation shown in the viewer and copied by the person.
#[derive(Debug, Clone, Serialize)]
pub struct PhotoWhy {
    pub reason: String,
    pub details: String,
}

/// Format copyable photo error details with no names, places, dates, or paths.
pub fn format_photo_details(
    file_type: &str,
    inside: &str,
    w: u32,
    h: u32,
    bytes: i64,
    reason: &str,
) -> String {
    let heic = match smriti::services::image_io::heic_version() {
        Some(v) => format!("yes (libheif {v})"),
        None => "no".to_string(),
    };
    let size_text = if bytes < 100_000 {
        format!("{} KB", (bytes.max(0) + 999) / 1000)
    } else {
        format!("{:.1} MB", bytes.max(0) as f64 / 1_000_000.0)
    };
    let dimensions = if w > 0 && h > 0 {
        format!("{w} x {h}, {size_text}")
    } else {
        size_text
    };
    format!(
        "Wayleaf photo error (no names or places)\nVersion: {}\nHEIC support: {heic}\nFile type: {file_type}\nInside: {inside}\nSize: {dimensions}\nReason: {reason}",
        crate::version::name(),
    )
}

/// Session-scoped map of photo id to `(safe_file_type, sanitized_reason)`.
#[derive(Default)]
pub struct Failures {
    entries: Mutex<HashMap<i64, (String, String)>>,
}

impl Failures {
    pub fn record(&self, id: i64, file_path: &str, raw_error: &str) -> String {
        let kind = safe_file_type(file_path);
        let reason = sanitize_error(raw_error);
        let mut map = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        if map.contains_key(&id) || map.len() < MAX_RECORDED {
            map.insert(id, (kind, reason.clone()));
        }
        reason
    }

    pub fn clear(&self, id: i64) {
        let mut map = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        map.remove(&id);
    }

    pub fn get(&self, id: i64) -> Option<(String, String)> {
        let map = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        map.get(&id).cloned()
    }

    pub fn has_type(&self, ids: &[i64], file_type: &str) -> bool {
        let map = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        ids.iter()
            .any(|id| map.get(id).is_some_and(|(kind, _)| kind == file_type))
    }

    pub fn counts_for(&self, ids: &[i64]) -> Vec<(String, usize)> {
        let map = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        let mut counts: HashMap<String, usize> = HashMap::new();
        for id in ids {
            if let Some((kind, reason)) = map.get(id) {
                *counts.entry(format!("{kind}: {reason}")).or_default() += 1;
            }
        }
        let mut out: Vec<(String, usize)> = counts.into_iter().collect();
        out.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_strips_windows_unix_and_hebrew_paths() {
        let win = sanitize_error(
            "HEIC decode: cannot open C:\\Users\\Itamar\\Photos\\טיול ביפן\\IMG_1234.HEIC",
        );
        assert!(!win.contains("Itamar"), "{win}");
        assert!(!win.contains("IMG_1234"), "{win}");
        assert!(!win.contains("טיול"), "{win}");
        assert!(!win.contains("C:\\"), "{win}");
        assert!(win.starts_with("HEIC decode:"), "{win}");

        let ext_win = sanitize_error("HEIC open failed (NotFound): \\\\?\\E:\\Secret\\photo.HEIC");
        assert_eq!(ext_win, "File not found");

        let unix = sanitize_error("HEIC container: failed on '/home/secret/Family/Dana.heic'");
        assert!(!unix.contains("secret"), "{unix}");
        assert!(!unix.contains("Dana"), "{unix}");
        assert!(unix.starts_with("HEIC container:"), "{unix}");

        let crashed = sanitize_error("decoder crashed on /home/secret/Family/IMG_0001.HEIC");
        assert_eq!(crashed, "Decoder crashed while reading this file");
    }

    #[test]
    fn sanitize_keeps_libheif_error_codes_and_details() {
        let raw = "HEIC decode: Unsupported feature (Unsupported codec: No HEVC decoder)";
        assert_eq!(sanitize_error(raw), raw);
        let timed = sanitize_error("decode timed out after 30s (source unreadable?)");
        assert_eq!(timed, "Decode timed out after 30s");
    }

    #[test]
    fn details_never_include_paths_names_or_dashes() {
        let text = format_photo_details(
            "heic",
            "heif",
            4284,
            5712,
            1_700_000,
            "HEIC decode: Unsupported feature",
        );
        assert!(text.contains("Wayleaf photo error (no names or places)"));
        assert!(text.contains("HEIC support: "));
        assert!(text.contains("File type: heic"));
        assert!(text.contains("Inside: heif"));
        assert!(text.contains("Size: 4284 x 5712, 1.7 MB"));
        assert!(text.contains("Reason: HEIC decode: Unsupported feature"));
        assert!(!text.contains('!'));
        assert!(!text.contains("—"));
    }

    #[test]
    fn file_type_never_leaks_unusual_suffixes() {
        assert_eq!(safe_file_type("2026/07/IMG_0001.HEIC"), "heic");
        assert_eq!(safe_file_type("photos/raw/DSC1234.CR3"), "cr3");
        assert_eq!(safe_file_type("family/SecretName.Itamar"), "other");
        assert_eq!(safe_file_type("no_extension_file"), "other");
    }
}
