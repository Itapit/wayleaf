//! Maps and height profiles, drawn here from the bundled borders. The site
//! asks no map server for anything, so nobody learns who looked or where.

use rusqlite::{Connection, OpenFlags};
use serde::Serialize;

use crate::geo::{self, Bounds, Land, Point};
use crate::gpx::{DayTrack, Fix};
use crate::trips::{MapDetail, Trip};

/// A map is this many units wide; labels are placed in percent instead, so
/// that they stay readable on a phone.
const WIDE: f64 = 1000.0;

#[derive(Debug, Clone, Serialize)]
pub struct Map {
    pub height: f64,
    /// SVG path data.
    pub land: String,
    pub borders: String,
    /// One line a day, or one for all of them.
    pub routes: Vec<Route>,
    pub dots: Vec<(f64, f64)>,
    pub pins: Vec<Pin>,
    pub towns: Vec<Town>,
    /// The middle of each day's photos, in percent.
    pub places: Vec<Option<(f64, f64)>>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Route {
    /// The day it belongs to, from 1; 0 when it isn't one day's.
    pub day: usize,
    pub path: String,
    /// A straight line between photos rather than a recorded way.
    pub guessed: bool,
}

/// In percent of the map.
#[derive(Debug, Clone, Serialize)]
pub struct Pin {
    pub x: f64,
    pub y: f64,
    pub day: usize,
    pub label: String,
    /// Too near another to write out on a phone, or at all.
    pub left: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct Town {
    pub x: f64,
    pub y: f64,
    pub name: String,
    pub left: bool,
    pub minor: bool,
}

/// The part of the world a map shows. Flat, with the width of a degree
/// right in the middle: plenty for a trip.
#[derive(Debug, Clone, Copy)]
pub struct Frame {
    view: Bounds,
    scale: f64,
    squeeze: f64,
    pub height: f64,
}

impl Frame {
    /// Around these, with air at the sides, at least `least_km` across.
    pub fn around(points: &[(f64, f64)], aspect: f64, least_km: f64) -> Option<Self> {
        let b = Bounds::of(points.iter().map(|&(lat, lon)| (lon, lat)))?;
        let (lat, lon) = ((b.south + b.north) / 2.0, (b.west + b.east) / 2.0);
        let squeeze = lat.to_radians().cos().max(0.15);
        // In degrees of latitude, on both axes.
        let wide = (b.east - b.west) * squeeze * 1.3;
        let high = (b.north - b.south) * 1.35;
        let wide = wide.max(high * aspect).max(least_km / 110.57);
        let high = wide / aspect;
        Some(Self {
            view: Bounds {
                west: lon - wide / squeeze / 2.0,
                east: lon + wide / squeeze / 2.0,
                south: lat - high / 2.0,
                north: lat + high / 2.0,
            },
            scale: WIDE / wide,
            squeeze,
            height: (WIDE / aspect).round(),
        })
    }

    pub fn world() -> Self {
        let view = Bounds {
            west: -170.0,
            east: 190.0,
            south: -57.0,
            north: 78.0,
        };
        Self {
            view,
            scale: WIDE / 360.0,
            squeeze: 1.0,
            height: WIDE * 135.0 / 360.0,
        }
    }

    pub fn xy(&self, lat: f64, lon: f64) -> (f64, f64) {
        (
            (lon - self.view.west) * self.squeeze * self.scale,
            (self.view.north - lat) * self.scale,
        )
    }

    fn percent(&self, lat: f64, lon: f64) -> (f64, f64) {
        let (x, y) = self.xy(lat, lon);
        (
            (x / WIDE * 1000.0).round() / 10.0,
            (y / self.height * 1000.0).round() / 10.0,
        )
    }
}

fn path(points: &[(f64, f64)], tolerance: f64, close: bool, out: &mut String) {
    use std::fmt::Write;
    let keep = geo::simplify(points, tolerance);
    if keep.len() < 2 || (close && keep.len() < 3) {
        return;
    }
    for (n, &i) in keep.iter().enumerate() {
        let (x, y) = points[i];
        let _ = write!(out, "{}{x:.1} {y:.1}", if n == 0 { 'M' } else { 'L' });
    }
    if close {
        out.push('Z');
    }
}

/// A ring cut to a box, one side at a time.
fn clip(ring: Vec<(f64, f64)>, w: f64, h: f64) -> Vec<(f64, f64)> {
    const AIR: f64 = 20.0;
    type Side = (
        fn(&(f64, f64), f64, f64) -> bool,
        fn((f64, f64), (f64, f64), f64, f64) -> (f64, f64),
    );
    fn at_x(a: (f64, f64), b: (f64, f64), x: f64) -> (f64, f64) {
        (x, a.1 + (b.1 - a.1) * (x - a.0) / (b.0 - a.0))
    }
    fn at_y(a: (f64, f64), b: (f64, f64), y: f64) -> (f64, f64) {
        (a.0 + (b.0 - a.0) * (y - a.1) / (b.1 - a.1), y)
    }
    let sides: [Side; 4] = [
        (|p, _, _| p.0 >= -AIR, |a, b, _, _| at_x(a, b, -AIR)),
        (|p, w, _| p.0 <= w + AIR, |a, b, w, _| at_x(a, b, w + AIR)),
        (|p, _, _| p.1 >= -AIR, |a, b, _, _| at_y(a, b, -AIR)),
        (|p, _, h| p.1 <= h + AIR, |a, b, _, h| at_y(a, b, h + AIR)),
    ];
    let mut ring = ring;
    for (inside, cross) in sides {
        let mut out = Vec::with_capacity(ring.len());
        for (i, &b) in ring.iter().enumerate() {
            let a = ring[(i + ring.len() - 1) % ring.len()];
            match (inside(&a, w, h), inside(&b, w, h)) {
                (true, true) => out.push(b),
                (true, false) => out.push(cross(a, b, w, h)),
                (false, true) => out.extend([cross(a, b, w, h), b]),
                (false, false) => {}
            }
        }
        ring = out;
        if ring.is_empty() {
            break;
        }
    }
    ring
}

fn draw_land(frame: &Frame, land: &Land, tolerance: f64) -> (String, String) {
    let project = |points: &[Point]| -> Vec<(f64, f64)> {
        points
            .iter()
            .map(|p| frame.xy(p.1 as f64, p.0 as f64))
            .collect()
    };
    let mut fill = String::new();
    for polygon in land.countries.iter().flat_map(|c| &c.polygons) {
        if !polygon.bounds.touches(&frame.view) {
            continue;
        }
        for ring in &polygon.rings {
            let ring = clip(project(ring), WIDE, frame.height);
            // Cut into pieces that share a side when simplified as one line,
            // a closed ring would shrink to its first point.
            if ring.len() > 3 {
                let half = ring.len() / 2;
                let mut keep: Vec<(f64, f64)> = geo::simplify(&ring[..=half], tolerance)
                    .into_iter()
                    .map(|i| ring[i])
                    .collect();
                keep.extend(
                    geo::simplify(&ring[half..], tolerance)
                        .into_iter()
                        .skip(1)
                        .map(|i| ring[half + i]),
                );
                path(&keep, 0.0, true, &mut fill);
            }
        }
    }
    let mut lines = String::new();
    for line in &land.borders {
        if line.bounds.touches(&frame.view) {
            let inside = |p: &(f64, f64)| {
                (-60.0..WIDE + 60.0).contains(&p.0) && (-60.0..frame.height + 60.0).contains(&p.1)
            };
            for part in project(&line.points).split(|p| !inside(p)) {
                path(part, tolerance, false, &mut lines);
            }
        }
    }
    (fill, lines)
}

/// Labels that would cover each other are left out.
#[derive(Default)]
struct Room(Vec<(f64, f64, f64, f64)>);

impl Room {
    fn mark(&mut self, x: f64, y: f64, size: f64, height: f64) {
        let high = size * WIDE / height;
        self.0.push((x - size, y - high, x + size, y + high));
    }

    /// `x`, `y` in percent; sizes for a map about 700 pixels wide.
    fn take(&mut self, x: f64, y: f64, name: &str, height: f64) -> Option<bool> {
        let wide = name.chars().count() as f64 * 1.3 + 1.5;
        let high = 3.6 * WIDE / height;
        for left in [x + wide > 96.0, x + wide <= 96.0] {
            // Beside its own mark, which has its room already.
            let from = if left { x - 1.3 - wide } else { x + 1.3 };
            let one = (from, y - high / 2.0, from + wide, y + high / 2.0);
            if one.0 < 0.5 || one.2 > 99.5 || one.1 < 0.5 || one.3 > 99.5 {
                continue;
            }
            let hits =
                |o: &(f64, f64, f64, f64)| one.0 < o.2 && one.2 > o.0 && one.1 < o.3 && one.3 > o.1;
            if !self.0.iter().any(hits) {
                self.0.push(one);
                return Some(left);
            }
        }
        None
    }
}

/// Every pin gets its place first, then names go where there is room.
fn write_out(pins: &mut [Pin], room: &mut Room, height: f64) {
    for p in pins.iter() {
        room.mark(p.x, p.y, 1.1, height);
    }
    for p in pins {
        match room.take(p.x, p.y, &p.label, height) {
            Some(left) => p.left = left,
            None => p.label.clear(),
        }
    }
}

fn towns(frame: &Frame, room: &mut Room, skip: &[&str]) -> Vec<Town> {
    let read = || -> rusqlite::Result<Vec<(String, f64, f64)>> {
        let db = Connection::open_with_flags(
            smriti::db::geonames::geonames_db_path(),
            OpenFlags::SQLITE_OPEN_READ_ONLY,
        )?;
        let mut all = db.prepare(
            "SELECT COALESCE(NULLIF(ascii_name, ''), name), latitude, longitude FROM cities
             WHERE latitude BETWEEN ?1 AND ?2 AND longitude BETWEEN ?3 AND ?4
             ORDER BY population DESC LIMIT 60",
        )?;
        let v = &frame.view;
        let rows = all.query_map([v.south, v.north, v.west, v.east], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })?;
        rows.collect()
    };
    let mut out: Vec<Town> = Vec::new();
    for (name, lat, lon) in read().unwrap_or_default() {
        if skip.contains(&name.as_str()) || out.len() >= 9 {
            continue;
        }
        let (x, y) = frame.percent(lat, lon);
        if let Some(left) = room.take(x, y, &name, frame.height) {
            room.mark(x, y, 0.6, frame.height);
            out.push(Town {
                x,
                y,
                name,
                left,
                minor: out.len() >= 4,
            });
        }
    }
    out
}

/// About 5 km, so a rough map can't show where someone slept.
pub fn blur((lat, lon): (f64, f64)) -> (f64, f64) {
    ((lat * 20.0).round() / 20.0, (lon * 20.0).round() / 20.0)
}

/// The trip's map, or nothing when it has no places or wants none.
pub fn of(trip: &Trip, tracks: &[DayTrack], numbered: bool, aspect: f64) -> Option<Map> {
    let rough = match trip.map {
        MapDetail::Off => return None,
        MapDetail::Rough => true,
        MapDetail::Exact => false,
    };
    let place = |at: (f64, f64)| if rough { blur(at) } else { at };
    let days: Vec<Vec<((f64, f64), &str)>> = trip
        .days
        .iter()
        .map(|d| {
            d.photos
                .iter()
                .filter_map(|p| Some((place(p.at()?), p.photo.city.as_deref().unwrap_or(""))))
                .collect()
        })
        .collect();
    let tracks: &[DayTrack] = if rough { &[] } else { tracks };
    let mut all: Vec<(f64, f64)> = days.iter().flatten().map(|(at, _)| *at).collect();
    all.extend(
        tracks
            .iter()
            .flat_map(|t| t.parts.iter().flatten())
            .map(|f| (f.lat, f.lon)),
    );
    let frame = Frame::around(&all, aspect, if rough { 60.0 } else { 14.0 })?;
    let (land, borders) = draw_land(&frame, geo::land(), 0.6);

    let mut routes: Vec<Route> = Vec::new();
    for (i, day) in trip.days.iter().enumerate() {
        let mut line = String::new();
        for part in tracks
            .iter()
            .filter(|t| t.date == day.date)
            .flat_map(|t| &t.parts)
        {
            let points: Vec<_> = part.iter().map(|f| frame.xy(f.lat, f.lon)).collect();
            path(&points, 0.7, false, &mut line);
        }
        if !line.is_empty() {
            routes.push(Route {
                day: i + 1,
                path: line,
                guessed: false,
            });
        }
    }
    if routes.is_empty() && numbered && !rough {
        let mut line = String::new();
        let points: Vec<_> = all.iter().map(|&(lat, lon)| frame.xy(lat, lon)).collect();
        path(&points, 2.0, false, &mut line);
        if !line.is_empty() {
            routes.push(Route {
                day: 0,
                path: line,
                guessed: true,
            });
        }
    }

    let mut room = Room::default();
    let mut pins: Vec<Pin> = Vec::new();
    let near = |pins: &[Pin], x: f64, y: f64, least: f64| {
        pins.iter()
            .any(|p| (p.x - x).hypot((p.y - y) / aspect) < least)
    };
    if numbered {
        // Where each day set out.
        for (i, day) in trip.days.iter().enumerate() {
            let start = tracks
                .iter()
                .find(|t| t.date == day.date)
                .and_then(|t| t.parts.first()?.first())
                .map(|f| (f.lat, f.lon))
                .or(days[i].first().map(|(at, _)| *at));
            let Some((lat, lon)) = start else { continue };
            let (x, y) = frame.percent(lat, lon);
            if near(&pins, x, y, 2.5) {
                continue;
            }
            room.mark(x, y, 2.0, frame.height);
            pins.push(Pin {
                x,
                y,
                day: i + 1,
                label: String::new(),
                left: false,
            });
        }
    } else {
        // The towns the photos are from, most photos first.
        let mut stays: Vec<(&str, usize, f64, f64, usize)> = Vec::new();
        for (i, day) in days.iter().enumerate() {
            for ((lat, lon), city) in day {
                match stays.iter_mut().find(|s| s.0 == *city) {
                    Some(s) => {
                        s.2 += lat;
                        s.3 += lon;
                        s.4 += 1;
                    }
                    None => stays.push((city, i + 1, *lat, *lon, 1)),
                }
            }
        }
        stays.sort_by_key(|s| std::cmp::Reverse(s.4));
        for (city, day, lat, lon, n) in stays {
            let (x, y) = frame.percent(lat / n as f64, lon / n as f64);
            if near(&pins, x, y, 2.0) {
                continue;
            }
            pins.push(Pin {
                x,
                y,
                day,
                label: city.to_string(),
                left: false,
            });
        }
        write_out(&mut pins, &mut room, frame.height);
    }
    let written: Vec<&str> = pins.iter().map(|p| p.label.as_str()).collect();
    let towns = towns(&frame, &mut room, &written);
    let mut dots: Vec<(f64, f64)> = Vec::new();
    if !rough {
        for (lat, lon) in days.iter().flatten().map(|(at, _)| *at) {
            let (x, y) = frame.xy(lat, lon);
            if !dots.iter().any(|d| (d.0 - x).hypot(d.1 - y) < 6.0) {
                dots.push(((x * 10.0).round() / 10.0, (y * 10.0).round() / 10.0));
            }
        }
    }
    let places = days
        .iter()
        .map(|day| {
            let n = day.len() as f64;
            let (lat, lon) = day
                .iter()
                .fold((0.0, 0.0), |s, (at, _)| (s.0 + at.0, s.1 + at.1));
            (n > 0.0).then(|| frame.percent(lat / n, lon / n))
        })
        .collect();
    Some(Map {
        height: frame.height,
        land,
        borders,
        routes,
        dots,
        pins,
        towns,
        places,
    })
}

/// The world, with a pin for each trip: `(place, number, name)`.
pub fn world(trips: &[((f64, f64), usize, String)]) -> Map {
    let points: Vec<(f64, f64)> = trips.iter().map(|t| t.0).collect();
    // Trips in one corner of the world get that corner.
    let frame = Frame::around(&points, 2.2, 900.0)
        .filter(|f| f.view.east - f.view.west < 150.0)
        .unwrap_or_else(Frame::world);
    let (land, borders) = draw_land(&frame, geo::land(), 0.8);
    let mut room = Room::default();
    let mut pins: Vec<Pin> = Vec::new();
    for ((lat, lon), number, name) in trips {
        let (x, y) = frame.percent(*lat, *lon);
        pins.push(Pin {
            x,
            y,
            day: *number,
            label: name.clone(),
            left: false,
        });
    }
    write_out(&mut pins, &mut room, frame.height);
    Map {
        height: frame.height,
        land,
        borders,
        routes: Vec::new(),
        dots: Vec::new(),
        pins,
        towns: Vec::new(),
        places: Vec::new(),
    }
}

/// The heights of the whole way, day after day.
#[derive(Debug, Clone, Serialize)]
pub struct Profile {
    /// Filled down to the bottom, in a box 1000 wide and 100 high.
    pub area: String,
    pub line: String,
    pub top_m: i64,
    pub low_m: i64,
    pub stages: Vec<Stage>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Stage {
    pub day: usize,
    /// In percent of the way.
    pub from: f64,
    pub wide: f64,
}

pub fn profile(trip: &Trip, tracks: &[DayTrack]) -> Option<Profile> {
    let mut points: Vec<(f64, f64)> = Vec::new();
    let mut stages: Vec<(usize, f64, f64)> = Vec::new();
    let mut km = 0.0;
    for (i, day) in trip.days.iter().enumerate() {
        let from = km;
        for part in tracks
            .iter()
            .filter(|t| t.date == day.date)
            .flat_map(|t| &t.parts)
        {
            let mut last: Option<&Fix> = None;
            for fix in part {
                if let Some(l) = last {
                    km += geo::km((l.lat, l.lon), (fix.lat, fix.lon));
                }
                last = Some(fix);
                if let Some(ele) = fix.ele {
                    points.push((km, ele));
                }
            }
        }
        if km > from {
            stages.push((i + 1, from, km));
        }
    }
    if km < 0.5 || points.len() < 10 {
        return None;
    }
    // 240 even steps: the wobble goes, the hills stay.
    const STEPS: usize = 240;
    let mut heights = Vec::with_capacity(STEPS + 1);
    let mut at = 0;
    for s in 0..=STEPS {
        let until = km * (s as f64 + 0.5) / STEPS as f64;
        let from = at;
        while at < points.len() && points[at].0 <= until {
            at += 1;
        }
        let here = &points[from..at];
        heights.push(if here.is_empty() {
            heights.last().copied().unwrap_or(points[0].1)
        } else {
            here.iter().map(|p| p.1).sum::<f64>() / here.len() as f64
        });
    }
    let top = points.iter().map(|p| p.1).fold(f64::MIN, f64::max);
    let low = points.iter().map(|p| p.1).fold(f64::MAX, f64::min);
    // A flat walk stays flat.
    let range = (top - low).max(120.0);
    let line: Vec<String> = heights
        .iter()
        .enumerate()
        .map(|(s, h)| {
            let x = s as f64 * 1000.0 / STEPS as f64;
            format!("{x:.1} {:.1}", 94.0 - (h - low) / range * 88.0)
        })
        .collect();
    let line = format!("M{}", line.join("L"));
    Some(Profile {
        area: format!("{line}L1000 100L0 100Z"),
        line,
        top_m: top.round() as i64,
        low_m: low.round() as i64,
        stages: stages
            .into_iter()
            .map(|(day, from, to)| Stage {
                day,
                from: from / km * 100.0,
                wide: (to - from) / km * 100.0,
            })
            .collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ring_is_cut_to_the_map() {
        let ring = vec![
            (-500.0, 100.0),
            (500.0, 100.0),
            (500.0, 200.0),
            (-500.0, 200.0),
        ];
        let cut = clip(ring, 1000.0, 600.0);
        assert_eq!(cut.len(), 4);
        assert!(cut.iter().all(|p| p.0 >= -20.0 && p.0 <= 500.0));
        assert!(clip(
            vec![(-90.0, 0.0), (-80.0, 0.0), (-80.0, 9.0)],
            1000.0,
            600.0
        )
        .is_empty());
    }

    #[test]
    fn a_frame_keeps_every_point_inside_and_is_never_tiny() {
        let points = [(33.05, 35.1), (32.8, 35.5)];
        let frame = Frame::around(&points, 1.6, 14.0).unwrap();
        for (lat, lon) in points {
            let (x, y) = frame.xy(lat, lon);
            assert!((50.0..950.0).contains(&x) && (30.0..frame.height - 30.0).contains(&y));
        }
        let one = Frame::around(&[(35.5, 24.0)], 1.6, 14.0).unwrap();
        assert!((one.xy(35.5, 24.0).0 - 500.0).abs() < 0.01);
        assert!((one.view.north - one.view.south) * 110.0 > 7.0);
        assert!(Frame::around(&[], 1.6, 14.0).is_none());
    }

    #[test]
    fn labels_do_not_cover_each_other() {
        let mut room = Room::default();
        assert_eq!(room.take(50.0, 50.0, "Chania", 625.0), Some(false));
        // To the other side of the same spot, then no more room.
        assert_eq!(room.take(50.0, 51.0, "Souda", 625.0), Some(true));
        assert_eq!(room.take(50.0, 50.5, "Nerokouros", 625.0), None);
        assert_eq!(room.take(95.0, 20.0, "Rethymno", 625.0), Some(true));
    }

    #[test]
    fn a_rough_place_is_kilometres_off() {
        assert_eq!(blur((35.5123, 24.0177)), (35.5, 24.0));
    }
}
