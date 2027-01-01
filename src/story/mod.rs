//! The story engine: from a found trip to a told one.

mod clips;
pub mod layout;
pub mod shape;
pub mod style;
pub mod words;

use std::collections::{HashMap, HashSet};
use std::path::Path;

use anyhow::{bail, Result};
use chrono::{NaiveDate, Utc};
use smriti::services::{album_suggestions, collage_picks};

use crate::engine::{Library, Photo};
use crate::geo;
use crate::gpx::{self, DayTrack, Gpx};
use crate::trips::{Day, MapDetail, Style, Trip, TripPhoto};
use style::DayFacts;

/// The longest trip that can be made: a year.
const MAX_DAYS: i64 = 366;
/// About this many photos in a whole trip.
const MAX_PHOTOS: usize = 72;

/// What to make a trip from.
pub enum From {
    /// A trip found in the photos.
    Found(String),
    /// Everything between two days.
    Dates(NaiveDate, NaiveDate),
    /// A blank trip with only a name; days follow once photos are added.
    Named(String),
}

fn days_of(start: NaiveDate, end: NaiveDate) -> Result<Vec<NaiveDate>> {
    if end < start {
        bail!("The last day is before the first one");
    }
    if (end - start).num_days() >= MAX_DAYS {
        bail!("A trip can be a year long at most");
    }
    Ok(start.iter_days().take_while(|d| *d <= end).collect())
}

/// Make a trip, with its photos chosen and its story begun. Not saved yet.
pub fn make(library: &Library, from: From) -> Result<Trip> {
    if let From::Named(title) = from {
        let title: String = title.trim().chars().take(120).collect();
        if title.is_empty() {
            bail!("Give your trip a name");
        }
        let today = chrono::Local::now().date_naive();
        return Ok(Trip {
            folder: Some(library.folder()),
            id: String::new(),
            rev: 0,
            made: Utc::now(),
            title,
            subtitle: String::new(),
            intro: String::new(),
            start: today,
            end: today,
            journey: None,
            style: None,
            shape: None,
            fits: Style::Classic,
            fits_because: String::new(),
            cover: None,
            days: Vec::new(),
            tickets: Vec::new(),
            tracks: Vec::new(),
            map: MapDetail::Exact,
            searchable: false,
            built: None,
            wrote: Default::default(),
        });
    }
    let (photos, journey, start, end) = match from {
        From::Found(id) => {
            let Some(journey) = library.journey(&id) else {
                bail!("That trip isn't in your photos any more. Look for new photos and try again");
            };
            let photos = library.photos(&journey.photo_ids)?;
            (photos, Some(id), journey.start.date(), journey.end.date())
        }
        From::Dates(start, end) => {
            days_of(start, end)?;
            (
                away(library, library.photos_between(start, end)?),
                None,
                start,
                end,
            )
        }
        From::Named(_) => unreachable!(),
    };
    let mut trip = Trip {
        folder: Some(library.folder()),
        id: String::new(),
        rev: 0,
        made: Utc::now(),
        title: String::new(),
        subtitle: String::new(),
        intro: String::new(),
        start,
        end,
        journey,
        style: None,
        shape: None,
        fits: Style::Classic,
        fits_because: String::new(),
        cover: None,
        days: days_of(start, end)?
            .into_iter()
            .map(|date| Day {
                date,
                title: String::new(),
                text: String::new(),
                yours: false,
                photos: Vec::new(),
            })
            .collect(),
        tickets: Vec::new(),
        tracks: Vec::new(),
        map: MapDetail::Exact,
        searchable: false,
        built: None,
        wrote: Default::default(),
    };
    let every: Vec<NaiveDate> = trip.days.iter().map(|d| d.date).collect();
    choose(library, &mut trip, &photos, &every)?;
    tell(library, &mut trip, &[])?;
    Ok(trip)
}

/// Without the photos taken at home on the way out or back, unless home is
/// what it's about.
fn away(library: &Library, photos: Vec<Photo>) -> Vec<Photo> {
    let home = library.home().map(|h| (h.2, h.3));
    let Some(home) = home else { return photos };
    let at_home = |p: &Photo| p.lat.zip(p.lon).is_some_and(|at| geo::km(at, home) < 15.0);
    if photos.iter().filter(|p| at_home(p)).count() * 2 > photos.len() {
        return photos;
    }
    photos.into_iter().filter(|p| !at_home(p)).collect()
}

/// Every photo the trip could show.
pub fn material(library: &Library, trip: &Trip) -> Result<Vec<Photo>> {
    let all = library.photos_between(trip.start, trip.end)?;
    let Some(journey) = trip.journey.as_deref().and_then(|id| library.journey(id)) else {
        return Ok(away(library, all));
    };
    let all = if journey.origin.is_some() {
        away(library, all)
    } else {
        all
    };
    // On the days the found trip covers, only its own photos.
    let own: HashSet<i64> = journey.photo_ids.iter().copied().collect();
    let (first, last) = (journey.start.date(), journey.end.date());
    Ok(all
        .into_iter()
        .filter(|p| {
            own.contains(&p.id) || p.taken.is_some_and(|t| t.date() < first || t.date() > last)
        })
        .collect())
}

/// Pick the best photos for some of the trip's days, replacing what they had.
pub fn choose(
    library: &Library,
    trip: &mut Trip,
    photos: &[Photo],
    days: &[NaiveDate],
) -> Result<()> {
    let ids: Vec<i64> = photos.iter().map(|p| p.id).collect();
    let clutter = library.clutter(&ids);
    let mut by_day: HashMap<NaiveDate, Vec<&Photo>> = HashMap::new();
    for photo in photos.iter().filter(|p| !clutter.contains(&p.id)) {
        if let Some(taken) = photo.taken {
            by_day.entry(taken.date()).or_default().push(photo);
        }
    }
    // More from a full day than from a quiet one, but not in proportion: a
    // day with 300 photos isn't 30 times the day with ten.
    let want = |n: usize| ((n as f64).sqrt() * 1.7).round().clamp(1.0, 12.0);
    let wanted: f64 = by_day.values().map(|p| want(p.len())).sum();
    let scale = (MAX_PHOTOS as f64 / wanted.max(1.0)).min(1.0);
    let conn = library.conn();
    for day in trip.days.iter_mut().filter(|d| days.contains(&d.date)) {
        let Some(taken) = by_day.get(&day.date) else {
            day.photos.clear();
            continue;
        };
        let most = (want(taken.len()) * scale).round().max(1.0) as usize;
        let ids: Vec<i64> = taken.iter().map(|p| p.id).collect();
        let picked: HashSet<i64> = collage_picks::curate(&conn, &ids, most, true)?
            .into_iter()
            .map(|c| c.id)
            .collect();
        day.photos = taken
            .iter()
            .filter(|p| picked.contains(&p.id))
            .map(|p| TripPhoto::new((*p).clone()))
            .collect();
    }
    drop(conn);
    clips::pick(library, trip, photos, days)?;
    if trip.cover.is_none_or(|id| trip.photo(id).is_none()) {
        trip.cover = cover(library, trip);
    }
    Ok(())
}

/// A cover for a trip that was only found so far: Smriti's pick, unless
/// that is a plate of food. Looked at once, then remembered.
pub fn found_cover(
    library: &Library,
    journey: &str,
    ids: &[i64],
    pick: Option<i64>,
) -> Option<i64> {
    use std::collections::HashMap;
    use std::sync::Mutex;
    type Known = HashMap<(String, usize, bool), Option<i64>>;
    static KNOWN: Mutex<Option<Known>> = Mutex::new(None);

    let seen = library.seen(ids);
    let key = (journey.to_string(), ids.len(), seen.is_empty());
    let mut known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(cover) = known.get_or_insert_default().get(&key) {
        return *cover;
    }
    let good = |id: i64| match seen.get(&id).and_then(|s| s.scene.as_deref()) {
        Some(scene) => scene != "feast",
        None => library
            .photos(&[id])
            .ok()
            .and_then(|p| has_sky(library, p.first()?))
            .unwrap_or(false),
    };
    let cover = match pick {
        Some(id) if good(id) => Some(id),
        _ => {
            let mut scored =
                collage_picks::curate(&library.conn(), ids, 0, true).unwrap_or_default();
            scored.sort_by(|a, b| b.score.total_cmp(&a.score));
            scored
                .iter()
                .take(10)
                .map(|c| c.id)
                .find(|id| good(*id))
                .or(pick)
        }
    };
    known.get_or_insert_default().insert(key, cover);
    cover
}

/// A photo to open with: a good one, and wide, since it fills the screen.
fn cover(library: &Library, trip: &Trip) -> Option<i64> {
    let ids: Vec<i64> = trip.stills().map(|p| p.photo.id).collect();
    let seen = library.seen(&ids);
    // A plate of food is a fine photo and a poor cover.
    let view = |id: &i64| {
        !seen
            .get(id)
            .and_then(|s| s.scene.as_deref())
            .is_some_and(|s| s == "feast")
    };
    let wide: Vec<i64> = trip
        .stills()
        .filter(|p| p.aspect() > 1.2)
        .map(|p| p.photo.id)
        .filter(view)
        .collect();
    let pool = if wide.is_empty() { &ids } else { &wide };
    let conn = library.conn();
    let mut scored = collage_picks::curate(&conn, pool, 0, true).unwrap_or_default();
    scored.sort_by(|a, b| b.score.total_cmp(&a.score));
    let best = scored
        .first()
        .map(|c| c.id)
        .or_else(|| album_suggestions::pick_cover(&conn, pool));
    drop(conn);
    if !seen.is_empty() {
        return best;
    }
    // No model has looked: among the best few, take one with a sky.
    scored
        .iter()
        .take(10)
        .map(|c| c.id)
        .find(|id| {
            trip.photo(*id)
                .is_some_and(|p| has_sky(library, &p.photo).unwrap_or(false))
        })
        .or(best)
}

/// Whether the top of a photo looks like sky: brighter and smoother than the
/// rest, and not the brown of a table.
fn has_sky(library: &Library, photo: &Photo) -> Option<bool> {
    let small = library
        .thumb(photo, smriti::services::thumbnail::ThumbnailSize::Medium)
        .ok()?;
    let image = image::open(small).ok()?.thumbnail_exact(24, 24).to_rgb8();
    let part = |rows: std::ops::Range<u32>| {
        let light = |p: &image::Rgb<u8>| p.0.iter().map(|v| *v as f64).sum::<f64>() / 3.0;
        let all: Vec<_> = rows
            .flat_map(|y| (0..24).map(move |x| (x, y)))
            .map(|(x, y)| *image.get_pixel(x, y))
            .collect();
        let n = all.len() as f64;
        let mean = all.iter().map(light).sum::<f64>() / n;
        let rough = (all.iter().map(|p| (light(p) - mean).powi(2)).sum::<f64>() / n).sqrt();
        let blue = all
            .iter()
            .map(|p| p.0[2] as f64 - p.0[0] as f64)
            .sum::<f64>()
            / n;
        (mean, rough, blue)
    };
    let (sky, rough, blue) = part(0..5);
    let (ground, _, _) = part(14..24);
    Some(sky > 95.0 && sky > ground * 1.05 && rough < 34.0 && blue > -12.0)
}

/// The trip's recorded tracks, from its folder.
pub fn read_tracks(folder: &Path, trip: &Trip) -> Vec<Gpx> {
    trip.tracks
        .iter()
        .filter_map(|t| {
            let file = folder.join("tracks").join(&t.file);
            std::fs::read(&file)
                .map_err(anyhow::Error::from)
                .and_then(|b| gpx::read(&b))
                .map_err(|e| tracing::warn!("{}: {e:#}", file.display()))
                .ok()
        })
        .collect()
}

pub fn day_tracks(trip: &Trip, tracks: &[Gpx], photos: &[Photo]) -> Vec<DayTrack> {
    let days: Vec<NaiveDate> = trip.days.iter().map(|d| d.date).collect();
    let seen: Vec<_> = photos
        .iter()
        .filter_map(|p| Some((p.taken?, p.lat?, p.lon?)))
        .collect();
    gpx::by_day(tracks, &days, &seen)
}

/// What is known about each day.
pub fn facts(
    library: &Library,
    trip: &Trip,
    photos: &[Photo],
    tracks: &[DayTrack],
) -> Vec<DayFacts> {
    let mut ids: Vec<i64> = photos.iter().map(|p| p.id).collect();
    for p in trip.photos() {
        ids.push(p.photo.id);
    }
    ids.sort_unstable();
    ids.dedup();
    let seen = library.seen(&ids);
    trip.days
        .iter()
        .map(|day| {
            let mut out = DayFacts {
                date: day.date,
                effort: tracks
                    .iter()
                    .find(|t| t.date == day.date && !t.parts.is_empty())
                    .map(|t| t.effort),
                ..Default::default()
            };
            let mut stays: Vec<(String, usize)> = Vec::new();
            let mut counted_ids: HashSet<i64> = HashSet::new();
            let mut add = |photo: &Photo| {
                if !counted_ids.insert(photo.id) {
                    return;
                }
                out.photos += 1;
                if let Some(at) = photo.lat.zip(photo.lon) {
                    out.at.push(at);
                    if geo::km_to_coast(at.0, at.1, 1.2).is_some() {
                        out.by_sea += 1;
                    }
                }
                if let Some(city) = &photo.city {
                    match stays.last_mut() {
                        Some((last, n)) if last == city => *n += 1,
                        _ => stays.push((city.clone(), 1)),
                    }
                }
                if let Some(seen) = seen.get(&photo.id) {
                    if let Some(scene) = &seen.scene {
                        *out.scenes.entry(scene.clone()).or_default() += 1;
                    }
                    for thing in &seen.things {
                        *out.things.entry(thing.clone()).or_default() += 1;
                    }
                }
            };
            for photo in photos
                .iter()
                .filter(|p| p.taken.is_some_and(|t| t.date() == day.date))
            {
                add(photo);
            }
            for chosen in &day.photos {
                add(&chosen.photo);
            }
            for (city, _) in stays {
                if !out.places.contains(&city) {
                    out.places.push(city);
                }
            }
            out
        })
        .collect()
}

fn counted<'a>(names: impl Iterator<Item = &'a str>) -> Vec<(String, usize)> {
    let mut out: Vec<(String, usize)> = Vec::new();
    for name in names {
        match out.iter_mut().find(|(n, _)| n == name) {
            Some((_, n)) => *n += 1,
            None => out.push((name.to_string(), 1)),
        }
    }
    out.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    out
}

/// See what kind of trip it is, and write the words nobody wrote yet.
pub fn tell(library: &Library, trip: &mut Trip, tracks: &[Gpx]) -> Result<()> {
    let photos = material(library, trip)?;
    let tracked = day_tracks(trip, tracks, &photos);
    let days = facts(library, trip, &photos, &tracked);
    (trip.fits, trip.fits_because) = style::detect(&days);
    let (title, subtitle) = words_for(library, trip, &photos, &days);
    // Words nobody touched follow the trip: "Shlomi" becomes "Shlomi to
    // Migdal" once a track shows it was a walk.
    if trip.title == trip.wrote.0 {
        trip.title.clone_from(&title);
    }
    if trip.subtitle == trip.wrote.1 {
        trip.subtitle.clone_from(&subtitle);
    }
    trip.wrote = (title, subtitle);
    let style = trip.told_as();
    for (day, facts) in trip.days.iter_mut().zip(&days) {
        if !day.yours {
            day.title = words::day_title(style, facts);
            day.text = words::day_text(style, facts);
        }
    }
    Ok(())
}

/// Write those words again after places got other names. The trip stays the
/// kind it was: what its photos show may not be known yet.
pub fn retell(library: &Library, trip: &mut Trip, tracks: &[Gpx]) -> Result<()> {
    let (style, fits, because) = (trip.style, trip.fits, trip.fits_because.clone());
    trip.style = Some(trip.told_as());
    let told = tell(library, trip, tracks);
    (trip.style, trip.fits, trip.fits_because) = (style, fits, because);
    told
}

fn words_for(
    library: &Library,
    trip: &Trip,
    photos: &[Photo],
    days: &[DayFacts],
) -> (String, String) {
    let places = counted(photos.iter().filter_map(|p| p.city.as_deref()));
    let countries = counted(photos.iter().filter_map(|p| p.country.as_deref()));
    let home = library.home().map(|h| h.1);
    let style = trip.told_as();
    let country = match countries.as_slice() {
        [(one, _)] => Some(one.as_str()),
        _ => None,
    };
    let title = words::title(style, days, &places, &countries, home.as_deref());
    // "Greece: five days in Greece" says it twice.
    let country = country.filter(|c| *c != title);
    let subtitle = if days.is_empty() {
        String::new()
    } else {
        words::subtitle(style, trip.start, trip.end, days, country)
    };
    (title, subtitle)
}

/// What a found trip is called before it is made: where it went, as many towns
/// as that takes.
pub fn found_title(library: &Library, ids: &[i64], home: Option<&str>) -> Option<String> {
    let photos = library.photos(ids).ok()?;
    let mut days: Vec<DayFacts> = Vec::new();
    for photo in &photos {
        let (Some(taken), Some(city)) = (photo.taken, &photo.city) else {
            continue;
        };
        if days.last().is_none_or(|d| d.date != taken.date()) {
            days.push(DayFacts {
                date: taken.date(),
                ..Default::default()
            });
        }
        days.last_mut()?.places.push(city.clone());
    }
    let places = counted(photos.iter().filter_map(|p| p.city.as_deref()));
    let countries = counted(photos.iter().filter_map(|p| p.country.as_deref()));
    (!places.is_empty()).then(|| words::title(Style::Classic, &days, &places, &countries, home))
}

/// Move the trip's first or last day. Days that fall off lose their place;
/// new ones get photos of their own.
pub fn change_dates(
    library: &Library,
    trip: &mut Trip,
    start: NaiveDate,
    end: NaiveDate,
    tracks: &[Gpx],
) -> Result<()> {
    let dates = days_of(start, end)?;
    let mut had: HashMap<NaiveDate, Day> = trip.days.drain(..).map(|d| (d.date, d)).collect();
    let mut new = Vec::new();
    trip.start = start;
    trip.end = end;
    trip.days = dates
        .into_iter()
        .map(|date| {
            had.remove(&date).unwrap_or_else(|| {
                new.push(date);
                Day {
                    date,
                    title: String::new(),
                    text: String::new(),
                    yours: false,
                    photos: Vec::new(),
                }
            })
        })
        .collect();
    let photos = material(library, trip)?;
    choose(library, trip, &photos, &new)?;
    tell(library, trip, tracks)
}

/// Add photos to a trip, creating days from each photo's date (or the chosen
/// day when a photo has no date) and updating the trip's span and cover.
pub fn attach_photos(
    library: &Library,
    trip: &mut Trip,
    items: &[(Photo, Option<NaiveDate>)],
    tracks: &[Gpx],
) -> Result<usize> {
    let mut existing: HashSet<i64> = trip.photos().map(|p| p.photo.id).collect();
    let mut added = 0usize;
    let mut by_date: HashMap<NaiveDate, Day> = trip.days.drain(..).map(|d| (d.date, d)).collect();

    // Default fallback if an undated photo has no explicit day: first existing
    // day, or earliest dated photo in this batch, or trip.start.
    let batch_earliest = items
        .iter()
        .filter_map(|(p, explicit)| p.taken.map(|t| t.date()).or(*explicit))
        .min();
    let fallback_day = by_date
        .keys()
        .copied()
        .min()
        .or(batch_earliest)
        .unwrap_or(trip.start);

    for (photo, explicit_day) in items {
        if !existing.insert(photo.id) {
            continue;
        }
        let target = (*explicit_day)
            .or_else(|| photo.taken.map(|t| t.date()))
            .unwrap_or(fallback_day);
        let day = by_date.entry(target).or_insert_with(|| Day {
            date: target,
            title: String::new(),
            text: String::new(),
            yours: false,
            photos: Vec::new(),
        });
        let pos = day
            .photos
            .iter()
            .position(|p| p.photo.taken > photo.taken)
            .unwrap_or(day.photos.len());
        day.photos.insert(pos, TripPhoto::new(photo.clone()));
        added += 1;
    }

    let mut days: Vec<Day> = by_date.into_values().collect();
    days.sort_by_key(|d| d.date);
    if let (Some(first), Some(last)) = (days.first(), days.last()) {
        trip.start = first.date;
        trip.end = last.date;
    }
    trip.days = days;
    if trip.cover.is_none_or(|id| trip.photo(id).is_none()) {
        trip.cover = cover(library, trip);
    }
    if !trip.days.is_empty() {
        tell(library, trip, tracks)?;
    }
    Ok(added)
}

/// A day's collage.
pub fn collage(day: &Day, style: Style) -> Vec<layout::Row> {
    let aspects: Vec<f64> = day.photos.iter().map(TripPhoto::aspect).collect();
    let sizes: Vec<_> = day.photos.iter().map(|p| p.size).collect();
    layout::collage(&aspects, &sizes, style)
}
