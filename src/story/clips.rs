//! Which videos a trip shows by itself: a few short ones, from moments the
//! trip has. Nothing here looks at what is in them.

use std::collections::HashSet;

use anyhow::Result;
use chrono::{NaiveDate, NaiveDateTime};
use smriti::services::video_info;

use crate::engine::{Library, Photo};
use crate::geo;
use crate::trips::{Trip, TripPhoto};

/// The most in a trip with photos, where they are a change from those.
const MOST: usize = 6;
/// The most in a trip that has only videos.
const MOST_ALONE: usize = 12;
/// Shorter was a slip of the finger, and longer is a film of something.
const LENGTHS: std::ops::RangeInclusive<i64> = 2_000..=600_000;
/// A photo this close in time says where a video was made.
const NEAR_MINUTES: i64 = 60;
/// Videos closer together than this mostly show one moment.
const MOMENT_MINUTES: i64 = 10;
/// A video this close to the day's photos is of the trip.
const NEAR_KM: f64 = 50.0;

/// Choose the videos of these days, beside the photos chosen already. `own` is
/// every photo the trip could show.
pub fn pick(library: &Library, trip: &mut Trip, own: &[Photo], days: &[NaiveDate]) -> Result<()> {
    let (Some(first), Some(last)) = (days.iter().min(), days.iter().max()) else {
        return Ok(());
    };
    let videos = library.videos_between(*first, *last)?;
    if videos.is_empty() {
        return Ok(());
    }
    let all = library.photos_between(*first, *last)?;
    let alone = own.is_empty() && trip.stills().next().is_none();
    let from = Around {
        own: own.iter().map(|p| p.id).collect(),
        found: trip.journey.is_some(),
        home: library.home().map(|h| (h.2, h.3)),
        photos: own,
        all: &all,
    };
    let mut good: Vec<(f64, Photo, NaiveDateTime)> = videos
        .into_iter()
        .filter(|v| v.video.is_some_and(|ms| LENGTHS.contains(&ms)))
        .filter_map(|v| Some((worth(&v, own), v.taken?, v)))
        .map(|(worth, taken, v)| (worth, v, taken))
        .filter(|(_, _, taken)| days.contains(&taken.date()))
        .collect();
    good.sort_by(|a, b| b.0.total_cmp(&a.0));

    let most = if alone { MOST_ALONE } else { MOST };
    let mut room = most.saturating_sub(trip.clips().count());
    let mut taken_at: Vec<NaiveDateTime> = Vec::new();
    for (_, video, taken) in good {
        if room == 0 {
            break;
        }
        let Some(day) = trip.days.iter_mut().find(|d| d.date == taken.date()) else {
            continue;
        };
        let a_day = match (alone, day.photos.iter().any(|p| !p.is_video())) {
            (true, _) => 3,
            (_, true) => 1,
            (_, false) => 2,
        };
        let same_moment = |at: &NaiveDateTime| minutes(*at, taken) < MOMENT_MINUTES;
        if day.photos.iter().filter(|p| p.is_video()).count() >= a_day
            || taken_at.iter().any(same_moment)
            || !from.is_of_the_trip(&video, place(library, &video), taken)
        {
            continue;
        }
        taken_at.push(taken);
        room -= 1;
        let at = day
            .photos
            .iter()
            .position(|p| p.photo.taken > video.taken)
            .unwrap_or(day.photos.len());
        day.photos.insert(at, TripPhoto::new(video));
    }
    Ok(())
}

fn minutes(a: NaiveDateTime, b: NaiveDateTime) -> i64 {
    (a - b).num_minutes().abs()
}

/// Loved ones first, then those of a few seconds, from moments that were
/// photographed a lot.
fn worth(video: &Photo, own: &[Photo]) -> f64 {
    let Some((taken, ms)) = video.taken.zip(video.video) else {
        return 0.0;
    };
    let around = own
        .iter()
        .filter(|p| p.taken.is_some_and(|at| minutes(at, taken) <= 5))
        .count();
    let mut worth = around.min(6) as f64 * 0.25;
    if video.favorite {
        worth += 5.0;
    }
    if (4_000..=45_000).contains(&ms) {
        worth += 1.0;
    }
    worth
}

/// What is known of the days, to tell a video of the trip from one that
/// someone else made at home meanwhile.
struct Around<'a> {
    own: HashSet<i64>,
    found: bool,
    home: Option<(f64, f64)>,
    photos: &'a [Photo],
    all: &'a [Photo],
}

impl Around<'_> {
    fn is_of_the_trip(
        &self,
        video: &Photo,
        place: Option<(f64, f64)>,
        taken: NaiveDateTime,
    ) -> bool {
        if let Some(place) = video.lat.zip(video.lon).or(place) {
            let on_day = |p: &&Photo| p.taken.is_some_and(|t| t.date() == taken.date());
            let places = |some: &mut dyn Iterator<Item = &Photo>| -> Vec<(f64, f64)> {
                some.filter_map(|p| p.lat.zip(p.lon)).collect()
            };
            let mut there = places(&mut self.photos.iter().filter(on_day));
            if there.is_empty() {
                there = places(&mut self.photos.iter());
            }
            return match self.home {
                _ if !there.is_empty() => there.iter().any(|at| geo::km(*at, place) < NEAR_KM),
                Some(home) => geo::km(home, place) > 15.0,
                None => true,
            };
        }
        // It doesn't say where. The photo nearest in time may.
        let nearest = self
            .all
            .iter()
            .filter_map(|p| Some((minutes(p.taken?, taken), p.id)))
            .min();
        match nearest {
            Some((apart, id)) if apart <= NEAR_MINUTES => self.own.contains(&id),
            // The person named the days, so everything of them is meant.
            _ => !self.found,
        }
    }
}

/// Where a video was made, as phones write it in the file itself.
fn place(library: &Library, video: &Photo) -> Option<(f64, f64)> {
    let moov = video_info::read(&library.original(video).ok()?)
        .ok()?
        .moov?;
    written_place(&moov)
}

/// The likes of `+32.0853+034.7818+012.000/`, after the name of its field.
fn written_place(moov: &[u8]) -> Option<(f64, f64)> {
    let after = [&b"\xa9xyz"[..], b"location.ISO6709"]
        .iter()
        .find_map(|name| {
            let at = moov.windows(name.len()).position(|w| w == *name)?;
            Some(&moov[at + name.len()..])
        })?;
    let number = |text: &[u8], whole: usize| -> Option<(f64, usize)> {
        let sign = *text.first()?;
        let digits = text[1..]
            .iter()
            .take_while(|b| b.is_ascii_digit() || **b == b'.')
            .count();
        let said = std::str::from_utf8(&text[1..=digits]).ok()?;
        let right = matches!(sign, b'+' | b'-') && said.find('.') == Some(whole);
        let value: f64 = said.parse().ok().filter(|_| right)?;
        Some((if sign == b'-' { -value } else { value }, digits + 1))
    };
    (0..after.len()).find_map(|at| {
        let (lat, size) = number(&after[at..], 2)?;
        let (lon, _) = number(&after[at + size..], 3)?;
        // Nowhere in the sea off Africa: a phone that didn't know.
        (lat.abs() <= 90.0 && lon.abs() <= 180.0 && (lat, lon) != (0.0, 0.0)).then_some((lat, lon))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phones_write_where_a_video_was_made() {
        let android = b"udta\0\0\0\x1e\xa9xyz\0\x12\x15\xc7+35.3387+024.3015/more";
        assert_eq!(written_place(android), Some((35.3387, 24.3015)));
        let iphone = b"com.apple.quicktime.location.ISO6709\0\0com.apple.quicktime.make\
            data\0\0\0\x01\0\0\0\0-33.8688+151.2093+058.000/Apple";
        assert_eq!(written_place(iphone), Some((-33.8688, 151.2093)));
        for nothing in [
            &b"no place +35.3387+024.3015/"[..],
            b"\xa9xyz",
            b"\xa9xyz+",
            b"\xa9xyz+00.0000+000.0000/",
            b"\xa9xyz+35.3387",
        ] {
            assert_eq!(written_place(nothing), None);
        }
    }
}
