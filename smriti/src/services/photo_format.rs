//! What a photo file really holds, told by its first bytes and not its name.
//!
//! Photos copied from an iPhone to a computer are often turned into JPEG on
//! the way and still end in `.HEIC`. Choosing a decoder by the name alone
//! fails on every one of them.

use std::io::Read;
use std::path::Path;

use image::ImageFormat;
use rusqlite::Connection;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Inside {
    /// The container iPhones use, for libheif.
    Heif,
    Image(ImageFormat),
    /// Only zeros at the start, as a copy that was cut off leaves behind.
    Zeros,
    Unknown,
}

impl Inside {
    /// Looks at the first bytes only. An error means the file can't be read.
    pub fn of(path: &Path) -> std::io::Result<Self> {
        let mut head = Vec::with_capacity(32);
        std::fs::File::open(path)?.take(32).read_to_end(&mut head)?;
        Ok(Self::of_bytes(&head))
    }

    fn of_bytes(head: &[u8]) -> Self {
        if head.get(4..8) == Some(b"ftyp") {
            return Self::Heif;
        }
        if let Ok(format) = image::guess_format(head) {
            return Self::Image(format);
        }
        if head.iter().all(|b| *b == 0) {
            return Self::Zeros;
        }
        Self::Unknown
    }

    /// A word for error details. It says nothing about the photo itself.
    pub fn name(self) -> &'static str {
        match self {
            Self::Heif => "heif",
            Self::Image(format) => format.extensions_str().first().unwrap_or(&"image"),
            Self::Zeros => "only zeros",
            Self::Unknown => "unknown",
        }
    }
}

/// Photos named HEIC that couldn't be opened were given up on, for faces and
/// for what they show. Queue them again, once, now that a JPEG with that name
/// opens. Returns how many photos there were.
pub fn retry_misnamed(conn: &Connection) -> rusqlite::Result<usize> {
    const DONE: &str = "heic.told_by_content";
    const FAILED: &str = "thumbnailed = FALSE AND media_type = 'photo'
        AND (file_path LIKE '%.heic' OR file_path LIKE '%.heif')";
    let done: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM library_meta WHERE key = ?1)",
        [DONE],
        |row| row.get(0),
    )?;
    if done {
        return Ok(0);
    }
    let tx = conn.unchecked_transaction()?;
    tx.execute(
        &format!(
            "DELETE FROM semantic_index_state WHERE status = 'failed'
                AND photo_id IN (SELECT id FROM photos WHERE {FAILED})"
        ),
        [],
    )?;
    let photos = tx.execute(
        &format!(
            "UPDATE photos
                SET face_attempts = 0,
                    faces_processed = EXISTS (SELECT 1 FROM faces WHERE photo_id = photos.id)
              WHERE {FAILED}"
        ),
        [],
    )?;
    tx.execute(
        "INSERT OR REPLACE INTO library_meta (key, value) VALUES (?1, '1')",
        [DONE],
    )?;
    tx.commit()?;
    Ok(photos)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_bytes_say_what_a_file_is() {
        let of = Inside::of_bytes;
        assert_eq!(of(b"\0\0\0\x18ftypheic\0\0\0\0"), Inside::Heif);
        assert_eq!(
            of(b"\xff\xd8\xff\xe1\0\x10Exif"),
            Inside::Image(ImageFormat::Jpeg)
        );
        assert_eq!(of(&[0; 32]), Inside::Zeros);
        assert_eq!(of(b"XXXXXXXXXXXX"), Inside::Unknown);
        assert_eq!(Inside::Image(ImageFormat::Jpeg).name(), "jpg");
    }

    #[test]
    fn heic_photos_given_up_on_are_queued_once() {
        let conn = Connection::open_in_memory().unwrap();
        crate::db::create_schema(&conn).unwrap();
        for (id, name, thumbnailed) in [
            (1, "a.HEIC", false),
            (2, "b.heic", true),
            (3, "c.jpg", false),
        ] {
            conn.execute(
                "INSERT INTO photos (id, file_path, file_name, file_hash, file_size, thumbnailed,
                                     faces_processed, face_attempts)
                 VALUES (?1, ?2, ?2, ?2, 1, ?3, TRUE, 3)",
                rusqlite::params![id, name, thumbnailed],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO semantic_index_state (photo_id, model_key, status, attempts)
                 VALUES (?1, 'm', 'failed', 1)",
                [id],
            )
            .unwrap();
        }
        let waiting = || -> (i64, i64) {
            conn.query_row(
                "SELECT (SELECT SUM(id) FROM photos WHERE NOT faces_processed AND face_attempts = 0),
                        (SELECT SUM(photo_id) FROM semantic_index_state)",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap()
        };
        assert_eq!(retry_misnamed(&conn).unwrap(), 1);
        assert_eq!(waiting(), (1, 5));
        assert_eq!(retry_misnamed(&conn).unwrap(), 0);
    }
}
