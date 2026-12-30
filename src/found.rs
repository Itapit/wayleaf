//! The trips in the photos.
//!
//! Smriti reads all photos as one traveller's day after day. In a family's
//! folder that ends one person's trip at another's photo of home, and mixes two
//! trips that happened at once. So Wayleaf follows each camera on its own, then
//! puts together the ones that were in the same place. Smriti still draws and
//! names what is found here.
//!
//! - Home is where the photos keep coming back to, as in Smriti, so it moves
//!   when the family does.
//! - A trip ends at a camera's photo back home, or at two empty days in a row.
//! - A photo without a place belongs only when its camera was on the trip that
//!   very day.

use std::collections::{BTreeSet, HashMap};

use chrono::{Datelike, NaiveDateTime};
use rusqlite::Connection;
use smriti::services::journeys::{Journey, JourneyKind};

use crate::geo;

type At = (f64, f64);

/// Photos this close to where a place is centred are of that place.
const PLACE_KM: f64 = 25.0;
/// Within this of home nobody is away: a city and what is around it.
const HOME_KM: f64 = 40.0;
/// The same in Israel, where half an hour's drive is a day out.
const HOME_KM_ISRAEL: f64 = 30.0;
/// Weeks around a day to look at when deciding where home was then.
const HOME_WEEKS: i64 = 17;
/// The same for a time with few photos.
const HOME_WEEKS_SPARSE: i64 = 52;

/// Days from one photo to the next that keep a trip going: one empty day.
const STEP_DAYS: i64 = 2;
/// Two cameras this close on one day are on the same trip...
const TOGETHER_KM: f64 = 50.0;
/// ...and, this far from home, on days after each other too: nobody slept at
/// home in between.
const OVERNIGHT_KM: f64 = 80.0;

/// A day this far out is a trip, with a few photos to show for it.
const FAR_KM: f64 = 80.0;
const FEW_PHOTOS: usize = 5;
/// Nearer than that it takes more photos.
const ENOUGH_PHOTOS: usize = 10;

/// Days in one place (across at least three weeks) that look like a short
/// stay at home rather than a holiday, when the folder has no longer home.
const SHORT_HOME_DAYS: i64 = 18;
/// Maximum quiet stretch in days within one continuous stay at home.
const SHORT_HOME_GAP_DAYS: i64 = 10;

struct Shot {
    id: i64,
    taken: NaiveDateTime,
    at: Option<At>,
    /// The kind of camera, when the photo says.
    camera: Option<String>,
}

impl Shot {
    fn day(&self) -> i64 {
        i64::from(self.taken.date().num_days_from_ce())
    }
}

/// Every photo and video with a date to believe, in time order.
fn shots(conn: &Connection) -> rusqlite::Result<Vec<Shot>> {
    let mut out = read(conn, "TRUE", &[])?;
    out.sort_by_key(|s| (s.taken, s.id));
    Ok(out)
}

fn read(conn: &Connection, which: &str, ids: &[i64]) -> rusqlite::Result<Vec<Shot>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT id, strftime('%Y-%m-%dT%H:%M:%S', date_taken), gps_latitude, gps_longitude,
                LOWER(TRIM(COALESCE(camera_make, '')) || ' ' || TRIM(COALESCE(camera_model, '')))
         FROM photos WHERE is_trashed = FALSE AND date_taken IS NOT NULL AND {which}"
    ))?;
    let rows = stmt.query_map(rusqlite::params_from_iter(ids), |r| {
        let taken: Option<String> = r.get(1)?;
        let place: (Option<f64>, Option<f64>) = (r.get(2)?, r.get(3)?);
        let camera: String = r.get(4)?;
        let id = r.get(0)?;
        let taken = taken.and_then(|t| t.parse::<NaiveDateTime>().ok());
        Ok(taken.map(|taken| Shot {
            id,
            taken,
            at: place.0.zip(place.1).filter(|at| real(*at)),
            camera: Some(camera.trim().to_string()).filter(|c| !c.is_empty()),
        }))
    })?;
    Ok(rows
        .collect::<rusqlite::Result<Vec<_>>>()?
        .into_iter()
        .flatten()
        .collect())
}

/// Not the zeros some cameras write when they don't know.
fn real((lat, lon): At) -> bool {
    lat.abs() <= 90.0 && lon.abs() <= 180.0 && (lat.abs() > 1e-3 || lon.abs() > 1e-3)
}

/// Roughly: the edges only decide between 30 and 40 km.
fn in_israel((lat, lon): At) -> bool {
    (29.4..=33.4).contains(&lat) && (34.2..=35.9).contains(&lon)
}

fn cell((lat, lon): At) -> (i64, i64) {
    ((lat * 4.0).floor() as i64, (lon * 4.0).floor() as i64)
}

/// Where home was, day by day. A place is home while the photos keep coming
/// back to it: five weeks with photos within a few months, on more than one
/// visit or in one stay of ten weeks. The rule and its numbers are Smriti's,
/// which keeps them to itself.
struct Homes {
    /// Each place and the weeks it has photos from.
    places: Vec<(At, BTreeSet<i64>)>,
    by_week: HashMap<i64, Vec<At>>,
    /// Fixed homes found from a short stay when the folder has no longer home.
    fixed: Vec<At>,
}

impl Homes {
    fn of(shots: &[Shot]) -> Self {
        let mut cells: HashMap<(i64, i64), (f64, At, BTreeSet<i64>)> = HashMap::new();
        for s in shots {
            let Some(at) = s.at else { continue };
            let c = cells.entry(cell(at)).or_default();
            c.0 += 1.0;
            c.1 .0 += at.0;
            c.1 .1 += at.1;
            c.2.insert(s.day().div_euclid(7));
        }
        let mut cells: Vec<_> = cells.into_iter().collect();
        // The busiest first: it is the middle of its place.
        cells.sort_by(|a, b| b.1 .0.total_cmp(&a.1 .0).then(a.0.cmp(&b.0)));
        let mut places: Vec<(At, BTreeSet<i64>)> = Vec::new();
        for (_, (n, sum, weeks)) in cells {
            let middle = (sum.0 / n, sum.1 / n);
            let nearest = places
                .iter_mut()
                // Cheap, before the exact distance.
                .filter(|(at, _)| (at.0 - middle.0).abs() < 0.3)
                .map(|p| (geo::km(p.0, middle), p))
                .filter(|(km, _)| *km <= PLACE_KM)
                .min_by(|a, b| a.0.total_cmp(&b.0));
            match nearest {
                Some((_, place)) => place.1.extend(weeks),
                None => places.push((middle, weeks)),
            }
        }
        places.retain(|(_, weeks)| weeks.len() >= 3);
        Self {
            places,
            by_week: HashMap::new(),
            fixed: Vec::new(),
        }
    }

    fn fixed(places: Vec<At>) -> Self {
        Self {
            places: Vec::new(),
            by_week: HashMap::new(),
            fixed: places,
        }
    }

    fn has_any(&mut self, shots: &[Shot]) -> bool {
        shots
            .iter()
            .any(|s| s.at.is_some() && !self.on(s.day()).is_empty())
    }

    fn on(&mut self, day: i64) -> &[At] {
        if !self.fixed.is_empty() {
            return &self.fixed;
        }
        let week = day.div_euclid(7);
        let places = &self.places;
        self.by_week.entry(week).or_insert_with(|| {
            let around = |weeks: &BTreeSet<i64>, span: i64| -> Vec<i64> {
                weeks.range(week - span..=week + span).copied().collect()
            };
            let homes: Vec<At> = places
                .iter()
                .filter(|(_, weeks)| lived_in(&around(weeks, HOME_WEEKS), 5))
                .map(|(at, _)| *at)
                .collect();
            if !homes.is_empty() {
                return homes;
            }
            // Few photos around then: the place of most weeks that year.
            places
                .iter()
                .map(|(at, weeks)| (at, around(weeks, HOME_WEEKS_SPARSE)))
                .filter(|(_, weeks)| lived_in(weeks, 3))
                .max_by_key(|(_, weeks)| weeks.len())
                .map(|(at, _)| *at)
                .into_iter()
                .collect()
        })
    }

    fn nearest(&mut self, day: i64, at: At) -> Option<(At, f64)> {
        self.on(day)
            .iter()
            .map(|home| (*home, geo::km(*home, at)))
            .min_by(|a, b| a.1.total_cmp(&b.1))
    }
}

/// Clustered places with the exact calendar days that have photos there.
fn places_by_day(shots: &[Shot]) -> Vec<(At, BTreeSet<i64>)> {
    let mut cells: HashMap<(i64, i64), (f64, At, BTreeSet<i64>)> = HashMap::new();
    for s in shots {
        let Some(at) = s.at else { continue };
        let c = cells.entry(cell(at)).or_default();
        c.0 += 1.0;
        c.1 .0 += at.0;
        c.1 .1 += at.1;
        c.2.insert(s.day());
    }
    let mut cells: Vec<_> = cells.into_iter().collect();
    cells.sort_by(|a, b| b.1 .0.total_cmp(&a.1 .0).then(a.0.cmp(&b.0)));
    let mut places: Vec<(At, BTreeSet<i64>)> = Vec::new();
    for (_, (n, sum, days)) in cells {
        let middle = (sum.0 / n, sum.1 / n);
        let nearest = places
            .iter_mut()
            .filter(|(at, _)| (at.0 - middle.0).abs() < 0.3)
            .map(|p| (geo::km(p.0, middle), p))
            .filter(|(km, _)| *km <= PLACE_KM)
            .min_by(|a, b| a.0.total_cmp(&b.0));
        match nearest {
            Some((_, place)) => place.1.extend(days),
            None => places.push((middle, days)),
        }
    }
    places
}

/// Whether photos in one place look like a short stay at home rather than a holiday.
fn stayed_at_home(days: &BTreeSet<i64>) -> bool {
    let days: Vec<i64> = days.iter().copied().collect();
    if days.is_empty() {
        return false;
    }
    for run in days.chunk_by(|a, b| b - a <= SHORT_HOME_GAP_DAYS) {
        let first = run[0];
        let span = run[run.len() - 1] - first + 1;
        let weeks: BTreeSet<i64> = run.iter().map(|d| (d - first) / 7).collect();
        let visits = run.chunk_by(|a, b| b - a <= STEP_DAYS).count();
        if weeks.len() >= 3 && (span >= SHORT_HOME_DAYS || visits >= 3) {
            return true;
        }
    }
    // Three or more separate visits to the same place within a season (~17 weeks).
    for season in days.chunk_by(|a, b| b - a <= HOME_WEEKS * 7) {
        let first = season[0];
        let weeks: BTreeSet<i64> = season.iter().map(|d| (d - first) / 7).collect();
        let visits = season.chunk_by(|a, b| b - a <= STEP_DAYS).count();
        if visits >= 3 && weeks.len() >= 3 {
            return true;
        }
    }
    false
}

fn short_stay_homes(shots: &[Shot]) -> Option<Homes> {
    let places: Vec<At> = places_by_day(shots)
        .into_iter()
        .filter(|(_, days)| stayed_at_home(days))
        .map(|(at, _)| at)
        .collect();
    (!places.is_empty()).then(|| Homes::fixed(places))
}

/// When a folder has no home, group close days across all cameras and unlocated photos.
///
/// Without a single place, a holiday and a birthday at home look the same. So
/// those count only in a folder that holds nearly nothing else: one stretch of
/// photos, or stretches of several days each. A folder of years is neither.
fn find_without_home(shots: &[Shot]) -> Vec<Journey> {
    let all: Vec<&Shot> = shots.iter().collect();
    let stretches: Vec<&[&Shot]> = all
        .chunk_by(|a, b| b.day() - a.day() <= STEP_DAYS)
        .filter(|own| own.len() >= FEW_PHOTOS)
        .collect();
    let nearly_all = |photos: usize| photos * 5 >= shots.len() * 4;
    let several_days = |own: &[&Shot]| own.chunk_by(|a, b| a.day() == b.day()).count() >= 3;
    let holidays = stretches.iter().filter(|own| several_days(own));
    let only_holidays = nearly_all(holidays.map(|own| own.len()).sum());
    let mut out: Vec<Journey> = stretches
        .into_iter()
        .filter(|own| {
            let span = own[own.len() - 1].day() - own[0].day() + 1;
            own.iter().any(|s| s.at.is_some())
                || (span < SHORT_HOME_DAYS
                    && (nearly_all(own.len()) || (only_holidays && several_days(own))))
        })
        .filter_map(|own| told(own, None))
        .collect();
    out.sort_by(|a, b| b.start.cmp(&a.start).then(a.id.cmp(&b.id)));
    out
}

/// Enough weeks, on more than one visit or in one long stay.
fn lived_in(weeks: &[i64], least: usize) -> bool {
    let visits = weeks.chunk_by(|a, b| b - a <= 2);
    let longest = visits.clone().map(|v| v[v.len() - 1] - v[0] + 1).max();
    weeks.len() >= least && (visits.count() >= 2 || longest >= Some(10))
}

/// Whether one camera can have taken both. Clocks may have changed on the way.
fn reachable(a: (NaiveDateTime, At), b: (NaiveDateTime, At)) -> bool {
    let km = geo::km(a.1, b.1);
    let zones = (a.1 .1 - b.1 .1).abs() / 15.0;
    let hours = (b.0 - a.0).num_seconds().abs() as f64 / 3600.0 + zones + 0.5;
    km <= hours * if km < 300.0 { 150.0 } else { 900.0 }
}

/// Which photos belong together.
struct Groups(Vec<usize>);

impl Groups {
    fn of(&mut self, mut i: usize) -> usize {
        while self.0[i] != i {
            self.0[i] = self.0[self.0[i]];
            i = self.0[i];
        }
        i
    }

    fn join(&mut self, a: usize, b: usize) {
        let (a, b) = (self.of(a), self.of(b));
        self.0[a.max(b)] = a.min(b);
    }
}

/// Where a camera was last. Two of the same kind make two of these.
struct Camera {
    taken: NaiveDateTime,
    at: At,
    /// Its last photo, unless that was at home.
    away: Option<usize>,
}

fn find(shots: &[Shot]) -> Vec<Journey> {
    let mut homes = Homes::of(shots);
    if !homes.has_any(shots) {
        if let Some(stay) = short_stay_homes(shots) {
            homes = stay;
        } else {
            return find_without_home(shots);
        }
    }
    // How far from home each located photo is, for those that are away.
    let mut away: Vec<Option<f64>> = vec![None; shots.len()];
    let mut groups = Groups((0..shots.len()).collect());

    let mut cameras: HashMap<Option<&str>, Vec<Camera>> = HashMap::new();
    for (i, s) in shots.iter().enumerate() {
        let Some(at) = s.at else { continue };
        // Nowhere keeps coming back: home and away look the same.
        let Some((_, km)) = homes.nearest(s.day(), at) else {
            continue;
        };
        let near = if in_israel(at) {
            HOME_KM_ISRAEL
        } else {
            HOME_KM
        };
        away[i] = Some(km).filter(|km| *km > near);

        let same_kind = cameras.entry(s.camera.as_deref()).or_default();
        same_kind.retain(|c| (s.taken.date() - c.taken.date()).num_days() <= STEP_DAYS);
        let now = Camera {
            taken: s.taken,
            at,
            away: away[i].map(|_| i),
        };
        match same_kind
            .iter_mut()
            .filter(|c| reachable((c.taken, c.at), (s.taken, at)))
            .min_by(|a, b| geo::km(a.at, at).total_cmp(&geo::km(b.at, at)))
        {
            Some(camera) => {
                if let (Some(before), Some(_)) = (camera.away, now.away) {
                    groups.join(before, i);
                }
                *camera = now;
            }
            None => same_kind.push(now),
        }
    }
    join_together(shots, &away, &mut groups);

    let mut members: HashMap<usize, Vec<usize>> = HashMap::new();
    for i in (0..shots.len()).filter(|i| away[*i].is_some()) {
        members.entry(groups.of(i)).or_default().push(i);
    }
    members.retain(|_, own| is_trip(shots, &away, own));
    add_unlocated(shots, &mut groups, &mut members);
    let mut out: Vec<Journey> = members
        .into_values()
        .filter_map(|own| journey(shots, &own, &mut homes))
        .collect();
    out.sort_by(|a, b| b.start.cmp(&a.start).then(a.id.cmp(&b.id)));
    out
}

/// Put cameras that were in one place at one time on the same trip.
fn join_together(shots: &[Shot], away: &[Option<f64>], groups: &mut Groups) {
    // One photo stands for all of a day in a small square.
    let mut squares: HashMap<(i64, (i64, i64)), (usize, At)> = HashMap::new();
    for (i, s) in shots.iter().enumerate() {
        let (Some(at), Some(km)) = (s.at, away[i]) else {
            continue;
        };
        let (day, (y, x)) = (s.day(), cell(at));
        // Close to home, two people can be out in two directions.
        let together = (km / 2.0).min(TOGETHER_KM);
        let since = if km >= OVERNIGHT_KM { 1 } else { 0 };
        for before in day - since..=day {
            for near in (-2..=2).flat_map(|dy| (-2..=2).map(move |dx| (y + dy, x + dx))) {
                if let Some(&(other, there)) = squares.get(&(before, near)) {
                    if geo::km(at, there) <= together {
                        groups.join(other, i);
                    }
                }
            }
        }
        squares.entry((day, (y, x))).or_insert((i, at));
    }
}

fn is_trip(shots: &[Shot], away: &[Option<f64>], own: &[usize]) -> bool {
    let farthest = own.iter().filter_map(|&i| away[i]).fold(0.0, f64::max);
    let nights = own.last().map(|&i| shots[i].day()) != own.first().map(|&i| shots[i].day());
    let near = shots[own[0]].at.is_some_and(in_israel);
    if farthest >= FAR_KM || (nights && farthest >= HOME_KM) {
        own.len() >= FEW_PHOTOS
    } else {
        near && own.len() >= ENOUGH_PHOTOS
    }
}

/// Photos without a place go where their camera was, by its nearest photo of
/// that day, if that was on a trip.
fn add_unlocated(shots: &[Shot], groups: &mut Groups, members: &mut HashMap<usize, Vec<usize>>) {
    let mut placed: HashMap<(i64, &str), Vec<usize>> = HashMap::new();
    for (i, s) in shots.iter().enumerate().filter(|(_, s)| s.at.is_some()) {
        if let Some(camera) = &s.camera {
            placed.entry((s.day(), camera)).or_default().push(i);
        }
    }
    for (i, s) in shots.iter().enumerate().filter(|(_, s)| s.at.is_none()) {
        let Some(camera) = &s.camera else { continue };
        let nearest = placed.get(&(s.day(), camera.as_str())).and_then(|there| {
            there
                .iter()
                .min_by_key(|&&n| (shots[n].taken - s.taken).num_seconds().abs())
        });
        if let Some(own) = nearest.and_then(|&n| members.get_mut(&groups.of(n))) {
            own.push(i);
        }
    }
    for own in members.values_mut() {
        own.sort_unstable();
    }
}

fn journey(shots: &[Shot], own: &[usize], homes: &mut Homes) -> Option<Journey> {
    let own: Vec<&Shot> = own.iter().map(|&i| &shots[i]).collect();
    let first = own.first()?;
    let (home, _) = homes.nearest(first.day(), own.iter().find_map(|s| s.at)?)?;
    told(&own, Some(home))
}

/// As Smriti would have it, to draw and to name.
fn told(own: &[&Shot], home: Option<At>) -> Option<Journey> {
    let (first, last) = (own.first()?, own.last()?);
    let places: Vec<At> = own.iter().filter_map(|s| s.at).collect();
    let from = home.or(places.first().copied()).unwrap_or_default();
    let farthest = places
        .iter()
        .copied()
        .max_by(|a, b| geo::km(from, *a).total_cmp(&geo::km(from, *b)))
        .unwrap_or(from);
    Some(Journey {
        // Made the way Smriti does, so trips made before keep theirs.
        id: format!("j{}-{}", first.taken.and_utc().timestamp(), first.id),
        kind: JourneyKind::RoundTrip,
        start: first.taken,
        end: last.taken,
        left: None,
        returned: None,
        photo_ids: own.iter().map(|s| s.id).collect(),
        located: places.len(),
        origin: home,
        destination: home,
        farthest,
        farthest_km: geo::km(from, farthest),
        days: last.day() - first.day() + 1,
    })
}

/// Every trip in the index, newest first.
pub fn all(conn: &Connection) -> rusqlite::Result<Vec<Journey>> {
    Ok(find(&shots(conn)?))
}

/// What the photos are like now, as far as trips go: another value, other trips.
pub type State = (i64, i64, i64);

pub fn state(conn: &Connection) -> rusqlite::Result<State> {
    // The revision goes up with any change to a date, a place or the bin.
    conn.query_row(
        "SELECT (SELECT revision FROM memories_revision WHERE id = 1), COUNT(*),
                COUNT(camera_model)
         FROM main.photos",
        [],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )
}

/// When each of a trip's photos was taken, in its own order.
pub fn taken(conn: &Connection, trip: &Journey) -> rusqlite::Result<Vec<NaiveDateTime>> {
    Ok(own(conn, trip)?.into_iter().map(|s| s.taken).collect())
}

fn own(conn: &Connection, trip: &Journey) -> rusqlite::Result<Vec<Shot>> {
    let ids: HashMap<i64, usize> = trip.photo_ids.iter().copied().zip(0..).collect();
    let mut out: Vec<Shot> = Vec::with_capacity(ids.len());
    for chunk in trip.photo_ids.chunks(900) {
        let marks = vec!["?"; chunk.len()].join(",");
        out.extend(read(conn, &format!("id IN ({marks})"), chunk)?);
    }
    out.sort_by_key(|s| ids[&s.id]);
    Ok(out)
}

/// Two found trips as one.
pub fn join(conn: &Connection, a: &Journey, b: &Journey) -> rusqlite::Result<Journey> {
    let mut shots = own(conn, a)?;
    shots.extend(own(conn, b)?);
    shots.sort_by_key(|s| (s.taken, s.id));
    let home = a.origin.or(b.origin);
    Ok(told(&shots.iter().collect::<Vec<_>>(), home).unwrap_or_else(|| a.clone()))
}

/// A found trip as two, the second from this photo on. A part without a single
/// place is still a part.
pub fn split(conn: &Connection, trip: &Journey, at: usize) -> rusqlite::Result<Vec<Journey>> {
    let shots = own(conn, trip)?;
    let (a, b) = shots.split_at(at.min(shots.len()));
    Ok([a, b]
        .into_iter()
        .filter_map(|part| told(&part.iter().collect::<Vec<_>>(), trip.origin))
        .collect())
}
