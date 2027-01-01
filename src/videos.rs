//! Videos, looked through beside the photos.
//!
//! Nothing in Wayleaf can take a picture out of a video, but the browser that
//! shows the page can. So the page draws one and hands it over, once, and it is
//! kept in the index's own folder. The video itself is only ever read.

use std::io::SeekFrom;
use std::path::{Path, PathBuf};

use anyhow::{ensure, Context, Result};
use chrono::NaiveDate;
use rusqlite::OptionalExtension;
use serde::Serialize;
use tokio::io::{AsyncReadExt, AsyncSeekExt};

use crate::engine::{photo_from, Library, Photo, PHOTO_COLUMNS};

const GONE: &str = "That video isn't in the folder any more";
/// Set once the videos were read by an engine that knows their length and
/// shape. The ones before it only looked for a date.
const READ_KEY: &str = "wayleaf.videos_read";
/// Larger than the page ever draws one.
const LARGEST_PICTURE: u32 = 2000;
/// How much of a video is read from the drive at once.
const PIECE: usize = 256 * 1024;

/// What the gallery shows, as a condition on `photos`: all but the short clip
/// an iPhone saves beside each live photo, with the photo's own name. Those
/// would show most photos twice.
pub const SHOWN: &str = "(media_type = 'photo' OR COALESCE(duration_ms, 0) > 5000
    OR LOWER(substr(file_path, -4)) NOT IN ('.mov', '.mp4')
    OR NOT EXISTS (
        SELECT 1 FROM main.photos still WHERE still.is_trashed = FALSE AND still.file_path IN (
            substr(photos.file_path, 1, length(photos.file_path) - 4) || '.HEIC',
            substr(photos.file_path, 1, length(photos.file_path) - 4) || '.heic',
            substr(photos.file_path, 1, length(photos.file_path) - 4) || '.JPG',
            substr(photos.file_path, 1, length(photos.file_path) - 4) || '.jpg',
            substr(photos.file_path, 1, length(photos.file_path) - 4) || '.JPEG',
            substr(photos.file_path, 1, length(photos.file_path) - 4) || '.jpeg')))";

/// One video among the photos.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Clip {
    pub id: i64,
    /// How long it is, when that is known.
    pub seconds: Option<i64>,
    /// Whether there is a picture of it.
    pub drawn: bool,
}

impl Clip {
    pub fn of(id: i64, duration_ms: Option<i64>, drawn: bool) -> Self {
        Self {
            id,
            // As players say it: a clip of 12.9 seconds is 0:12. Old cameras
            // are a hair short of the whole second.
            seconds: duration_ms
                .filter(|ms| *ms > 0)
                .map(|ms| ((ms + 50) / 1000).max(1)),
            drawn,
        }
    }
}

/// What the page saw when it opened a video.
#[derive(Debug, Clone, Copy, Default, serde::Deserialize)]
pub struct Seen {
    #[serde(default)]
    pub ms: i64,
    #[serde(default)]
    pub w: i64,
    #[serde(default)]
    pub h: i64,
}

/// A name from the index is a hash, but it ends up in a path.
fn picture_path(root: &Path, hash: &str) -> Option<PathBuf> {
    let plain = hash.len() > 2 && hash.bytes().all(|b| b.is_ascii_alphanumeric());
    plain.then(|| {
        root.join(".photovault/video-pictures")
            .join(&hash[..2])
            .join(format!("{hash}.jpg"))
    })
}

impl Library {
    /// Where a video is, and the hash of what is in it.
    fn video(&self, id: i64) -> Result<(String, String)> {
        self.conn()
            .query_row(
                "SELECT file_path, file_hash FROM photos
                 WHERE id = ?1 AND is_trashed = FALSE AND media_type = 'video'",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?
            .context(GONE)
    }

    /// Those of these that are videos.
    pub fn clips(&self, ids: &[i64]) -> Result<Vec<Clip>> {
        let conn = self.conn();
        let mut found = Vec::new();
        for some in ids.chunks(900) {
            let marks = vec!["?"; some.len()].join(",");
            let mut stmt = conn.prepare(&format!(
                "SELECT id, duration_ms, COALESCE(thumbnailed, FALSE) FROM photos
                 WHERE id IN ({marks}) AND is_trashed = FALSE AND media_type = 'video'"
            ))?;
            let rows = stmt.query_map(rusqlite::params_from_iter(some), |r| {
                Ok(Clip::of(r.get(0)?, r.get(1)?, r.get(2)?))
            })?;
            for clip in rows {
                found.push(clip?);
            }
        }
        Ok(found)
    }

    /// Every video taken from the first day to the last, in time order.
    pub fn videos_between(&self, first: NaiveDate, last: NaiveDate) -> Result<Vec<Photo>> {
        let conn = self.dated();
        let mut stmt = conn.prepare(&format!(
            "SELECT {PHOTO_COLUMNS} FROM photos
             WHERE is_trashed = FALSE AND media_type = 'video' AND {SHOWN}
               AND date_taken IS NOT NULL AND date(date_taken) BETWEEN ?1 AND ?2
             ORDER BY date_taken, id"
        ))?;
        let rows = stmt.query_map([first.to_string(), last.to_string()], photo_from)?;
        let mut videos: Vec<Photo> = rows.collect::<rusqlite::Result<_>>()?;
        drop(stmt);
        drop(conn);
        self.name_places(&mut videos);
        Ok(videos)
    }

    /// The video itself, to be read or handed to a player.
    pub fn video_file(&self, id: i64) -> Result<PathBuf> {
        let at = self.on_disk(&self.video(id)?.0)?;
        ensure!(at.is_file(), GONE);
        Ok(at)
    }

    /// The picture that a page drew of it, in full.
    pub(crate) fn video_picture(&self, hash: &str) -> Result<PathBuf> {
        picture_path(&self.root, hash)
            .filter(|at| at.is_file())
            .context("There is no picture of that video yet")
    }

    /// Keep the picture a page drew of a video, and what it found out.
    pub fn keep_video_picture(&self, id: i64, jpeg: &[u8], seen: Seen) -> Result<()> {
        let (_, hash) = self.video(id)?;
        let at = picture_path(&self.root, &hash).context(GONE)?;
        let picture = image::load_from_memory_with_format(jpeg, image::ImageFormat::Jpeg)
            .context("That isn't a picture")?;
        let largest = picture.width().max(picture.height());
        ensure!(largest <= LARGEST_PICTURE, "That picture is too large");
        let folder = at.parent().expect("a folder of its own");
        std::fs::create_dir_all(folder)?;
        // Two pages can draw the same one at once.
        let part = folder.join(format!("{hash}-{:08x}.part", rand::random::<u32>()));
        let kept = std::fs::write(&part, jpeg).and_then(|()| std::fs::rename(&part, &at));
        if kept.is_err() {
            let _ = std::fs::remove_file(&part);
        }
        kept?;
        // What the file itself said stays.
        let known = |n: i64| (n > 0).then_some(n);
        self.writer().conn.execute(
            "UPDATE photos SET thumbnailed = TRUE,
                    duration_ms = COALESCE(NULLIF(duration_ms, 0), ?3),
                    width = COALESCE(NULLIF(width, 0), ?4),
                    height = COALESCE(NULLIF(height, 0), ?5)
             WHERE id = ?1 AND file_hash = ?2",
            rusqlite::params![id, hash, known(seen.ms), known(seen.w), known(seen.h)],
        )?;
        Ok(())
    }

    /// Have the engine read the videos of an older index once more, for their
    /// length, their shape and a better time. That takes a small part of each
    /// file. Google Photos knew more than the files it handed out.
    pub(crate) fn read_videos_once(&self) -> Result<()> {
        if self.get_meta(READ_KEY).is_some() {
            return Ok(());
        }
        self.writer().conn.execute(
            "UPDATE photos SET metadata_extracted = FALSE
             WHERE media_type = 'video' AND is_trashed = FALSE
               AND COALESCE(date_taken_source, '') != 'google_takeout'
               AND file_path NOT IN (SELECT file_path FROM google_takeout_items
                                     WHERE metadata_json IS NOT NULL)",
            [],
        )?;
        self.set_meta(READ_KEY, "1")
    }
}

/// What to say a file is, so that every browser tries to play it.
pub fn kind(path: &Path) -> &'static str {
    let end = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    match end.to_ascii_lowercase().as_str() {
        // QuickTime and MP4 are the same inside, and browsers only know MP4.
        "mp4" | "m4v" | "mov" => "video/mp4",
        "webm" => "video/webm",
        "mkv" => "video/x-matroska",
        "3gp" | "3g2" => "video/3gpp",
        "avi" => "video/x-msvideo",
        "mts" | "m2ts" => "video/mp2t",
        _ => "application/octet-stream",
    }
}

/// The part a player asks for, as first and last byte.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Part {
    All,
    Some(u64, u64),
    /// It asks for what isn't there.
    Beyond,
}

/// Read `Range: bytes=...`. What isn't understood is answered with all of it.
pub fn part(asked: Option<&str>, length: u64) -> Part {
    let Some((from, to)) = asked
        .and_then(|a| a.trim().strip_prefix("bytes="))
        .filter(|a| !a.contains(','))
        .and_then(|a| a.split_once('-'))
    else {
        return Part::All;
    };
    let (from, to) = (from.trim(), to.trim());
    let last = length.saturating_sub(1);
    if from.is_empty() {
        return match to.parse::<u64>() {
            Ok(0) => Part::Beyond,
            Ok(_) if length == 0 => Part::Beyond,
            Ok(end) => Part::Some(length.saturating_sub(end), last),
            Err(_) => Part::All,
        };
    }
    let Ok(from) = from.parse::<u64>() else {
        return Part::All;
    };
    let to = match to {
        "" => last,
        to => match to.parse::<u64>() {
            Ok(to) if to >= from => to.min(last),
            _ => return Part::All,
        },
    };
    if from >= length {
        return Part::Beyond;
    }
    Part::Some(from, to)
}

/// This much of a file from there on, a piece at a time: a player that has
/// enough for now stops the reading.
pub async fn pieces(
    mut file: tokio::fs::File,
    from: u64,
    length: u64,
) -> std::io::Result<axum::body::Body> {
    file.seek(SeekFrom::Start(from)).await?;
    let stream = futures::stream::try_unfold((file, length), |(mut file, left)| async move {
        if left == 0 {
            return Ok::<_, std::io::Error>(None);
        }
        let mut piece = vec![0; PIECE.min(usize::try_from(left).unwrap_or(PIECE))];
        let read = file.read(&mut piece).await?;
        if read == 0 {
            return Err(std::io::ErrorKind::UnexpectedEof.into());
        }
        piece.truncate(read);
        Ok(Some((piece, (file, left - read as u64))))
    });
    Ok(axum::body::Body::from_stream(stream))
}

/// Open a file in the program this computer uses for it.
pub fn open_outside(path: &Path) -> Result<()> {
    open::that_detached(plain(path)).context("This computer has no program that opens it")
}

/// A path without the long form of Windows, which not all programs understand.
pub fn plain(path: &Path) -> &Path {
    path.to_str()
        .and_then(|text| text.strip_prefix(r"\\?\"))
        .filter(|rest| !rest.starts_with("UNC"))
        .map_or(path, Path::new)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_player_asks_for_parts() {
        for (asked, answer) in [
            (None, Part::All),
            (Some("bytes=0-"), Part::Some(0, 99)),
            (Some("bytes=10-19"), Part::Some(10, 19)),
            (Some("bytes=90-500"), Part::Some(90, 99)),
            (Some("bytes=-30"), Part::Some(70, 99)),
            (Some("bytes=-300"), Part::Some(0, 99)),
            (Some("bytes=100-"), Part::Beyond),
            (Some("bytes=-0"), Part::Beyond),
            (Some("bytes=20-10"), Part::All),
            (Some("bytes=0-1,5-6"), Part::All),
            (Some("bytes=a-b"), Part::All),
            (Some("lines=1-2"), Part::All),
        ] {
            assert_eq!(part(asked, 100), answer, "{asked:?}");
        }
        assert_eq!(part(Some("bytes=0-"), 0), Part::Beyond);
    }

    #[test]
    fn a_picture_stays_in_its_folder() {
        let root = Path::new("photos");
        assert!(picture_path(root, "../../x").is_none());
        assert!(picture_path(root, "").is_none());
        assert!(picture_path(root, "ab12cd").unwrap().starts_with(root));
    }

    #[test]
    fn lengths_as_players_say_them() {
        let seconds = |ms| Clip::of(1, ms, false).seconds;
        assert_eq!(seconds(Some(12_900)), Some(12));
        assert_eq!(seconds(Some(3999)), Some(4));
        assert_eq!(seconds(Some(300)), Some(1));
        assert_eq!(seconds(Some(0)), None);
        assert_eq!(seconds(None), None);
    }
}
