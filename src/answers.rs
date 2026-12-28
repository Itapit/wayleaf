//! What the person said about the trips Wayleaf found: "Not a trip", and where
//! one should be split or two put together.
//!
//! Answers are about photos, not about a found trip's id or a photo's number,
//! so they hold after a new scan, a fresh start and on another drive letter.
//! They are in one small file beside the settings.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};

use anyhow::{bail, Context, Result};
use chrono::{NaiveDate, NaiveDateTime};
use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use smriti::services::journeys::Journey;

use crate::found;

/// Enough photos to know a trip by.
const KNOWN_BY: usize = 40;

/// A photo by where it is and, should it move, by what it is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Mark {
    path: String,
    hash: String,
}

/// A found trip that isn't one.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Not {
    /// How many photos it had.
    count: usize,
    photos: Vec<Mark>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Said {
    not_trips: Vec<Not>,
    /// Two found trips that are one, by a photo of each.
    joined: Vec<[Mark; 2]>,
    /// A new trip starts at this photo.
    starts: Vec<Mark>,
}

#[derive(Default)]
struct Inner {
    file: Option<PathBuf>,
    said: Said,
    /// Goes up with every answer.
    version: u64,
    /// As it was before the last answer, to undo that.
    before: Option<Said>,
}

/// Kept in memory only until [`Answers::keep_in`].
#[derive(Default)]
pub struct Answers(Mutex<Inner>);

impl Answers {
    fn inner(&self) -> MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Read the answers in this file, and write later ones to it.
    pub fn keep_in(&self, file: PathBuf) {
        let said = match std::fs::read(&file) {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|e| {
                // Put aside, not written over.
                tracing::warn!("{} can't be read: {e}", file.display());
                let _ = std::fs::rename(&file, file.with_extension("json.bad"));
                Said::default()
            }),
            Err(_) => Said::default(),
        };
        *self.inner() = Inner {
            file: Some(file),
            said,
            ..Inner::default()
        };
    }

    pub fn version(&self) -> u64 {
        self.inner().version
    }

    fn change(&self, change: impl FnOnce(&mut Said)) -> Result<()> {
        let mut inner = self.inner();
        let mut said = inner.said.clone();
        change(&mut said);
        let before = std::mem::replace(&mut inner.said, said);
        if let Err(e) = inner.write() {
            inner.said = before;
            return Err(e);
        }
        inner.before = Some(before);
        inner.version += 1;
        Ok(())
    }

    /// Take back the last answer.
    pub fn undo(&self) -> Result<()> {
        let Some(before) = self.inner().before.clone() else {
            bail!("There's nothing to undo any more");
        };
        self.change(|said| *said = before)?;
        self.inner().before = None;
        Ok(())
    }

    /// The found trips with what was split and joined, newest first.
    pub fn apply(&self, conn: &Connection, found: Vec<Journey>) -> rusqlite::Result<Vec<Journey>> {
        let said = self.inner().said.clone();
        let mut trips = found;
        for pair in &said.joined {
            let of = |mark, trips: &[Journey]| -> rusqlite::Result<Option<usize>> {
                let id = find(conn, mark)?;
                Ok(id.and_then(|id| trips.iter().position(|t| t.photo_ids.contains(&id))))
            };
            if let (Some(a), Some(b)) = (of(&pair[0], &trips)?, of(&pair[1], &trips)?) {
                if a != b {
                    let second = trips.remove(a.max(b));
                    let first = &mut trips[a.min(b)];
                    *first = found::join(conn, first, &second)?;
                }
            }
        }
        for mark in &said.starts {
            let Some(id) = find(conn, mark)? else {
                continue;
            };
            let at = trips.iter().enumerate().find_map(|(t, trip)| {
                let at = trip.photo_ids.iter().position(|p| *p == id)?;
                Some((t, at))
            });
            if let Some((t, at)) = at.filter(|(_, at)| *at > 0) {
                let parts = found::split(conn, &trips[t], at)?;
                trips.splice(t..=t, parts);
            }
        }
        trips.sort_by(|a, b| b.start.cmp(&a.start).then(a.id.cmp(&b.id)));
        Ok(trips)
    }

    /// Which of these the person said are no trips. Another trip that only
    /// shares a few photos with one isn't meant.
    pub fn not_trips(
        &self,
        conn: &Connection,
        trips: &[Journey],
    ) -> rusqlite::Result<HashSet<String>> {
        let said = self.inner().said.clone();
        let mut of: HashMap<i64, &Journey> = HashMap::new();
        for trip in trips.iter().filter(|_| !said.not_trips.is_empty()) {
            of.extend(trip.photo_ids.iter().map(|id| (*id, trip)));
        }
        let mut out = HashSet::new();
        for not in &said.not_trips {
            out.extend(meant(conn, not, &of)?.map(|t| t.id.clone()));
        }
        Ok(out)
    }

    pub fn not_a_trip(&self, conn: &Connection, trip: &Journey) -> Result<()> {
        let ids = &trip.photo_ids;
        let step = ids.len().div_ceil(KNOWN_BY).max(1);
        let photos = ids
            .iter()
            .step_by(step)
            .map(|id| mark(conn, *id))
            .collect::<Result<_>>()?;
        self.change(|said| {
            said.not_trips.push(Not {
                count: ids.len(),
                photos,
            })
        })
    }

    /// It is a trip after all.
    pub fn a_trip(&self, conn: &Connection, trip: &Journey) -> Result<()> {
        let of: HashMap<i64, &Journey> = trip.photo_ids.iter().map(|id| (*id, trip)).collect();
        let mut keep = Vec::new();
        for not in self.inner().said.not_trips.iter() {
            keep.push(meant(conn, not, &of)?.is_none());
        }
        self.change(|said| {
            let mut keep = keep.into_iter();
            said.not_trips.retain(|_| keep.next().unwrap_or(true));
        })
    }

    /// Two found trips are one. Trips far apart in time never are.
    pub fn join(&self, conn: &Connection, a: &Journey, b: &Journey) -> Result<()> {
        let (a, b) = if a.start <= b.start { (a, b) } else { (b, a) };
        if a.id == b.id || !near(a, b) {
            bail!("Those two can't be one trip");
        }
        let pair = [mark(conn, a.photo_ids[0])?, mark(conn, b.photo_ids[0])?];
        // Where they were split, if that is what this takes back.
        self.change(|said| {
            said.starts.retain(|m| *m != pair[1]);
            said.joined.push(pair);
        })
    }

    /// From this day on it is another trip.
    pub fn split(&self, conn: &Connection, trip: &Journey, day: NaiveDate) -> Result<()> {
        let at = found::taken(conn, trip)?
            .iter()
            .position(|t| t.date() >= day)
            .filter(|at| *at > 0)
            .context("Choose a day after the first one")?;
        let mark = mark(conn, trip.photo_ids[at])?;
        self.change(|said| said.starts.push(mark))
    }
}

impl Inner {
    fn write(&self) -> Result<()> {
        let Some(file) = &self.file else {
            return Ok(());
        };
        crate::paths::write_atomic(file, &serde_json::to_vec(&self.said)?)
            .context("Your answer couldn't be saved")
    }
}

/// Close enough in time to be parts of one trip.
pub fn near(a: &Journey, b: &Journey) -> bool {
    let days = |from: NaiveDateTime, to: NaiveDateTime| (to.date() - from.date()).num_days();
    days(a.end, b.start) <= 14 && days(b.end, a.start) <= 14
}

/// The trip an answer is about: it has at least half of the photos, and isn't
/// one that has grown to more than twice as many.
fn meant<'a>(
    conn: &Connection,
    not: &Not,
    of: &HashMap<i64, &'a Journey>,
) -> rusqlite::Result<Option<&'a Journey>> {
    let mut shared: HashMap<&str, (usize, &Journey)> = HashMap::new();
    for mark in &not.photos {
        if let Some(trip) = find(conn, mark)?.and_then(|id| of.get(&id).copied()) {
            shared.entry(&trip.id).or_insert((0, trip)).0 += 1;
        }
    }
    Ok(shared
        .into_values()
        .max_by_key(|(n, _)| *n)
        .filter(|(n, trip)| {
            n * 2 >= not.photos.len() && trip.photo_ids.len() <= not.count.max(1) * 2
        })
        .map(|(_, trip)| trip))
}

fn mark(conn: &Connection, id: i64) -> Result<Mark> {
    Ok(conn.query_row(
        "SELECT file_path, file_hash FROM photos WHERE id = ?1",
        [id],
        |r| {
            Ok(Mark {
                path: r.get(0)?,
                hash: r.get(1)?,
            })
        },
    )?)
}

fn find(conn: &Connection, mark: &Mark) -> rusqlite::Result<Option<i64>> {
    for (column, value) in [("file_path", &mark.path), ("file_hash", &mark.hash)] {
        let id = conn
            .prepare_cached(&format!(
                "SELECT id FROM main.photos WHERE {column} = ?1 AND is_trashed = FALSE LIMIT 1"
            ))?
            .query_row([value], |r| r.get(0))
            .optional()?;
        if id.is_some() {
            return Ok(id);
        }
    }
    Ok(None)
}
