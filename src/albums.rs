//! Favourites and albums.
//!
//! Both are Smriti's: they are in its own index and only written through its
//! own functions, so either app shows what was done in the other. Smriti has
//! no way to choose an album's cover, so that is a note of Wayleaf's beside it
//! in the index. It goes and comes back with the index then, as the albums do.

use std::collections::HashMap;

use anyhow::{ensure, Context, Result};
use rusqlite::OptionalExtension;
use serde::Serialize;
use smriti::db::album_repo::AlbumRepo;
use smriti::db::photo_repo::PhotoRepo;

use crate::engine::Library;
use crate::videos::SHOWN;

const GONE: &str = "That album isn't there any more";
/// As long as a trip's name can be.
const LONGEST: usize = 120;

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Album {
    pub id: i64,
    pub name: String,
    pub photos: i64,
    pub videos: i64,
    pub cover: Option<i64>,
    /// The days of its first and last photo, where they have a date.
    pub start: Option<String>,
    pub end: Option<String>,
}

/// The favourites, as an album like the others.
#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct Favourites {
    pub photos: i64,
    pub videos: i64,
    pub cover: Option<i64>,
}

fn cover_key(album: i64) -> String {
    format!("wayleaf.album_cover.{album}")
}

fn named(name: &str) -> Result<&str> {
    let name = name.trim();
    ensure!(!name.is_empty(), "Give the album a name");
    ensure!(name.chars().count() <= LONGEST, "That name is too long");
    Ok(name)
}

impl Library {
    /// The favourite photos and videos, the newest first.
    pub fn favourites(&self) -> Result<Vec<i64>> {
        Ok(self.hearted()?.into_iter().map(|(id, _)| id).collect())
    }

    /// The favourites as one album.
    pub fn favourites_album(&self) -> Result<Favourites> {
        let all = self.hearted()?;
        let videos = all.iter().filter(|(_, video)| *video).count();
        Ok(Favourites {
            photos: (all.len() - videos) as i64,
            videos: videos as i64,
            cover: all.iter().find(|(_, video)| !video).map(|(id, _)| *id),
        })
    }

    /// With whether it is a video.
    fn hearted(&self) -> Result<Vec<(i64, bool)>> {
        let all = self
            .dated()
            .prepare(&format!(
                "SELECT id, media_type = 'video' FROM photos
                 WHERE is_favorite = TRUE AND is_trashed = FALSE AND {SHOWN}
                 ORDER BY date_taken IS NULL, date_taken DESC, id DESC"
            ))?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(all)
    }

    /// Make these photos favourites, or not any longer.
    pub fn set_favourites(&self, photos: &[i64], yes: bool) -> Result<()> {
        let db = self.writer();
        let all = db.conn.unchecked_transaction()?;
        for id in photos {
            PhotoRepo::new(&all).set_favorite(*id, yes)?;
        }
        Ok(all.commit()?)
    }

    /// Every album, the one changed last first.
    pub fn albums(&self) -> Result<Vec<Album>> {
        // With the dates to believe, and photos and videos apart: Smriti
        // counts them as one.
        let conn = self.dated();
        let mut inside: HashMap<i64, Album> = conn
            .prepare(&format!(
                "SELECT a.album_id, SUM(media_type = 'photo'), SUM(media_type = 'video'),
                        substr(MIN(date_taken), 1, 10), substr(MAX(date_taken), 1, 10)
                 FROM album_photos a JOIN photos ON photos.id = a.photo_id
                 WHERE is_trashed = FALSE AND {SHOWN} GROUP BY a.album_id"
            ))?
            .query_map([], |r| {
                let id = r.get(0)?;
                let album = Album {
                    id,
                    name: String::new(),
                    photos: r.get(1)?,
                    videos: r.get(2)?,
                    cover: None,
                    start: r.get(3)?,
                    end: r.get(4)?,
                };
                Ok((id, album))
            })?
            .collect::<rusqlite::Result<_>>()?;
        let mut chosen = conn.prepare(
            "SELECT p.id FROM library_meta m JOIN photos p ON p.id = CAST(m.value AS INTEGER)
             JOIN album_photos a ON a.photo_id = p.id AND a.album_id = ?2
             WHERE m.key = ?1 AND p.is_trashed = FALSE",
        )?;
        let mut newest = conn.prepare(
            "SELECT p.id FROM album_photos a JOIN photos p ON p.id = a.photo_id
             WHERE a.album_id = ?1 AND p.is_trashed = FALSE AND p.media_type = 'photo'
             ORDER BY p.id = ?2 DESC, p.date_taken DESC, p.id DESC LIMIT 1",
        )?;
        let mut records = AlbumRepo::new(&conn).get_all()?;
        // Its times are to the second.
        records.sort_by(|a, b| (&b.updated_at, b.id).cmp(&(&a.updated_at, a.id)));
        records
            .into_iter()
            .map(|record| {
                let id = record.id;
                // The one that was chosen, or else the one Smriti picked.
                let mut cover: Option<i64> = chosen
                    .query_row((cover_key(id), id), |r| r.get(0))
                    .optional()?;
                if cover.is_none() {
                    cover = newest
                        .query_row((id, record.cover_photo_id), |r| r.get(0))
                        .optional()?;
                }
                let inside = inside.remove(&id);
                Ok(Album {
                    id,
                    name: record.name,
                    cover,
                    photos: inside.as_ref().map_or(0, |a| a.photos),
                    videos: inside.as_ref().map_or(0, |a| a.videos),
                    start: inside.as_ref().and_then(|a| a.start.clone()),
                    end: inside.and_then(|a| a.end),
                })
            })
            .collect()
    }

    pub fn album(&self, id: i64) -> Result<Album> {
        self.albums()?
            .into_iter()
            .find(|a| a.id == id)
            .context(GONE)
    }

    pub fn new_album(&self, name: &str, photos: &[i64]) -> Result<Album> {
        let name = named(name)?;
        let id = {
            let db = self.writer();
            let albums = AlbumRepo::new(&db.conn);
            let id = albums.create(name)?;
            albums.add_photos(id, photos)?;
            id
        };
        // One that Smriti deleted may have had this number.
        self.remove_meta(&cover_key(id))?;
        self.album(id)
    }

    pub fn rename_album(&self, id: i64, name: &str) -> Result<()> {
        let name = named(name)?;
        self.album(id)?;
        AlbumRepo::new(&self.writer().conn).rename(id, name)?;
        Ok(())
    }

    pub fn set_album_cover(&self, id: i64, photo: i64) -> Result<()> {
        self.album(id)?;
        let inside = AlbumRepo::new(&self.conn()).get_album_photo_ids(id)?;
        ensure!(inside.contains(&photo), "That photo isn't in the album");
        ensure!(!self.photos(&[photo])?.is_empty(), "A cover is a photo");
        self.set_meta(&cover_key(id), &photo.to_string())
    }

    /// Put photos in, or take them out. Says how many went.
    pub fn fill_album(&self, id: i64, photos: &[i64], yes: bool) -> Result<usize> {
        self.album(id)?;
        let db = self.writer();
        let albums = AlbumRepo::new(&db.conn);
        Ok(if yes {
            albums.add_photos(id, photos)?
        } else {
            albums.remove_photos(id, photos)?
        })
    }

    /// Only the album: its photos stay where they are.
    pub fn delete_album(&self, id: i64) -> Result<()> {
        self.album(id)?;
        AlbumRepo::new(&self.writer().conn).delete(id)?;
        self.remove_meta(&cover_key(id))
    }

    /// The albums a photo is in, by name.
    pub fn albums_with(&self, photo: i64) -> Result<Vec<(i64, String)>> {
        Ok(AlbumRepo::new(&self.conn()).get_albums_for_photo(photo)?)
    }
}
