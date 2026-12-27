//! Recorded tracks: reading GPX files, and what they say about a day.

use anyhow::{bail, Context, Result};
use chrono::{DateTime, Duration, NaiveDate, NaiveDateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::geo;

/// Bigger than any real recording; stops a wrong file from filling memory.
pub const MAX_BYTES: usize = 60 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fix {
    pub lat: f64,
    pub lon: f64,
    pub ele: Option<f64>,
    pub at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Default)]
pub struct Gpx {
    pub name: String,
    /// Unbroken stretches.
    pub parts: Vec<Vec<Fix>>,
}

pub fn read(bytes: &[u8]) -> Result<Gpx> {
    if bytes.len() > MAX_BYTES {
        bail!("That GPX file is too big");
    }
    let text = String::from_utf8_lossy(bytes);
    let doc = roxmltree::Document::parse(text.trim_start_matches('\u{feff}'))
        .context("That isn't a GPX file")?;
    let root = doc.root_element();
    if root.tag_name().name() != "gpx" {
        bail!("That isn't a GPX file");
    }
    let child = |n: roxmltree::Node, name: &str| -> Option<String> {
        n.children()
            .find(|c| c.tag_name().name() == name)
            .and_then(|c| c.text())
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty())
    };
    let mut gpx = Gpx::default();
    for node in root.children().filter(|n| n.is_element()) {
        match node.tag_name().name() {
            "metadata" => gpx.name = child(node, "name").unwrap_or_default(),
            "trk" | "rte" if gpx.name.is_empty() => {
                gpx.name = child(node, "name").unwrap_or_default()
            }
            _ => {}
        }
    }
    // A file with a track a day, named "Ridge walk, day 1" and so on: the
    // part they share.
    let tracks: Vec<String> = root
        .children()
        .filter(|n| n.tag_name().name() == "trk")
        .filter_map(|n| child(n, "name"))
        .collect();
    if tracks.len() > 1 && tracks.contains(&gpx.name) {
        gpx.name = shared(&tracks);
    }
    let fixes = |parent: roxmltree::Node, tag: &str| -> Vec<Fix> {
        parent
            .children()
            .filter(|c| c.tag_name().name() == tag)
            .filter_map(|p| {
                let coordinate = |name, most: f64| {
                    p.attribute(name)
                        .and_then(|v| v.trim().parse::<f64>().ok())
                        .filter(|v| v.is_finite() && v.abs() <= most)
                };
                Some(Fix {
                    lat: coordinate("lat", 90.0)?,
                    lon: coordinate("lon", 180.0)?,
                    ele: child(p, "ele")
                        .and_then(|e| e.parse().ok())
                        .filter(|e: &f64| (-450.0..=9000.0).contains(e)),
                    at: child(p, "time")
                        .and_then(|t| DateTime::parse_from_rfc3339(&t).ok())
                        .map(|t| t.with_timezone(&Utc)),
                })
            })
            .collect()
    };
    for node in root.descendants() {
        let part = match node.tag_name().name() {
            "trkseg" => fixes(node, "trkpt"),
            "rte" => fixes(node, "rtept"),
            _ => continue,
        };
        if part.len() > 1 {
            gpx.parts.push(part);
        }
    }
    if gpx.parts.is_empty() {
        bail!("There's no track in that GPX file");
    }
    Ok(gpx)
}

/// What several names begin with, without a dangling "day" or number.
fn shared(names: &[String]) -> String {
    let mut words: Vec<&str> = names[0].split_whitespace().collect();
    for name in &names[1..] {
        let same = words
            .iter()
            .zip(name.split_whitespace())
            .take_while(|(a, b)| **a == *b)
            .count();
        words.truncate(same);
    }
    while words.last().is_some_and(|w| {
        let w = w
            .trim_matches(|c: char| !c.is_alphanumeric())
            .to_lowercase();
        w.is_empty() || ["day", "stage", "part", "יום"].contains(&w.as_str())
    }) {
        words.pop();
    }
    words
        .join(" ")
        .trim_end_matches(|c: char| !c.is_alphanumeric() && c != ')')
        .to_string()
}

/// How far, and how much up and down.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct Effort {
    pub km: f64,
    pub up_m: f64,
    pub down_m: f64,
}

impl Effort {
    pub fn plus(self, o: Self) -> Self {
        Self {
            km: self.km + o.km,
            up_m: self.up_m + o.up_m,
            down_m: self.down_m + o.down_m,
        }
    }
}

pub fn effort(part: &[Fix]) -> Effort {
    // Barometers and GPS wobble by a few metres; only a climb bigger than
    // that counts, or a flat walk would gain hundreds.
    const WOBBLE_M: f64 = 6.0;
    let mut out = Effort::default();
    for pair in part.windows(2) {
        out.km += geo::km((pair[0].lat, pair[0].lon), (pair[1].lat, pair[1].lon));
    }
    let mut from: Option<f64> = None;
    for ele in part.iter().filter_map(|f| f.ele) {
        match from {
            None => from = Some(ele),
            Some(base) if ele - base >= WOBBLE_M => {
                out.up_m += ele - base;
                from = Some(ele);
            }
            Some(base) if base - ele >= WOBBLE_M => {
                out.down_m += base - ele;
                from = Some(ele);
            }
            _ => {}
        }
    }
    out
}

/// What was recorded on one of the trip's days.
#[derive(Debug, Clone)]
pub struct DayTrack {
    pub date: NaiveDate,
    pub parts: Vec<Vec<Fix>>,
    pub effort: Effort,
}

/// Split tracks into the trip's days, in local time there.
///
/// GPX times are UTC. `seen` (when and where photos were taken, in local
/// time) shows how far local time is from that: the shift at which the
/// photos lie on the track. Without photos, the longitude is a fair guess.
/// A track with no times goes to the days in order.
pub fn by_day(
    tracks: &[Gpx],
    days: &[NaiveDate],
    seen: &[(NaiveDateTime, f64, f64)],
) -> Vec<DayTrack> {
    let mut out: Vec<DayTrack> = days
        .iter()
        .map(|&date| DayTrack {
            date,
            parts: Vec::new(),
            effort: Effort::default(),
        })
        .collect();
    let timed: Vec<&Fix> = tracks
        .iter()
        .flat_map(|t| t.parts.iter().flatten())
        .filter(|f| f.at.is_some())
        .collect();
    let shift = local_shift(&timed, seen);
    let mut untimed = 0;
    for part in tracks.iter().flat_map(|t| &t.parts) {
        if part.iter().all(|f| f.at.is_none()) {
            if let Some(day) = out.get_mut(untimed) {
                day.parts.push(part.clone());
            }
            untimed += 1;
            continue;
        }
        let mut piece: Vec<Fix> = Vec::new();
        let mut on: Option<NaiveDate> = None;
        let mut put = |date: Option<NaiveDate>, piece: &mut Vec<Fix>| {
            let piece = std::mem::take(piece);
            let day = out.iter_mut().find(|d| Some(d.date) == date);
            if let (Some(day), true) = (day, piece.len() > 1) {
                day.parts.push(piece);
            }
        };
        for fix in part {
            let date = fix.at.map(|t| (t.naive_utc() + shift).date()).or(on);
            if date != on && on.is_some() {
                put(on, &mut piece);
            }
            on = date;
            piece.push(*fix);
        }
        put(on, &mut piece);
    }
    for day in &mut out {
        day.effort = day
            .parts
            .iter()
            .map(|p| effort(p))
            .fold(Effort::default(), Effort::plus);
    }
    out
}

fn local_shift(timed: &[&Fix], seen: &[(NaiveDateTime, f64, f64)]) -> Duration {
    let Some(first) = timed.first() else {
        return Duration::zero();
    };
    let guess = Duration::hours((first.lon / 15.0).round() as i64);
    let mut fixes: Vec<(NaiveDateTime, f64, f64)> = timed
        .iter()
        .filter_map(|f| Some((f.at?.naive_utc(), f.lat, f.lon)))
        .collect();
    fixes.sort_by_key(|f| f.0);
    let mut best: Option<(usize, f64, Duration)> = None;
    // Every quarter hour some country uses, from -12:00 to +14:00.
    for quarter in -48..=56 {
        let shift = Duration::minutes(quarter * 15);
        let mut near = Vec::new();
        for (taken, lat, lon) in seen {
            let at = *taken - shift;
            let i = fixes.partition_point(|f| f.0 < at);
            let close = [i.checked_sub(1), Some(i)]
                .into_iter()
                .flatten()
                .filter_map(|i| fixes.get(i))
                .filter(|f| (f.0 - at).abs() <= Duration::minutes(10))
                .map(|f| geo::km((f.1, f.2), (*lat, *lon)))
                .fold(f64::INFINITY, f64::min);
            if close < 1.0 {
                near.push(close);
            }
        }
        if near.len() < 3 {
            continue;
        }
        let mean = near.iter().sum::<f64>() / near.len() as f64;
        let better = best.is_none_or(|(n, d, _)| {
            near.len() * 10 > n * 11 || (near.len() * 11 >= n * 10 && mean < d)
        });
        if better {
            best = Some((near.len(), mean, shift));
        }
    }
    best.map_or(guess, |b| b.2)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_for_a_track_a_day() {
        let name = |all: &[&str]| shared(&all.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        assert_eq!(
            name(&["Sea to Sea, day 1", "Sea to Sea, day 2"]),
            "Sea to Sea"
        );
        assert_eq!(name(&["Ridge", "Ridge"]), "Ridge");
        assert_eq!(name(&["Morning", "Evening"]), "");
    }

    fn file(body: &str) -> Vec<u8> {
        format!("<gpx xmlns=\"http://www.topografix.com/GPX/1/1\">{body}</gpx>").into_bytes()
    }

    #[test]
    fn reads_tracks_and_routes_and_refuses_the_rest() {
        let gpx = read(&file(
            "<trk><name>Ridge</name><trkseg><trkpt lat=\"1\" lon=\"2\"><ele>10</ele>\
             <time>2026-04-03T05:00:00Z</time></trkpt><trkpt lat=\"1.01\" lon=\"2\"/>\
             <trkpt lat=\"900\" lon=\"2\"/></trkseg></trk>",
        ))
        .unwrap();
        assert_eq!(gpx.name, "Ridge");
        assert_eq!(gpx.parts[0].len(), 2);
        assert!((effort(&gpx.parts[0]).km - 1.11).abs() < 0.01);
        assert!(read(&file(
            "<rte><rtept lat=\"1\" lon=\"2\"/><rtept lat=\"2\" lon=\"2\"/></rte>"
        ))
        .is_ok());
        assert!(read(&file("")).is_err());
        assert!(read(b"\xff\xd8 a photo").is_err());
        assert!(read(b"<html/>").is_err());
    }

    #[test]
    fn a_wobble_is_not_a_climb() {
        let part: Vec<Fix> = (0..200)
            .map(|i| Fix {
                lat: 0.0,
                lon: i as f64 / 1e4,
                ele: Some(100.0 + if i % 2 == 0 { 3.0 } else { 0.0 }),
                at: None,
            })
            .collect();
        assert_eq!(effort(&part).up_m, 0.0);
    }

    #[test]
    fn photos_show_the_local_time() {
        // A night walk in Nepal, 5:45 ahead: by longitude it would be 6.
        let start = "2026-10-01T16:00:00Z".parse::<DateTime<Utc>>().unwrap();
        let part: Vec<Fix> = (0..240)
            .map(|m| Fix {
                lat: 28.0 + m as f64 * 0.0005,
                lon: 84.0,
                ele: None,
                at: Some(start + Duration::minutes(m)),
            })
            .collect();
        let seen: Vec<_> = (10..200)
            .step_by(20)
            .map(|m| {
                let f = &part[m];
                (
                    f.at.unwrap().naive_utc() + Duration::minutes(345),
                    f.lat,
                    f.lon,
                )
            })
            .collect();
        let days = [
            NaiveDate::from_ymd_opt(2026, 10, 1).unwrap(),
            NaiveDate::from_ymd_opt(2026, 10, 2).unwrap(),
        ];
        let gpx = Gpx {
            name: String::new(),
            parts: vec![part],
        };
        let split = by_day(&[gpx], &days, &seen);
        // 21:45 to midnight is 135 minutes.
        assert_eq!(split[0].parts[0].len(), 135);
        assert_eq!(split[1].parts[0].len(), 105);
    }
}
