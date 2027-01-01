//! Which of a trip's photos get a caption: a few a day, where there is
//! something to say. The rest speak for themselves.

use std::collections::{BTreeSet, HashMap, HashSet};

use smriti::services::scenes::Scene;

use super::names::Faces;
use crate::engine::Seen;
use crate::trips::{By, Day, Trip, TripPhoto};

/// The most captions on one day, however many photos it has.
pub const MOST: usize = 3;
/// Photos taken closer together than this mostly show one moment.
const MOMENT_MINUTES: i64 = 10;

/// How many captions a day may have: about one for every three photos.
pub fn most(photos: usize) -> usize {
    photos.div_ceil(3).min(MOST)
}

/// Words that are there and stay: the person's own, and older ones that
/// don't say who wrote them.
pub fn stays(p: &TripPhoto) -> bool {
    !p.caption.is_empty() && !matches!(p.caption_by, Some(By::Local | By::Facts))
}

/// A photo whose caption the person took away. Only asking for that one brings
/// it another.
pub fn bare(p: &TripPhoto) -> bool {
    p.caption.is_empty() && p.caption_by == Some(By::You)
}

/// What is known about a trip's photos without looking at them again.
pub struct Known {
    pub faces: HashMap<i64, Faces>,
    pub seen: HashMap<i64, Seen>,
}

impl Known {
    fn named(&self, p: &TripPhoto) -> BTreeSet<&str> {
        let faces = self.faces.get(&p.photo.id);
        faces.map_or_else(BTreeSet::new, |f| {
            f.named.iter().map(|n| n.name.as_str()).collect()
        })
    }

    fn scene(&self, p: &TripPhoto) -> Option<Scene> {
        Scene::from_key(self.seen.get(&p.photo.id)?.scene.as_deref()?)
    }

    /// How much there is to say about a photo. Nothing: no caption.
    fn worth(&self, p: &TripPhoto, end_of_trip: bool) -> i32 {
        let faces = self.faces.get(&p.photo.id);
        let mut worth = match self.named(p).len() {
            0 => 0,
            n => 30 + 5 * n.min(3) as i32,
        };
        if self.scene(p).is_some_and(Scene::is_occasion) {
            worth += 20;
        }
        if end_of_trip {
            worth += 15;
        }
        if p.photo.favorite {
            worth += 10;
        }
        // Someone is in it, though nobody said who.
        if worth == 0 && faces.is_some_and(|f| f.others_close > 0) {
            worth = 5;
        }
        worth
    }

    /// Whether two photos would get the same caption.
    fn alike(&self, a: &TripPhoto, b: &TripPhoto) -> bool {
        let near = a
            .photo
            .taken
            .zip(b.photo.taken)
            .is_some_and(|(a, b)| (a - b).num_minutes().abs() < MOMENT_MINUTES);
        near && self.named(a) == self.named(b)
    }
}

/// The photos to write for, by number. `first` go before others: those that
/// were chosen in a run that was stopped. With `anew`, captions of Wayleaf's
/// own don't count, because they are written again.
pub fn choose(trip: &Trip, known: &Known, first: &HashSet<i64>, anew: bool) -> HashSet<i64> {
    let ends = [trip.stills().next(), trip.stills().last()].map(|p| p.map(|p| p.photo.id));
    trip.days
        .iter()
        .flat_map(|day| from_day(day, known, first, anew, &ends))
        .collect()
}

fn from_day(
    day: &Day,
    known: &Known,
    first: &HashSet<i64>,
    anew: bool,
    ends: &[Option<i64>],
) -> Vec<i64> {
    // One that was being written again when it was stopped isn't done yet.
    let begun = |p: &TripPhoto| first.contains(&p.photo.id);
    let written = |p: &TripPhoto| stays(p) || (!anew && !p.caption.is_empty() && !begun(p));
    let mut told: Vec<&TripPhoto> = day.photos.iter().filter(|p| written(p)).collect();
    let mut chosen = Vec::new();
    while told.len() < most(day.photos.len()) {
        let next = day
            .photos
            .iter()
            .enumerate()
            .filter(|(_, p)| {
                !p.missing
                    && !p.is_video()
                    && !bare(p)
                    && !written(p)
                    && !chosen.contains(&p.photo.id)
            })
            .filter(|(_, p)| !told.iter().any(|t| known.alike(t, p)))
            .map(|(i, p)| {
                let mut worth = known.worth(p, ends.contains(&Some(p.photo.id)));
                if worth > 0 {
                    // Someone else is more news than the same people again.
                    let again = |t: &&TripPhoto| known.named(t) == known.named(p);
                    worth -= 8 * told.iter().filter(|t| again(t)).count() as i32;
                    if known.scene(p).is_some()
                        && told.iter().any(|t| known.scene(t) == known.scene(p))
                    {
                        worth -= 6;
                    }
                }
                if first.contains(&p.photo.id) {
                    worth += 1000;
                }
                (worth, std::cmp::Reverse(i), p)
            })
            .filter(|(worth, _, _)| *worth > 0)
            .max_by_key(|(worth, i, _)| (*worth, *i));
        let Some((_, _, p)) = next else { break };
        told.push(p);
        chosen.push(p.photo.id);
    }
    chosen
}
