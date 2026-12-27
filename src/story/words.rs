//! Titles and day texts from what is known. Plain facts, nothing made up:
//! the person, or a model, can write something better over them.

use chrono::{Datelike, NaiveDate};

use super::style::DayFacts;
use crate::trips::Style;

const NUMBERS: [&str; 13] = [
    "No", "One", "Two", "Three", "Four", "Five", "Six", "Seven", "Eight", "Nine", "Ten", "Eleven",
    "Twelve",
];

pub fn number(n: usize) -> String {
    NUMBERS
        .get(n)
        .map_or_else(|| n.to_string(), |w| w.to_string())
}

fn joined(names: &[&str]) -> String {
    match names {
        [] => String::new(),
        [one] => one.to_string(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// Places with their photo counts, most photos first.
pub fn title(
    style: Style,
    days: &[DayFacts],
    places: &[(String, usize)],
    countries: &[(String, usize)],
    home_country: Option<&str>,
) -> String {
    let first = days.iter().find_map(|d| d.places.first());
    let last = days.iter().rev().find_map(|d| d.places.last());
    if style == Style::Trek {
        if let (Some(a), Some(b)) = (first, last) {
            if a != b {
                return format!("{a} to {b}");
            }
        }
    }
    let total: usize = places.iter().map(|p| p.1).sum();
    let abroad = countries
        .first()
        .filter(|c| Some(c.0.as_str()) != home_country);
    match places {
        [] => match abroad {
            Some((country, _)) => country.clone(),
            None => "A trip".into(),
        },
        [(one, n), ..] if places.len() == 1 || n * 10 >= total * 7 => one.clone(),
        [(a, x), (b, y), ..] if places.len() == 2 || (x + y) * 10 >= total * 8 => {
            format!("{a} and {b}")
        }
        _ => {
            let names: Vec<&str> = countries.iter().take(3).map(|c| c.0.as_str()).collect();
            match abroad {
                Some(_) => joined(&names),
                None => match (first, last) {
                    (Some(a), Some(b)) if a != b => format!("{a} to {b}"),
                    _ => places[0].0.clone(),
                },
            }
        }
    }
}

/// Country names that need it: "the Netherlands".
fn the(country: &str) -> String {
    const THE: [&str; 12] = [
        "Bahamas",
        "Cayman Islands",
        "Central African Republic",
        "Comoros",
        "Czech Republic",
        "Dominican Republic",
        "Gambia",
        "Maldives",
        "Netherlands",
        "Philippines",
        "Seychelles",
        "United",
    ];
    if THE.iter().any(|t| country.starts_with(t)) {
        format!("the {country}")
    } else {
        country.to_string()
    }
}

pub fn subtitle(
    style: Style,
    start: NaiveDate,
    end: NaiveDate,
    days: &[DayFacts],
    country: Option<&str>,
) -> String {
    let n = ((end - start).num_days() + 1).max(1) as usize;
    let length = format!("{} {}", number(n), if n == 1 { "day" } else { "days" });
    let place = country
        .map(|c| format!(" in {}", the(c)))
        .unwrap_or_default();
    let when = month(start, end);
    let km: f64 = days.iter().filter_map(|d| d.effort).map(|e| e.km).sum();
    match style {
        Style::Trek if km >= 1.0 => format!("{length} and {km:.0} km on foot{place}, {when}"),
        Style::Trek => format!("{length} on foot{place}, {when}"),
        Style::Beach => format!("{length} by the sea{place}, {when}"),
        Style::Road => format!("{length} on the road{place}, {when}"),
        _ => format!("{length}{place}, {when}"),
    }
}

pub fn month(start: NaiveDate, end: NaiveDate) -> String {
    let name = |d: NaiveDate| d.format("%B").to_string();
    match (start.year() == end.year(), start.month() == end.month()) {
        (true, true) => format!("{} {}", name(start), start.year()),
        (true, false) => format!("{} and {} {}", name(start), name(end), end.year()),
        _ => format!(
            "{} {} and {} {}",
            name(start),
            start.year(),
            name(end),
            end.year()
        ),
    }
}

pub fn day_title(style: Style, day: &DayFacts) -> String {
    match (day.places.first(), day.places.last()) {
        (Some(a), Some(b)) if a != b && matches!(style, Style::Trek | Style::Road) => {
            format!("{a} to {b}")
        }
        (Some(a), Some(b)) if a != b => format!("{a} and {b}"),
        (Some(a), _) => a.clone(),
        _ => String::new(),
    }
}

/// How a scene is said in the middle of a sentence.
fn scene(name: &str) -> Option<&'static str> {
    Some(match name {
        "beach" => "the beach",
        "mountains" => "the mountains",
        "waterfall" => "a waterfall",
        "snow" => "snow",
        "temple" => "a temple",
        "museum" => "a museum",
        "feast" => "a good meal",
        "sunset" => "a sunset",
        "night_lights" => "the lights at night",
        "park" => "a park",
        "zoo" => "a zoo",
        "stage" => "a show",
        "train" => "a train ride",
        "festival" => "a festival",
        _ => return None,
    })
}

pub fn day_text(style: Style, day: &DayFacts) -> String {
    let mut out = Vec::new();
    let via: Vec<&str> = match day.places.as_slice() {
        [_, between @ .., _] => between.iter().take(3).map(String::as_str).collect(),
        _ => Vec::new(),
    };
    match style {
        Style::Trek | Style::Road => {
            if !via.is_empty() {
                out.push(format!("By way of {}.", joined(&via)));
            }
        }
        _ => {
            if !via.is_empty() {
                out.push(format!("Also {}.", joined(&via)));
            }
        }
    }
    let mut scenes: Vec<(&String, &usize)> = day.scenes.iter().filter(|(_, n)| **n >= 2).collect();
    scenes.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
    let seen: Vec<&str> = scenes
        .iter()
        .filter_map(|(s, _)| scene(s))
        .take(3)
        .collect();
    if !seen.is_empty() {
        let list = joined(&seen);
        let mut letters = list.chars();
        if let Some(first) = letters.next() {
            out.push(format!("{}{}.", first.to_uppercase(), letters.as_str()));
        }
    }
    out.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, m, d).unwrap()
    }

    #[test]
    fn titles_say_where() {
        let p = |v: &[(&str, usize)]| {
            v.iter()
                .map(|(s, n)| (s.to_string(), *n))
                .collect::<Vec<_>>()
        };
        let greece = p(&[("Greece", 40)]);
        let t = |places: &[(&str, usize)]| {
            title(Style::Beach, &[], &p(places), &greece, Some("Israel"))
        };
        assert_eq!(t(&[("Chania", 40)]), "Chania");
        assert_eq!(
            t(&[("Chania", 20), ("Kissamos", 14)]),
            "Chania and Kissamos"
        );
        assert_eq!(t(&[("A", 10), ("B", 9), ("C", 9), ("D", 9)]), "Greece");
        assert_eq!(t(&[]), "Greece");
        let days = [
            DayFacts {
                places: vec!["Shlomi".into(), "Elon".into()],
                ..Default::default()
            },
            DayFacts {
                places: vec!["Elon".into(), "Safed".into()],
                ..Default::default()
            },
        ];
        assert_eq!(title(Style::Trek, &days, &[], &[], None), "Shlomi to Safed");
    }

    #[test]
    fn subtitles_say_when() {
        assert_eq!(
            subtitle(Style::Beach, date(7, 11), date(7, 17), &[], Some("Greece")),
            "Seven days by the sea in Greece, July 2026"
        );
        assert_eq!(month(date(6, 28), date(7, 2)), "June and July 2026");
    }

    #[test]
    fn day_texts_only_say_what_is_known() {
        assert_eq!(day_text(Style::Beach, &DayFacts::default()), "");
        let day = DayFacts {
            scenes: [
                ("beach".to_string(), 4),
                ("sunset".to_string(), 2),
                ("feast".to_string(), 1),
            ]
            .into(),
            ..Default::default()
        };
        assert_eq!(day_text(Style::Beach, &day), "The beach and a sunset.");
    }
}
