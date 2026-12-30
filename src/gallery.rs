//! All the photos, to look through: every one by day, and what there is to
//! say about one of them.

use anyhow::{anyhow, Context, Result};
use image::ImageFormat;
use rusqlite::OptionalExtension;
use serde::Serialize;
use smriti::services::photo_format::Inside;
use smriti::services::thumbnail::ThumbnailSize;

use crate::engine::{Library, Photo};
use crate::people::{self, Person};
use crate::trips::Trip;
use crate::videos::{Clip, SHOWN};

/// The photos of one day, the newest first. Lists of numbers and not of
/// photos: a page asks for all of them at once, and there can be 25,000.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct GalleryDay {
    /// Nothing for the photos without a date, which come last.
    pub day: Option<String>,
    pub ids: Vec<i64>,
    /// How wide each is for its height, in hundredths, as shown.
    pub shapes: Vec<u32>,
    /// Those that are videos.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub videos: Vec<Clip>,
}

/// One photo, looked at large.
#[derive(Debug, Serialize)]
pub struct About {
    pub photo: Photo,
    /// When it is one.
    pub video: Option<Clip>,
    pub camera: Option<String>,
    pub bytes: i64,
    pub people: Vec<Person>,
    pub trips: Vec<InTrip>,
    pub albums: Vec<InAlbum>,
}

/// A trip the photo was chosen for.
#[derive(Debug, Serialize, PartialEq)]
pub struct InTrip {
    pub id: String,
    pub title: String,
}

/// An album the photo is in.
#[derive(Debug, Serialize, PartialEq)]
pub struct InAlbum {
    pub id: i64,
    pub name: String,
}

/// Which photos to look through.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Which {
    All,
    Favourites,
    Album(i64),
}

/// A photo as the browser gets it.
pub struct Picture {
    pub kind: &'static str,
    pub bytes: Vec<u8>,
}

fn shape(w: i64, h: i64, orientation: i32) -> u32 {
    let (w, h) = match orientation {
        5..=8 => (h, w),
        _ => (w, h),
    };
    if w <= 0 || h <= 0 {
        return 100;
    }
    (w * 100 / h).clamp(10, 1000) as u32
}

impl Library {
    /// These photos by day, the newest first.
    pub fn gallery(&self, which: Which) -> Result<Vec<GalleryDay>> {
        let (only, album) = match which {
            Which::All => ("?1 IS NULL", None),
            Which::Favourites => ("?1 IS NULL AND is_favorite = TRUE", None),
            Which::Album(id) => (
                "id IN (SELECT photo_id FROM album_photos WHERE album_id = ?1)",
                Some(id),
            ),
        };
        // A connection of its own: this reads all of them, and the pictures
        // on the page mustn't wait for it.
        let conn = self.apart()?;
        let mut stmt = conn.prepare(&format!(
            "SELECT id, substr(date_taken, 1, 10), COALESCE(width, 0), COALESCE(height, 0),
                    COALESCE(orientation, 1), media_type = 'video', duration_ms, thumbnailed
             FROM (SELECT id, date_taken, width, height, orientation, media_type, duration_ms,
                          COALESCE(thumbnailed, FALSE) AS thumbnailed
                   FROM photos WHERE is_trashed = FALSE AND {SHOWN} AND {only})
             ORDER BY date_taken IS NULL, date_taken DESC, id DESC"
        ))?;
        let mut days: Vec<GalleryDay> = Vec::new();
        let mut rows = stmt.query([album])?;
        while let Some(row) = rows.next()? {
            let day: Option<String> = row.get(1)?;
            if days.last().is_none_or(|d| d.day != day) {
                days.push(GalleryDay {
                    day,
                    ids: Vec::new(),
                    shapes: Vec::new(),
                    videos: Vec::new(),
                });
            }
            let last = days.last_mut().expect("just added");
            let id = row.get(0)?;
            last.ids.push(id);
            if row.get(5)? {
                last.videos.push(Clip::of(id, row.get(6)?, row.get(7)?));
            }
            last.shapes
                .push(shape(row.get(2)?, row.get(3)?, row.get(4)?));
        }
        Ok(days)
    }

    /// What there is to say about a photo. `trips` are all those made.
    pub fn about(&self, id: i64, trips: &[Trip]) -> Result<About> {
        const GONE: &str = "That photo isn't in the folder any more";
        let photo = self.photo_or_video(id)?.context(GONE)?;
        let (make, model, bytes, video) = self
            .conn()
            .query_row(
                "SELECT camera_make, camera_model, file_size, media_type = 'video', duration_ms,
                        COALESCE(thumbnailed, FALSE)
                 FROM photos WHERE id = ?1",
                [id],
                |r| {
                    Ok((
                        r.get::<_, Option<String>>(0)?,
                        r.get::<_, Option<String>>(1)?,
                        r.get::<_, i64>(2)?,
                        match r.get(3)? {
                            true => Some(Clip::of(id, r.get(4)?, r.get(5)?)),
                            false => None,
                        },
                    ))
                },
            )
            .optional()?
            .context(GONE)?;
        Ok(About {
            camera: camera(make, model),
            bytes,
            video,
            people: people::in_photo(self, id)?,
            trips: trips
                .iter()
                .filter(|t| {
                    t.photos()
                        .any(|p| p.photo.id == id && p.photo.hash == photo.hash)
                })
                .map(|t| InTrip {
                    id: t.id.clone(),
                    title: t.title.clone(),
                })
                .collect(),
            albums: self
                .albums_with(id)?
                .into_iter()
                .map(|(id, name)| InAlbum { id, name })
                .collect(),
            photo,
        })
    }

    /// A photo in a smaller size, or the picture of a video. Only what that takes is looked up: a page
    /// of the gallery asks for a hundred at once.
    pub fn picture(&self, id: i64, size: ThumbnailSize) -> Result<Picture> {
        let (path, hash, orientation, thumbnailed, video) = self.file(id)?;
        if video {
            let whole = self.video_picture(&hash)?;
            let small = self.thumbs.generate_thumbnail(&whole, &hash, 1, size);
            return Ok(Picture {
                kind: "image/jpeg",
                bytes: std::fs::read(small.unwrap_or(whole))?,
            });
        }
        let original = match self.on_disk(&path) {
            Ok(at) => at,
            Err(e) => {
                let raw = e.to_string();
                let reason = self.failures.record(id, &path, &raw);
                let kind = crate::unreadable::safe_file_type(&path);
                tracing::warn!("photo {id} ({kind}) could not be opened: {reason}");
                return Err(anyhow!("{reason}"));
            }
        };
        let small = match self
            .thumbs
            .generate_thumbnail(&original, &hash, orientation, size)
        {
            Ok(small) => small,
            Err(e) => {
                let reason = self.failures.record(id, &path, &e);
                let kind = crate::unreadable::safe_file_type(&path);
                tracing::warn!("photo {id} ({kind}) could not be opened: {reason}");
                return Err(anyhow!("{reason}"));
            }
        };
        let bytes = match std::fs::read(small) {
            Ok(bytes) => bytes,
            Err(e) => {
                let reason = self.failures.record(id, &path, &e.to_string());
                let kind = crate::unreadable::safe_file_type(&path);
                tracing::warn!("photo {id} ({kind}) could not be opened: {reason}");
                return Err(anyhow!("{reason}"));
            }
        };
        self.failures.clear(id);
        if !thumbnailed && size == ThumbnailSize::Medium {
            self.mark_thumbnailed(id, &hash);
        }
        Ok(Picture {
            kind: "image/jpeg",
            bytes,
        })
    }

    /// A photo as sharp as it is: the file itself where a browser can show
    /// it, which also turns it the right way up, or a copy where it can't.
    pub fn sharpest(&self, id: i64) -> Result<Picture> {
        let (path, .., video) = self.file(id)?;
        if video {
            return self.picture(id, ThumbnailSize::Large);
        }
        let original = match self.on_disk(&path) {
            Ok(at) => at,
            Err(e) => {
                let reason = self.failures.record(id, &path, &e.to_string());
                return Err(anyhow!("{reason}"));
            }
        };
        // By what is in the file: a photo named HEIC is often a JPEG.
        let kind = match Inside::of(&original) {
            Ok(Inside::Image(ImageFormat::Jpeg)) => "image/jpeg",
            Ok(Inside::Image(ImageFormat::Png)) => "image/png",
            Ok(Inside::Image(ImageFormat::WebP)) => "image/webp",
            _ => return self.picture(id, ThumbnailSize::Original),
        };
        let bytes = match std::fs::read(original) {
            Ok(bytes) => bytes,
            Err(e) => {
                let reason = self.failures.record(id, &path, &e.to_string());
                return Err(anyhow!("{reason}"));
            }
        };
        self.failures.clear(id);
        Ok(Picture { kind, bytes })
    }

    /// Safe, copyable explanation for why a photo failed to open.
    pub fn photo_why(&self, id: i64) -> Result<crate::unreadable::PhotoWhy> {
        const GONE: &str = "That photo isn't in the folder any more";
        let (path, orientation, w, h, bytes): (String, i32, i64, i64, i64) = self
            .conn()
            .query_row(
                "SELECT file_path, COALESCE(orientation, 1), COALESCE(width, 0),
                        COALESCE(height, 0), file_size
                 FROM photos
                 WHERE id = ?1 AND is_trashed = FALSE AND media_type = 'photo'",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .optional()?
            .context(GONE)?;
        let (w, h) = if (5..=8).contains(&orientation) {
            (h.max(0) as u32, w.max(0) as u32)
        } else {
            (w.max(0) as u32, h.max(0) as u32)
        };
        let file_type = crate::unreadable::safe_file_type(&path);
        let reason = match self.failures.get(id) {
            Some((_, reason)) => reason,
            None => match self.picture(id, ThumbnailSize::Large) {
                Ok(_) => "This photo opens now. Try again.".to_string(),
                Err(e) => self
                    .failures
                    .get(id)
                    .map(|(_, r)| r)
                    .unwrap_or_else(|| crate::unreadable::sanitize_error(&e.to_string())),
            },
        };
        let inside = self
            .on_disk(&path)
            .ok()
            .and_then(|at| Inside::of(&at).ok())
            .map_or("can't be read", Inside::name);
        let details =
            crate::unreadable::format_photo_details(&file_type, inside, w, h, bytes, &reason);
        Ok(crate::unreadable::PhotoWhy { reason, details })
    }

    fn file(&self, id: i64) -> Result<(String, String, i32, bool, bool)> {
        self.conn()
            .query_row(
                "SELECT file_path, file_hash, COALESCE(orientation, 1), COALESCE(thumbnailed, FALSE),
                        media_type = 'video'
                 FROM photos WHERE id = ?1 AND is_trashed = FALSE",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .optional()?
            .context("That photo isn't in the folder any more")
    }
}

/// "Apple iPhone 13", without the maker twice.
fn camera(make: Option<String>, model: Option<String>) -> Option<String> {
    let make = make.unwrap_or_default().trim().to_string();
    let model = model.unwrap_or_default().trim().to_string();
    let said = make
        .split_whitespace()
        .next()
        .is_some_and(|first| model.to_lowercase().starts_with(&first.to_lowercase()));
    let name = if said {
        model
    } else {
        format!("{make} {model}").trim().to_string()
    };
    (!name.is_empty()).then_some(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_photo_turned_on_its_side_is_upright() {
        assert_eq!(shape(4000, 3000, 1), 133);
        assert_eq!(shape(4000, 3000, 6), 75);
        assert_eq!(shape(0, 0, 1), 100);
    }

    #[test]
    fn a_camera_says_its_maker_once() {
        let name = |a: &str, b: &str| camera(Some(a.into()), Some(b.into()));
        assert_eq!(name("Apple", "iPhone 13").unwrap(), "Apple iPhone 13");
        assert_eq!(name("NIKON CORPORATION", "NIKON D90").unwrap(), "NIKON D90");
        assert_eq!(name("", " "), None);
    }
}
