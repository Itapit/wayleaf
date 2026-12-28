//! Reading and writing trips.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use anyhow::{anyhow, bail, Context, Result};

use super::{slug, Trip};
use crate::engine::{Library, Photo};
use crate::paths::write_atomic;

/// Someone else (another tab) changed the trip since it was read.
#[derive(Debug)]
pub struct Changed;

impl std::fmt::Display for Changed {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(
            f,
            "This trip was changed in another window. Load it again to carry on."
        )
    }
}

impl std::error::Error for Changed {}

pub struct Store {
    dir: PathBuf,
    /// One change at a time.
    writing: Mutex<()>,
}

const DELETED: &str = ".deleted";

impl Store {
    pub fn new(dir: &Path) -> Self {
        Self {
            dir: dir.to_path_buf(),
            writing: Mutex::new(()),
        }
    }

    /// A trip's folder. Refuses anything that isn't a plain name, since ids
    /// come from the address bar.
    pub fn folder(&self, id: &str) -> Result<PathBuf> {
        let plain = !id.is_empty()
            && id.len() <= 80
            && id
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
        if !plain {
            bail!("There's no such trip");
        }
        Ok(self.dir.join(id))
    }

    pub fn load(&self, id: &str) -> Result<Trip> {
        let file = self.folder(id)?.join("trip.json");
        let read =
            |file: &Path| -> Result<Trip> { Ok(serde_json::from_slice(&std::fs::read(file)?)?) };
        read(&file).or_else(|e| {
            // The one before is kept for exactly this.
            let before = file.with_extension("json.bak");
            if before.is_file() {
                tracing::warn!(
                    "{} can't be read ({e}); using the one before",
                    file.display()
                );
                return read(&before);
            }
            Err(e).context("There's no such trip")
        })
    }

    /// All trips, newest first. One that can't be read doesn't hide the rest.
    pub fn all(&self) -> Vec<Trip> {
        let Ok(entries) = std::fs::read_dir(&self.dir) else {
            return Vec::new();
        };
        let mut trips: Vec<Trip> = entries
            .flatten()
            .filter(|e| e.path().join("trip.json").is_file())
            .filter_map(|e| {
                let id = e.file_name().to_string_lossy().to_string();
                self.load(&id)
                    .map_err(|e| tracing::warn!("trip {id}: {e:#}"))
                    .ok()
            })
            .collect();
        trips.sort_by_key(|t| (std::cmp::Reverse(t.start), t.id.clone()));
        trips
    }

    /// Put a new trip in a folder of its own, named after it.
    pub fn add(&self, mut trip: Trip) -> Result<Trip> {
        let _one = self.writing.lock().unwrap_or_else(|e| e.into_inner());
        let name = match slug(&trip.title).as_str() {
            "" => "trip".to_string(),
            name => name.to_string(),
        };
        let base = format!("{name}-{}", trip.start.format("%Y-%m"));
        std::fs::create_dir_all(&self.dir)?;
        for n in 1..1000 {
            let id = if n == 1 {
                base.clone()
            } else {
                format!("{base}-{n}")
            };
            match std::fs::create_dir(self.folder(&id)?) {
                Ok(()) => {
                    trip.id = id;
                    trip.rev = 1;
                    self.write(&trip)?;
                    return Ok(trip);
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e).context("The trip's folder couldn't be made"),
            }
        }
        bail!("There are too many trips with that name")
    }

    /// Change a trip. With `rev`, only if it is still the one that was read.
    pub fn change(
        &self,
        id: &str,
        rev: Option<u64>,
        change: impl FnOnce(&mut Trip) -> Result<()>,
    ) -> Result<Trip> {
        let _one = self.writing.lock().unwrap_or_else(|e| e.into_inner());
        let before = self.load(id)?;
        if rev.is_some_and(|rev| rev != before.rev) {
            return Err(anyhow!(Changed));
        }
        let mut trip = before.clone();
        change(&mut trip)?;
        if trip != before {
            trip.rev = before.rev + 1;
            self.write(&trip)?;
        }
        Ok(trip)
    }

    /// Note something about the trip (built, published) that isn't a change
    /// to the trip itself.
    pub fn note(&self, id: &str, note: impl FnOnce(&mut Trip)) -> Result<Trip> {
        let _one = self.writing.lock().unwrap_or_else(|e| e.into_inner());
        let mut trip = self.load(id)?;
        note(&mut trip);
        self.write(&trip)?;
        Ok(trip)
    }

    /// Keep a trip whose photos were pointed at the index as it is now. Not a
    /// change of the person's, so the number only goes up when photos have
    /// new numbers: a page still holding the old ones must load it again.
    /// `None` when the trip was changed since `before` was read.
    pub fn renew(&self, before: &Trip, mut fresh: Trip) -> Result<Option<Trip>> {
        let _one = self.writing.lock().unwrap_or_else(|e| e.into_inner());
        if self.load(&before.id)? != *before {
            return Ok(None);
        }
        let numbers = |t: &Trip| t.photos().map(|p| p.photo.id).collect::<Vec<_>>();
        if numbers(before) != numbers(&fresh) {
            fresh.rev = before.rev + 1;
            // The sites made of it are as good as they were.
            if let Some(built) = fresh.built.as_mut().filter(|b| b.rev == before.rev) {
                built.rev = fresh.rev;
            }
            if let Some(sent) = fresh.published.as_mut().filter(|p| p.rev == before.rev) {
                sent.rev = fresh.rev;
            }
        }
        self.write(&fresh)?;
        Ok(Some(fresh))
    }

    fn write(&self, trip: &Trip) -> Result<()> {
        let file = self.folder(&trip.id)?.join("trip.json");
        if file.is_file() {
            // Only a good one replaces the spare.
            let current = std::fs::read(&file)?;
            if serde_json::from_slice::<Trip>(&current).is_ok() {
                write_atomic(&file.with_extension("json.bak"), &current)?;
            }
        }
        write_atomic(&file, &serde_json::to_vec_pretty(trip)?)
            .with_context(|| format!("The trip couldn't be saved in {}", file.display()))
    }

    /// Put a trip's folder aside. It can be brought back.
    pub fn delete(&self, id: &str) -> Result<()> {
        let _one = self.writing.lock().unwrap_or_else(|e| e.into_inner());
        let folder = self.folder(id)?;
        if !folder.join("trip.json").is_file() {
            bail!("There's no such trip");
        }
        let aside = self.dir.join(DELETED);
        std::fs::create_dir_all(&aside)?;
        let mut target = aside.join(id);
        let mut n = 1;
        while target.exists() {
            n += 1;
            target = aside.join(format!("{id}.{n}"));
        }
        std::fs::rename(folder, target)
            .context("The trip's folder is in use. Close what has it open and try again")
    }

    pub fn bring_back(&self, id: &str) -> Result<Trip> {
        let _one = self.writing.lock().unwrap_or_else(|e| e.into_inner());
        let folder = self.folder(id)?;
        if folder.exists() {
            bail!("There's a trip in that folder already");
        }
        // The last one deleted under this name.
        let aside = self.dir.join(DELETED);
        let newest = (2..1000)
            .map(|n| aside.join(format!("{id}.{n}")))
            .take_while(|p| p.exists())
            .last()
            .unwrap_or_else(|| aside.join(id));
        std::fs::rename(newest, folder).context("That trip can't be brought back")?;
        self.load(id)
    }
}

/// Point a trip's photos at the index as it is now. Returns whether any moved.
///
/// A new index gives every photo another number, and the numbers overlap: 1
/// may be 2 now, and 2 be 3. So the cover and the approved photos are looked
/// up once, by their old numbers. A photo that isn't found gets a number no
/// index uses, or it would be taken for whichever photo has its old one now.
pub fn relink(trip: &mut Trip, library: &Library) -> Result<bool> {
    let ids: Vec<i64> = trip.photos().map(|p| p.photo.id).collect();
    let now: HashMap<i64, Photo> = library
        .photos(&ids)?
        .into_iter()
        .map(|p| (p.id, p))
        .collect();
    let mut nowhere = ids.iter().copied().min().unwrap_or(0).min(0);
    let mut numbers: HashMap<i64, i64> = HashMap::new();
    let mut changed = false;
    for photo in trip.photos_mut() {
        let was = photo.photo.id;
        let same = now
            .get(&was)
            .filter(|p| p.hash == photo.photo.hash || p.path == photo.photo.path)
            .cloned();
        let found = same.or_else(|| library.find(&photo.photo.path, &photo.photo.hash));
        let missing = found.is_none();
        changed |= missing != photo.missing;
        photo.missing = missing;
        match found {
            Some(found) => {
                changed |= found != photo.photo;
                photo.photo = found;
            }
            None if was > 0 => {
                nowhere -= 1;
                photo.photo.id = nowhere;
                changed = true;
            }
            None => {}
        }
        numbers.insert(was, photo.photo.id);
    }
    let number = |id: i64| numbers.get(&id).copied().unwrap_or(id);
    trip.cover = trip.cover.map(number);
    for id in &mut trip.external.approved {
        *id = number(*id);
    }
    Ok(changed)
}
