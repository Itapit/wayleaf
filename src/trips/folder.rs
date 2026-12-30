//! Which photo folder a trip belongs to.
//!
//! All trips are kept beside the app, whichever photo folder is open. A folder
//! is known by a name of its own, kept in its index, and not by its path: the
//! drive gets another letter on another computer.

use std::collections::BTreeMap;

use anyhow::Result;
use serde::{Deserialize, Serialize};

use super::Trip;
use crate::app::App;
use crate::engine::Library;

/// In `library_meta`. Start fresh takes it along to the new index.
pub const FOLDER_KEY: &str = "wayleaf.folder";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhotoFolder {
    pub id: String,
    /// Where it was last, to tell the person. Never on the site.
    #[serde(default)]
    pub path: String,
}

/// A photo folder that isn't open, and how many trips it has.
#[derive(Debug, Serialize)]
pub struct Elsewhere {
    pub path: String,
    pub trips: usize,
}

impl Library {
    pub fn folder(&self) -> PhotoFolder {
        PhotoFolder {
            id: self.get_meta(FOLDER_KEY).unwrap_or_else(|| self.id.clone()),
            path: self.root.display().to_string(),
        }
    }

    /// Whether most of a trip's photos are here, in the very same place. Only a
    /// copy of a photo elsewhere in the folder says nothing: a holiday can be in
    /// a folder of its own and in the family's.
    fn holds(&self, trip: &Trip) -> Result<bool> {
        let conn = self.conn();
        let mut there = conn.prepare(
            "SELECT EXISTS(SELECT 1 FROM photos
             WHERE file_path = ?1 AND file_hash = ?2 AND is_trashed = FALSE)",
        )?;
        let (mut all, mut here) = (0, 0);
        for p in trip.photos() {
            all += 1;
            if there.query_row([&p.photo.path, &p.photo.hash], |r| r.get::<_, bool>(0))? {
                here += 1;
            }
        }
        Ok(here * 2 > all)
    }
}

/// A trip made before folders were noted is shown until its folder is known,
/// so that none is ever lost from sight.
fn belongs(trip: &Trip, open: &PhotoFolder) -> bool {
    trip.folder.as_ref().is_none_or(|f| f.id == open.id)
}

impl App {
    /// The trips of the photo folder that is open, newest first.
    pub fn own_trips(&self) -> Vec<Trip> {
        match self.library() {
            Some(library) => self.trips_in(&library),
            None => self.trips.all(),
        }
    }

    pub fn trips_in(&self, library: &Library) -> Vec<Trip> {
        let open = library.folder();
        let mut trips = self.trips.all();
        trips.retain(|t| belongs(t, &open));
        trips
    }

    /// Where the trips are that aren't shown now.
    pub fn trips_elsewhere(&self) -> Vec<Elsewhere> {
        let Some(open) = self.library().map(|l| l.folder()) else {
            return Vec::new();
        };
        let mut folders: BTreeMap<String, Elsewhere> = BTreeMap::new();
        for folder in self.trips.all().into_iter().filter_map(|t| t.folder) {
            if folder.id != open.id {
                let there = folders.entry(folder.id).or_insert(Elsewhere {
                    path: folder.path,
                    trips: 0,
                });
                there.trips += 1;
            }
        }
        folders.into_values().collect()
    }

    /// Whether a trip's photos are in another folder than the one open.
    pub fn is_elsewhere(&self, trip: &Trip) -> bool {
        self.library().is_some_and(|l| !belongs(trip, &l.folder()))
    }

    /// Note the open folder in the trips that turn out to be from it: those
    /// made before folders were noted, and those of an index that was lost.
    pub fn claim_trips(&self, library: &Library) {
        let open = library.folder();
        for trip in self.trips.all() {
            if trip.folder.as_ref() == Some(&open) {
                continue;
            }
            // The same folder at another address, or one that has to show it.
            let own = trip.folder.as_ref().is_some_and(|f| f.id == open.id)
                || library.holds(&trip).unwrap_or_else(|e| {
                    tracing::warn!("trip {}: {e:#}", trip.id);
                    false
                });
            if !own {
                continue;
            }
            if let Err(e) = self.trips.note(&trip.id, |t| t.folder = Some(open.clone())) {
                tracing::warn!("the folder of trip {}: {e:#}", trip.id);
            }
        }
    }
}
