//! Writing a trip's captions and day texts, with the model on this computer,
//! with Claude, or with no model at all.

use std::io::Write;

use anyhow::{bail, Context, Result};
use chrono::{NaiveDate, NaiveDateTime, Timelike};
use serde::Deserialize;

use super::claude::{Claude, Sent};
use super::local::Local;
use crate::app::App;
use crate::engine::{Library, Seen};
use crate::jobs::{Event, Handle};
use crate::trips::{By, Style, Trip, TripPhoto};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum With {
    Local,
    Claude,
    Facts,
}

/// The most photos in one request to Claude.
const AT_ONCE: usize = 8;

pub fn part_of_day(taken: NaiveDateTime) -> &'static str {
    match taken.hour() {
        5..=10 => "in the morning",
        11..=13 => "around midday",
        14..=17 => "in the afternoon",
        18..=21 => "in the evening",
        _ => "at night",
    }
}

fn about(p: &TripPhoto) -> String {
    let place = p.photo.city.as_deref();
    let when = p.photo.taken.map(part_of_day);
    match (place, when) {
        (Some(place), Some(when)) => format!("{place}, {when}"),
        (Some(place), None) => place.to_string(),
        (None, Some(when)) => when.to_string(),
        (None, None) => "no place or time known".into(),
    }
}

fn rules(style: Style, language: &str) -> String {
    let voice = match style {
        Style::Trek => "It was a trek. Plain and physical: ground, weather, light, effort.",
        Style::Beach => "It was a slow time by the sea. Calm and short.",
        Style::City => "It was a city trip. Specific about streets, buildings and food.",
        Style::Road => "It was a road trip. A sense of moving on.",
        Style::Classic => "Warm and plain.",
    };
    format!(
        "You write captions for someone's own trip journal, in {language}. {voice} \
         Say what is in the photo in 4 to 12 words, the way a friend would write it under a picture in an album. \
         Only what can be seen, or what you are told about place and time. \
         Never guess names, feelings, relationships, ages or where people are from. \
         Never begin with \"A photo of\", \"This image\" or the like. No hashtags, no emoji, no quotation marks, no dashes."
    )
}

/// A caption as it should be, or nothing if it isn't one.
pub fn tidy(text: &str) -> String {
    let mut text = text
        .trim()
        .trim_matches(['"', '“', '”', '\'', '*', '#'])
        .replace(['\n', '\r'], " ")
        .replace(" — ", ", ")
        .replace(" – ", ", ")
        .replace('—', ", ");
    for start in [
        "A photo of ",
        "Photo of ",
        "An image of ",
        "The image shows ",
        "This image shows ",
        "A picture of ",
    ] {
        if let Some(rest) = text.strip_prefix(start) {
            let mut letters = rest.chars();
            text = letters
                .next()
                .map(|c| c.to_uppercase().chain(letters).collect())
                .unwrap_or_default();
            break;
        }
    }
    let text = text.trim().trim_end_matches('.').trim_end();
    // Too long for a caption is a model that lost its way.
    if text.chars().count() > 160 {
        String::new()
    } else {
        text.to_string()
    }
}

/// The words for a photo from facts alone. `None` when they'd say nothing.
pub fn from_facts(p: &TripPhoto, seen: Option<&Seen>) -> Option<String> {
    let thing = seen.and_then(|s| {
        let scene = match s.scene.as_deref()? {
            "sunset" => "Sunset",
            "beach" => "The beach",
            "waterfall" => "A waterfall",
            "snow" => "Snow",
            "night_lights" => "Lights",
            "temple" => "A temple",
            "museum" => "A museum",
            "mountains" => "Mountains",
            _ => return None,
        };
        Some(scene)
    });
    let place = p.photo.city.as_deref();
    let when = p.photo.taken.map(part_of_day);
    match (thing, place, when) {
        (Some("Sunset"), Some(place), _) => Some(format!("Sunset, {place}")),
        (Some(thing), Some(place), Some(when)) => Some(format!("{thing} {when}, {place}")),
        (Some(thing), None, Some(when)) => Some(format!("{thing} {when}")),
        (None, Some(place), Some(when)) => Some(format!("{place} {when}")),
        _ => None,
    }
}

/// The photo as a model gets it: cut as the person cut it, small, and drawn
/// anew, so nothing of the original file but its picture is left.
pub fn picture(library: &Library, p: &TripPhoto) -> Result<Vec<u8>> {
    let small = library.thumb(&p.photo, smriti::services::thumbnail::ThumbnailSize::Large)?;
    let mut image = image::open(small).context("That photo can't be opened")?;
    if let Some(c) = p.crop {
        let (w, h) = (image.width() as f64, image.height() as f64);
        image = image.crop_imm(
            (c.x * w) as u32,
            (c.y * h) as u32,
            ((c.w * w) as u32).max(1),
            ((c.h * h) as u32).max(1),
        );
    }
    let mut out = std::io::Cursor::new(Vec::new());
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 82)
        .encode_image(&image.to_rgb8())?;
    Ok(out.into_inner())
}

/// Photos that may get a caption: nobody's own words are ever replaced.
fn open(p: &TripPhoto) -> bool {
    !p.missing && (p.caption.is_empty() || p.caption_by != Some(By::You))
}

/// Which photos Claude may see: only with leave for this trip, and only
/// those approved one by one.
pub fn approved(trip: &Trip) -> Vec<&TripPhoto> {
    if !trip.external.allowed {
        return Vec::new();
    }
    trip.photos()
        .filter(|p| trip.external.approved.contains(&p.photo.id))
        .collect()
}

pub struct Writer {
    pub app: App,
    pub trip: String,
    pub language: String,
}

impl Writer {
    fn caption(&self, id: i64, text: String, by: By) -> Result<()> {
        if text.is_empty() {
            return Ok(());
        }
        self.app.trips.change(&self.trip, None, |trip| {
            if let Some(p) = trip.photos_mut().find(|p| p.photo.id == id && open(p)) {
                p.caption = text;
                p.caption_by = Some(by);
            }
            Ok(())
        })?;
        self.app.jobs.send(Event::Trip {
            id: self.trip.clone(),
        });
        Ok(())
    }

    fn day(&self, date: NaiveDate, text: String) -> Result<()> {
        if text.is_empty() {
            return Ok(());
        }
        self.app.trips.change(&self.trip, None, |trip| {
            if let Some(day) = trip.days.iter_mut().find(|d| d.date == date && !d.yours) {
                day.text = text;
                // Kept through later changes, like words of one's own.
                day.yours = true;
            }
            Ok(())
        })?;
        self.app.jobs.send(Event::Trip {
            id: self.trip.clone(),
        });
        Ok(())
    }

    pub fn with_facts(&self, library: &Library) -> Result<usize> {
        let trip = self.app.trips.load(&self.trip)?;
        let ids: Vec<i64> = trip.photos().map(|p| p.photo.id).collect();
        let seen = library.seen(&ids);
        let mut n = 0;
        let mut before = String::new();
        for p in trip.photos().filter(|p| p.caption.is_empty()) {
            // The same words under four photos in a row say it once.
            match from_facts(p, seen.get(&p.photo.id)) {
                Some(text) if text != before => {
                    self.caption(p.photo.id, text.clone(), By::Facts)?;
                    before = text;
                    n += 1;
                }
                _ => {}
            }
        }
        Ok(n)
    }

    pub async fn with_local(
        &self,
        library: &Library,
        model: &Local,
        job: &Handle,
    ) -> Result<usize> {
        let trip = self.app.trips.load(&self.trip)?;
        let rules = rules(trip.told_as(), &self.language);
        let photos: Vec<&TripPhoto> = trip.photos().filter(|p| open(p)).collect();
        let total = photos.len() as u64;
        let mut n = 0;
        for (i, p) in photos.into_iter().enumerate() {
            job.check()?;
            job.step("Writing captions on this computer", i as u64, total);
            let picture = match picture(library, p) {
                Ok(jpeg) => jpeg,
                Err(e) => {
                    tracing::warn!("photo {} has no caption: {e:#}", p.photo.id);
                    continue;
                }
            };
            let words = format!("Taken in: {}.\nWrite its caption.", about(p));
            let text = tidy(&model.ask(&rules, &words, Some(&picture), 80).await?);
            n += usize::from(!text.is_empty());
            self.caption(p.photo.id, text, By::Local)?;
        }
        let trip = self.app.trips.load(&self.trip)?;
        for day in trip
            .days
            .iter()
            .filter(|d| !d.yours && !d.photos.is_empty())
        {
            job.check()?;
            job.step("Writing the days", total, total);
            let captions: Vec<&str> = day
                .photos
                .iter()
                .map(|p| p.caption.as_str())
                .filter(|c| !c.is_empty())
                .collect();
            if captions.len() < 2 {
                continue;
            }
            let rules = format!(
                "You write a trip journal in {}. Using only the facts given, write one or two short sentences about the day, \
                 in the past tense, starting with what happened first. Invent nothing: no feelings, no weather, no people that aren't mentioned. No dashes.",
                self.language
            );
            let words = format!(
                "Day: {}. {}\nPhotos in order:\n- {}",
                if day.title.is_empty() {
                    "no place known"
                } else {
                    &day.title
                },
                day.text,
                captions.join("\n- ")
            );
            let text = model.ask(&rules, &words, None, 160).await?;
            let text = text.trim().replace('—', ",");
            if text.chars().count() <= 500 {
                self.day(day.date, text)?;
            }
        }
        Ok(n)
    }

    pub async fn with_claude(
        &self,
        library: &Library,
        claude: &Claude,
        job: &Handle,
    ) -> Result<usize> {
        let trip = self.app.trips.load(&self.trip)?;
        let allowed: Vec<i64> = approved(&trip).iter().map(|p| p.photo.id).collect();
        if allowed.is_empty() {
            bail!("Approve the photos Claude may see first");
        }
        let rules = rules(trip.told_as(), &self.language);
        let total = allowed.len() as u64;
        let (mut done, mut n) = (0, 0);
        for day in &trip.days {
            let photos: Vec<&TripPhoto> = day
                .photos
                .iter()
                .filter(|p| allowed.contains(&p.photo.id) && open(p))
                .collect();
            for group in photos.chunks(AT_ONCE) {
                job.check()?;
                job.step("Claude is writing captions", done, total);
                // Asked again right before each request: leave can be taken
                // back while this runs.
                let now = self.app.trips.load(&self.trip)?;
                let still: Vec<i64> = approved(&now).iter().map(|p| p.photo.id).collect();
                let group: Vec<&TripPhoto> = group
                    .iter()
                    .copied()
                    .filter(|p| still.contains(&p.photo.id))
                    .collect();
                if group.is_empty() {
                    continue;
                }
                let mut sent = Vec::with_capacity(group.len());
                for p in &group {
                    sent.push(Sent {
                        jpeg: picture(library, p)?,
                        about: about(p),
                    });
                }
                self.log(&group, &sent)?;
                let about_day = if day.title.is_empty() {
                    "One day of the trip.".to_string()
                } else {
                    format!("The day: {}.", day.title)
                };
                let words = claude.write(&rules, &about_day, &sent).await?;
                for (p, text) in group.iter().zip(&words.captions) {
                    let text = tidy(text);
                    n += usize::from(!text.is_empty());
                    self.caption(p.photo.id, text, By::Claude)?;
                }
                if !day.yours {
                    self.day(day.date, words.story.trim().replace(" — ", ", "))?;
                }
                done += group.len() as u64;
            }
        }
        Ok(n)
    }

    /// What left this computer, kept with the trip for the person to read.
    fn log(&self, photos: &[&TripPhoto], sent: &[Sent]) -> Result<()> {
        let file = self
            .app
            .trips
            .folder(&self.trip)?
            .join("sent-to-claude.txt");
        let mut out = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(file)?;
        let now = chrono::Local::now().format("%Y-%m-%d %H:%M");
        for (p, s) in photos.iter().zip(sent) {
            writeln!(
                out,
                "{now}  {}  as a {} KB copy, with the words \"{}\"",
                p.photo.path,
                s.jpeg.len() / 1000,
                s.about
            )?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn captions_are_tidied() {
        assert_eq!(
            tidy("\"A photo of two boats in the harbour.\""),
            "Two boats in the harbour"
        );
        assert_eq!(tidy("White walls — blue doors"), "White walls, blue doors");
        assert_eq!(tidy(&"very ".repeat(60)), "");
        assert_eq!(tidy("שביל בין העצים."), "שביל בין העצים");
    }
}
