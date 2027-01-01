//! The site's videos: small copies of the parts that were chosen. They take
//! the room that the photos leave, and no photo is made smaller for them.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use anyhow::Result;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::pictures::{self, Picture};
use crate::engine::Library;
use crate::film::{self, Small};
use crate::jobs::Handle;
use crate::paths::write_replace;
use crate::trips::{Trip, TripPhoto, Why, Without};

/// Good enough to fill a phone, then smaller when there isn't the room.
const STEPS: [Small; 3] = [
    Small {
        side: 1280,
        quality: 24,
        kbits: 3500,
    },
    Small {
        side: 960,
        quality: 26,
        kbits: 1800,
    },
    Small {
        side: 640,
        quality: 28,
        kbits: 900,
    },
];

/// A video on the site: `clips/<name>.mp4`, and its first picture, which lies
/// with the photos.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Film {
    pub picture: Picture,
    pub bytes: u64,
}

impl Film {
    pub fn file(&self) -> String {
        format!("clips/{}.mp4", self.picture.name)
    }

    fn all(&self) -> u64 {
        self.bytes + self.picture.bytes
    }
}

#[derive(Default)]
pub struct Films {
    pub by_id: HashMap<i64, Film>,
    pub without: Vec<Without>,
    /// When there is no photo to open with: the first picture of a video.
    pub cover: Option<Picture>,
}

/// Pictures of videos begin with this, and those of photos never do.
pub const MARK: char = 'v';

fn name(p: &TripPhoto, step: usize) -> String {
    let mut hash = Sha256::new();
    // Goes up when copies are made in another way, or old ones would be kept.
    hash.update(b"1");
    hash.update(&p.photo.hash);
    hash.update([step as u8]);
    if let Some(cut) = p.cut() {
        hash.update(cut.from.to_le_bytes());
        hash.update(cut.to.to_le_bytes());
    }
    let hash: String = hash.finalize()[..6]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    format!("{MARK}{hash}")
}

fn make(
    library: &Library,
    program: &Path,
    p: &TripPhoto,
    site: &Path,
    step: usize,
    job: &Handle,
) -> Result<Film> {
    let name = name(p, step);
    let video = library.original(&p.photo)?;
    let to = site.join("clips").join(format!("{name}.mp4"));
    let part = to.with_extension("part");
    let cut = p.cut().unwrap_or_else(|| crate::trips::Cut::usual(0));
    let made = film::shrink(program, &video, cut, STEPS[step], &part, job)
        .and_then(|()| film::first_picture(program, &part))
        .and_then(|first| pictures::of_video(&first, &name, &site.join("img")))
        .and_then(|picture| {
            std::fs::rename(&part, &to)?;
            let bytes = to.metadata()?.len();
            Ok(Film { picture, bytes })
        });
    if made.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    made
}

/// Make the trip's videos in `site/clips`, within `room` bytes.
pub fn make_all(
    library: &Library,
    program: Option<&Path>,
    trip: &Trip,
    site: &Path,
    notes: &Path,
    room: u64,
    job: &Handle,
) -> Result<Films> {
    let clips: Vec<&TripPhoto> = trip.clips().filter(|p| !p.missing).collect();
    let mut films = Films::default();
    let mut kept: HashMap<String, Film> = HashMap::new();
    let leave = |films: &mut Films, p: &TripPhoto, why: Why| {
        films.without.push(Without {
            hash: p.photo.hash.clone(),
            why,
        });
    };
    if let (Some(program), false) = (program, clips.is_empty()) {
        std::fs::create_dir_all(site.join("clips"))?;
        kept = std::fs::read(notes)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        let mut unread: HashSet<i64> = HashSet::new();
        for step in 0..STEPS.len() {
            films.by_id.clear();
            for (i, p) in clips.iter().enumerate() {
                if unread.contains(&p.photo.id) {
                    continue;
                }
                job.check()?;
                job.step("Making the videos small", i as u64 + 1, clips.len() as u64);
                let name = name(p, step);
                let there = |f: &&Film| {
                    site.join(f.file()).is_file()
                        && site.join(format!("img/{name}.webp")).is_file()
                        && site.join(format!("img/{name}-s.webp")).is_file()
                };
                let had = kept.get(&name).filter(there).cloned();
                let made = match had {
                    Some(had) => Ok(had),
                    None => make(library, program, p, site, step, job),
                };
                job.check()?;
                match made {
                    Ok(film) => {
                        kept.insert(name, film.clone());
                        films.by_id.insert(p.photo.id, film);
                    }
                    Err(e) => {
                        tracing::warn!("{}: {e:#}", p.photo.path);
                        unread.insert(p.photo.id);
                    }
                }
            }
            if films.by_id.values().map(Film::all).sum::<u64>() <= room {
                break;
            }
        }
        // Still too much: as many as there is room for.
        let mut left = room;
        for p in &clips {
            let id = p.photo.id;
            match films.by_id.get(&id).map(Film::all) {
                None => leave(&mut films, p, Why::Unread),
                Some(size) if size > left => {
                    films.by_id.remove(&id);
                    leave(&mut films, p, Why::Room);
                }
                Some(size) => left -= size,
            }
        }
    } else {
        for p in &clips {
            leave(&mut films, p, Why::Tool);
        }
    }

    // Noted with the rest, for the site with all trips.
    if trip.stills().next().is_none() {
        let first = trip
            .cover_photo()
            .and_then(|p| films.by_id.get(&p.photo.id));
        let first = first.or_else(|| clips.iter().find_map(|p| films.by_id.get(&p.photo.id)));
        films.cover = first.map(|f| f.picture.clone());
    }
    for (name, film) in &mut kept {
        film.picture.cover = films.cover.as_ref().is_some_and(|c| c.name == *name);
    }

    // Only what the site shows stays.
    let used: HashSet<&str> = films
        .by_id
        .values()
        .map(|f| f.picture.name.as_str())
        .collect();
    for folder in ["img", "clips"] {
        let Ok(files) = std::fs::read_dir(site.join(folder)) else {
            continue;
        };
        for file in files.flatten() {
            let file_name = file.file_name().to_string_lossy().to_string();
            let stem = file_name.split(['.', '-']).next().unwrap_or("");
            if stem.starts_with(MARK) && (!used.contains(stem) || file_name.ends_with(".part")) {
                std::fs::remove_file(file.path())?;
            }
        }
    }
    // Gone when it is empty.
    let _ = std::fs::remove_dir(site.join("clips"));
    kept.retain(|name, _| used.contains(name.as_str()));
    if !kept.is_empty() || notes.exists() {
        write_replace(notes, &serde_json::to_vec(&kept)?)?;
    }
    Ok(films)
}
