//! What kind of trip it was, told from the photos and tracks alone.

use std::collections::HashMap;

use chrono::NaiveDate;

use crate::geo;
use crate::gpx::Effort;
use crate::trips::Style;

/// What one day looked like.
#[derive(Debug, Clone, Default)]
pub struct DayFacts {
    pub date: NaiveDate,
    /// Towns, in the order they were reached.
    pub places: Vec<String>,
    /// Latitude, longitude of the located photos, in time order.
    pub at: Vec<(f64, f64)>,
    /// From a recorded track.
    pub effort: Option<Effort>,
    /// How many of the located photos were taken by the sea.
    pub by_sea: usize,
    /// How often each scene and thing was seen, when the visual model looked.
    pub scenes: HashMap<String, usize>,
    pub things: HashMap<String, usize>,
    pub photos: usize,
}

impl DayFacts {
    /// Kilometres between the day's photos, leaving out GPS wobble.
    pub fn km(&self) -> f64 {
        let mut last: Option<(f64, f64)> = None;
        let mut km = 0.0;
        for &p in &self.at {
            match last {
                Some(l) if geo::km(l, p) < 0.15 => {}
                Some(l) => {
                    km += geo::km(l, p);
                    last = Some(p);
                }
                None => last = Some(p),
            }
        }
        km
    }

    pub fn centre(&self) -> Option<(f64, f64)> {
        let n = self.at.len() as f64;
        (n > 0.0).then(|| {
            let sum = self
                .at
                .iter()
                .fold((0.0, 0.0), |s, p| (s.0 + p.0, s.1 + p.1));
            (sum.0 / n, sum.1 / n)
        })
    }
}

/// The style that fits, and why, to show the person.
pub fn detect(days: &[DayFacts]) -> (Style, String) {
    let photos: usize = days.iter().map(|d| d.photos).sum();
    let located: usize = days.iter().map(|d| d.at.len()).sum();
    let share = |n: usize, of: usize| if of > 0 { n as f64 / of as f64 } else { 0.0 };
    let seen: usize = days.iter().flat_map(|d| d.scenes.values()).sum();
    let scene = |names: &[&str]| {
        let n: usize = days
            .iter()
            .flat_map(|d| &d.scenes)
            .filter(|(s, _)| names.contains(&s.as_str()))
            .map(|(_, n)| n)
            .sum();
        // A few labelled photos say nothing about the whole trip.
        if seen * 4 >= photos {
            share(n, seen)
        } else {
            0.0
        }
    };

    // A trek: recorded on foot, or days that each go a walk's length on from
    // where the last one ended.
    let recorded: Vec<Effort> = days.iter().filter_map(|d| d.effort).collect();
    let km: f64 = recorded.iter().map(|e| e.km).sum();
    let on_foot = |km: f64| (4.0..=45.0).contains(&km);
    if !recorded.is_empty()
        && recorded.len() * 3 >= days.len()
        && recorded.iter().filter(|e| on_foot(e.km)).count() * 3 >= recorded.len() * 2
    {
        return (Style::Trek, format!("the tracks show {km:.0} km on foot"));
    }
    let mut walked = 0;
    for pair in days.windows(2) {
        let (Some(end), Some(start)) = (pair[0].at.last(), pair[1].at.first()) else {
            continue;
        };
        let onward = pair[1]
            .centre()
            .zip(pair[0].centre())
            .map_or(0.0, |(a, b)| geo::km(a, b));
        if geo::km(*end, *start) < 4.0
            && on_foot(pair[1].km())
            && on_foot(pair[0].km())
            && onward > 4.0
        {
            walked += 1;
        }
    }
    if walked >= 2 && walked * 3 >= days.len() {
        return (
            Style::Trek,
            "each day carries on from where the last one ended, a walk's length away".into(),
        );
    }

    // Where the days were spent.
    let centres: Vec<(f64, f64)> = days.iter().filter_map(DayFacts::centre).collect();
    let line: f64 = centres.windows(2).map(|w| geo::km(w[0], w[1])).sum();
    let mut stops: Vec<(f64, f64)> = Vec::new();
    for c in &centres {
        if stops.iter().all(|s| geo::km(*s, *c) > 40.0) {
            stops.push(*c);
        }
    }

    let by_sea: usize = days.iter().map(|d| d.by_sea).sum();
    let sea = share(by_sea, located);
    let beach = scene(&["beach"]);
    if stops.len() <= 2
        && days.len() >= 2
        && (beach >= 0.25 || (sea >= 0.6 && scene(&["museum", "temple", "night_lights"]) < 0.3))
    {
        let why = if beach >= 0.25 {
            "many of the photos show the beach".to_string()
        } else {
            format!("{:.0}% of the photos were taken by the sea", sea * 100.0)
        };
        // A seaside city seen on foot is a city; the beach has to show, or
        // the days have to be slow.
        let slow = share(photos, days.len()) < 40.0;
        if beach >= 0.25 || slow {
            return (Style::Beach, why);
        }
    }

    if stops.len() >= 3 && line >= 250.0 {
        return (
            Style::Road,
            format!(
                "it went through {} areas, {line:.0} km apart in all",
                stops.len()
            ),
        );
    }

    if stops.len() == 1 && located >= 8 {
        let centre = stops[0];
        let close = days
            .iter()
            .flat_map(|d| &d.at)
            .filter(|p| geo::km(**p, centre) < 9.0)
            .count();
        if share(close, located) >= 0.7 {
            return (
                Style::City,
                "almost all of it happened within one town".into(),
            );
        }
    }
    (
        Style::Classic,
        "it has a bit of everything, so it's told day by day".into(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(n: u32, at: &[(f64, f64)]) -> DayFacts {
        DayFacts {
            date: NaiveDate::from_ymd_opt(2026, 5, n).unwrap(),
            at: at.to_vec(),
            photos: at.len(),
            ..Default::default()
        }
    }

    fn walk(from: (f64, f64), km: f64) -> Vec<(f64, f64)> {
        (0..=10)
            .map(|i| (from.0 + km * i as f64 / 1110.0, from.1))
            .collect()
    }

    #[test]
    fn a_recorded_walk_is_a_trek() {
        let mut days = vec![
            day(1, &walk((33.0, 35.0), 14.0)),
            day(2, &walk((33.126, 35.0), 16.0)),
        ];
        for d in &mut days {
            d.effort = Some(Effort {
                km: 15.0,
                up_m: 500.0,
                down_m: 300.0,
            });
        }
        let (style, why) = detect(&days);
        assert_eq!(style, Style::Trek);
        assert_eq!(why, "the tracks show 30 km on foot");
    }

    #[test]
    fn a_recorded_drive_is_not() {
        let mut days = vec![
            day(1, &walk((33.0, 35.0), 200.0)),
            day(2, &walk((35.0, 35.0), 220.0)),
        ];
        for d in &mut days {
            d.effort = Some(Effort {
                km: 210.0,
                up_m: 500.0,
                down_m: 300.0,
            });
        }
        assert_ne!(detect(&days).0, Style::Trek);
    }

    #[test]
    fn a_walk_without_a_track_shows_in_the_photos() {
        let mut from = (46.0, 7.5);
        let days: Vec<DayFacts> = (1..=4)
            .map(|n| {
                let d = day(n, &walk(from, 15.0));
                from = *d.at.last().unwrap();
                d
            })
            .collect();
        assert_eq!(detect(&days).0, Style::Trek);
    }

    #[test]
    fn slow_days_by_the_sea_are_a_beach_week() {
        let days: Vec<DayFacts> = (1..=6)
            .map(|n| DayFacts {
                by_sea: 6,
                ..day(n, &[(35.5, 23.9); 7])
            })
            .collect();
        assert_eq!(detect(&days).0, Style::Beach);
    }

    #[test]
    fn a_city_a_road_trip_and_the_rest() {
        let city: Vec<DayFacts> = (1..=3).map(|n| day(n, &walk((48.85, 2.3), 5.0))).collect();
        assert_eq!(detect(&city).0, Style::City);
        let road: Vec<DayFacts> = (1..=5)
            .map(|n| day(n, &walk((40.0 + n as f64, -3.0), 30.0)))
            .collect();
        assert_eq!(detect(&road).0, Style::Road);
        assert_eq!(detect(&[day(1, &[])]).0, Style::Classic);
        assert_eq!(detect(&[]).0, Style::Classic);
    }
}
