//! Files the person adds to a trip: tracks and tickets. They stay in the
//! trip's folder.

use std::path::Path;

use anyhow::{bail, Result};

use super::slug;
use crate::paths::write_atomic;

pub const MAX_BYTES: usize = 25 * 1024 * 1024;

/// Keep a file under a plain name made from its own, never over another.
pub fn keep(folder: &Path, name: &str, kind: &str, bytes: &[u8]) -> Result<String> {
    let stem = name.rsplit_once('.').map_or(name, |n| n.0);
    let stem = match slug(stem).as_str() {
        "" => "file".to_string(),
        s => s.to_string(),
    };
    std::fs::create_dir_all(folder)?;
    let mut file = format!("{stem}.{kind}");
    let mut n = 1;
    while folder.join(&file).exists() {
        n += 1;
        file = format!("{stem}-{n}.{kind}");
    }
    write_atomic(&folder.join(&file), bytes)?;
    Ok(file)
}

/// Only names [`keep`] made are ever removed.
pub fn remove(folder: &Path, file: &str) {
    let plain = file
        .chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '.')
        && !file.starts_with('.');
    if plain {
        if let Err(e) = std::fs::remove_file(folder.join(file)) {
            tracing::warn!("{file} stays: {e}");
        }
    }
}

/// A ticket is a PDF or a picture, by what's in it rather than its name.
pub fn ticket_kind(bytes: &[u8]) -> Result<&'static str> {
    Ok(match bytes {
        [b'%', b'P', b'D', b'F', ..] => "pdf",
        [0xff, 0xd8, 0xff, ..] => "jpg",
        [0x89, b'P', b'N', b'G', ..] => "png",
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => "webp",
        _ => bail!("A ticket can be a PDF, JPEG, PNG or WebP file"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_made_safe_and_nothing_is_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(
            keep(dir.path(), "../../Boarding Pass.PDF", "pdf", b"a").unwrap(),
            "boarding-pass.pdf"
        );
        assert_eq!(
            keep(dir.path(), "Boarding Pass.pdf", "pdf", b"b").unwrap(),
            "boarding-pass-2.pdf"
        );
        assert_eq!(
            keep(dir.path(), "כרטיס.pdf", "pdf", b"c").unwrap(),
            "file.pdf"
        );
        assert_eq!(
            std::fs::read(dir.path().join("boarding-pass.pdf")).unwrap(),
            b"a"
        );
        remove(dir.path(), "../boarding-pass.pdf");
        remove(dir.path(), "boarding-pass.pdf");
        assert!(!dir.path().join("boarding-pass.pdf").exists());
        assert!(ticket_kind(b"<script>").is_err());
    }
}
