//! Writing a trip's captions and day texts, with the model on this computer,
//! with Claude, or with no model at all.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::PathBuf;

use anyhow::{bail, Context, Result};
use chrono::{NaiveDate, NaiveDateTime, Timelike};
use serde::{Deserialize, Serialize};

use super::claude::{Claude, Sent};
use super::local::{translated, Local};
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

/// English captions finished by the vision model and waiting for translation.
/// Saved in the trip's folder so stopping a Hebrew job halfway keeps finished work.
/// By what each photo is, not its number: that is another one after a fresh start.
#[derive(Debug, Default, Serialize, Deserialize)]
struct Drafts {
    #[serde(default)]
    english: BTreeMap<String, String>,
}

impl Drafts {
    fn load(path: &std::path::Path) -> Self {
        std::fs::read(path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    fn save(&self, path: &std::path::Path) -> Result<()> {
        if self.english.is_empty() {
            let _ = std::fs::remove_file(path);
            return Ok(());
        }
        let bytes = serde_json::to_vec_pretty(self)?;
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, &bytes)?;
        std::fs::rename(&tmp, path)?;
        Ok(())
    }
}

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

/// What the small model is asked. It does best with one plain question, and
/// makes things up when told more than it can see.
fn question(language: &str) -> String {
    let example = match language {
        "Hebrew" => "סירות קטנות עוגנות מול הבתים הצבעוניים",
        "French" => "Petits bateaux amarrés devant les maisons colorées",
        "German" => "Kleine Boote liegen vor den bunten Häusern",
        "Spanish" => "Barcas pequeñas frente a las casas de colores",
        _ => "Small boats moored in front of the colourful houses",
    };
    format!(
        "Write one caption in {language} for this travel photo: a single phrase of 5 to 12 words saying what is in it, \
         like \"{example}\". Only what you see. Answer with the caption alone, in {language}."
    )
}

/// Whether that is a phrase someone could put under a photo.
fn is_caption(text: &str, language: &str) -> bool {
    let words = text.split_whitespace().count();
    let letters = text.chars().filter(|c| c.is_alphabetic()).count();
    let hebrew = text.chars().filter(|c| ('א'..='ת').contains(c)).count();
    let digits = text.chars().filter(|c| c.is_ascii_digit()).count();
    let commas = text.matches([',', '،']).count();
    (3..=22).contains(&words)
        && !text.contains(['[', ']', '{', '}', '<', '>', '|', '\\', '/', ':', '_', '='])
        && digits <= 2
        && letters * 10 >= text.chars().filter(|c| !c.is_whitespace()).count() * 8
        // "Beach, umbrellas, sun, sea" is a list of tags.
        && (commas < 2 || words >= commas * 5)
        // Talk about the task rather than the photo.
        && !["the user", "caption", "travel photo"].iter().any(|t| text.to_lowercase().contains(t))
        && if language == "Hebrew" {
            hebrew * 10 >= letters * 8
        } else {
            hebrew == 0
        }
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

/// Whether the photo already has a caption written by a model.
fn has_model_caption(p: &TripPhoto) -> bool {
    !p.caption.is_empty() && matches!(p.caption_by, Some(By::Local | By::Claude))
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
    /// When set, write or rewrite only this one photo's caption.
    pub photo: Option<i64>,
    /// When true, also rewrite photos that already have a model-written caption.
    /// The person's own words are still never replaced.
    pub rewrite: bool,
}

impl Writer {
    fn drafts_path(&self) -> Result<PathBuf> {
        Ok(self
            .app
            .trips
            .folder(&self.trip)?
            .join("caption-drafts.json"))
    }

    /// Whether this photo should be captioned in the current run.
    fn wants(&self, p: &TripPhoto, with: With) -> bool {
        if !open(p) {
            return false;
        }
        if let Some(target) = self.photo {
            return p.photo.id == target;
        }
        if self.rewrite {
            return true;
        }
        match with {
            With::Facts => p.caption.is_empty(),
            With::Local => !has_model_caption(p),
            With::Claude => p.caption.is_empty() || p.caption_by != Some(By::Claude),
        }
    }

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
        for p in trip.photos().filter(|p| self.wants(p, With::Facts)) {
            // The same words under four photos in a row say it once.
            match from_facts(p, seen.get(&p.photo.id)) {
                Some(text) if self.photo.is_some() || text != before => {
                    self.caption(p.photo.id, text.clone(), By::Facts)?;
                    before = text;
                    n += 1;
                }
                _ => {}
            }
        }
        Ok(n)
    }

    /// `pen` starts the vision model only if there are photos without a draft,
    /// and is dropped before `tongue` starts the translator: few computers have
    /// the memory for both.
    pub async fn with_local(
        &self,
        library: &Library,
        pen: impl AsyncFnOnce() -> Result<Local>,
        tongue: impl AsyncFnOnce() -> Result<Local>,
        job: &Handle,
    ) -> Result<usize> {
        let trip = self.app.trips.load(&self.trip)?;
        let photos: Vec<&TripPhoto> = trip
            .photos()
            .filter(|p| self.wants(p, With::Local))
            .collect();
        if photos.is_empty() {
            return Ok(0);
        }
        let by_way_of_english = translated(&self.language);
        let language = if by_way_of_english {
            "English"
        } else {
            self.language.as_str()
        };
        let words = question(language);
        let drafts_path = self.drafts_path()?;
        let mut drafts = if by_way_of_english {
            Drafts::load(&drafts_path)
        } else {
            Drafts::default()
        };
        if by_way_of_english {
            // Rewriting or regenerating asks the vision model anew rather than
            // reusing an older draft.
            if self.rewrite || self.photo.is_some() {
                for p in &photos {
                    drafts.english.remove(&p.photo.hash);
                }
            }
            // Drop drafts for photos that are no longer in the trip or now have
            // the person's own caption.
            drafts
                .english
                .retain(|hash, _| trip.photos().any(|p| p.photo.hash == *hash && open(p)));
            drafts.save(&drafts_path)?;
        }

        let need_pen: Vec<&TripPhoto> = if by_way_of_english {
            photos
                .iter()
                .copied()
                .filter(|p| !drafts.english.contains_key(&p.photo.hash))
                .collect()
        } else {
            photos.clone()
        };

        let total = photos.len() as u64;
        let already_drafted = photos.len().saturating_sub(need_pen.len()) as u64;
        let mut n = 0;

        if !need_pen.is_empty() {
            let pen = pen().await?;
            for (i, p) in need_pen.into_iter().enumerate() {
                job.check()?;
                job.step(
                    "Writing captions on this computer",
                    already_drafted + i as u64,
                    total,
                );
                let picture = match picture(library, p) {
                    Ok(jpeg) => jpeg,
                    Err(e) => {
                        tracing::warn!("photo {} has no caption: {e:#}", p.photo.id);
                        continue;
                    }
                };
                // A small model now and then answers with a list, a code or in
                // another language. Asked again it mostly doesn't; else, facts.
                // When rewriting an existing caption, start a little warmer so
                // it tries a fresh phrasing.
                let warmths = if !p.caption.is_empty() && (self.photo.is_some() || self.rewrite) {
                    [0.6, 0.85]
                } else {
                    [0.2, 0.7]
                };
                let mut text = String::new();
                for (attempt, warmth) in warmths.into_iter().enumerate() {
                    let said = tidy(&pen.ask(&words, &picture, 60, warmth).await?);
                    if is_caption(&said, language) {
                        // If rewriting and the first attempt repeated the old
                        // caption verbatim, give the warmer second try a chance.
                        if attempt == 0
                            && !p.caption.is_empty()
                            && (self.photo.is_some() || self.rewrite)
                            && said == p.caption
                        {
                            text = said;
                            continue;
                        }
                        text = said;
                        break;
                    }
                    tracing::info!("not a caption: {said}");
                }
                if text.is_empty() {
                    self.caption_from_facts(library, p)?;
                } else if by_way_of_english {
                    drafts.english.insert(p.photo.hash.clone(), text);
                    drafts.save(&drafts_path)?;
                } else {
                    n += 1;
                    self.caption(p.photo.id, text, By::Local)?;
                }
            }
            drop(pen);
        }

        if !by_way_of_english {
            return Ok(n);
        }

        let to_translate: Vec<(&TripPhoto, String)> = photos
            .into_iter()
            .filter_map(|p| {
                drafts
                    .english
                    .get(&p.photo.hash)
                    .cloned()
                    .map(|text| (p, text))
            })
            .collect();
        if to_translate.is_empty() {
            return Ok(n);
        }

        let tongue = tongue().await?;
        let total = to_translate.len() as u64;
        for (i, (p, text)) in to_translate.into_iter().enumerate() {
            job.check()?;
            let step = format!("Translating captions into {}", self.language);
            job.step(&step, i as u64, total);
            let said = tidy(&tongue.translate(&text, &self.language).await?);
            drafts.english.remove(&p.photo.hash);
            drafts.save(&drafts_path)?;
            if is_caption(&said, &self.language) {
                n += 1;
                self.caption(p.photo.id, said, By::Local)?;
            } else {
                tracing::info!("not a translation of \"{text}\": {said}");
                self.caption_from_facts(library, p)?;
            }
        }
        Ok(n)
    }

    fn caption_from_facts(&self, library: &Library, p: &TripPhoto) -> Result<()> {
        let seen = library.seen(&[p.photo.id]);
        match from_facts(p, seen.get(&p.photo.id)) {
            Some(facts) => self.caption(p.photo.id, facts, By::Facts),
            None => Ok(()),
        }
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
        if let Some(target) = self.photo {
            if !allowed.contains(&target) {
                bail!("Approve this photo for Claude first");
            }
        }
        let rules = rules(trip.told_as(), &self.language);
        let eligible: Vec<i64> = trip
            .photos()
            .filter(|p| allowed.contains(&p.photo.id) && self.wants(p, With::Claude))
            .map(|p| p.photo.id)
            .collect();
        let total = eligible.len() as u64;
        if total == 0 {
            return Ok(0);
        }
        let (mut done, mut n) = (0, 0);
        for day in &trip.days {
            let photos: Vec<&TripPhoto> = day
                .photos
                .iter()
                .filter(|p| eligible.contains(&p.photo.id))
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
                if self.photo.is_none() && !day.yours {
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

    #[test]
    fn what_a_small_model_says_that_is_no_caption() {
        for good in [
            "Morning at the beach with umbrellas on the sand",
            "Four bowls of green and purple on a wooden table",
            "White boats on a calm sea, with an island far behind",
        ] {
            assert!(is_caption(good, "English"), "{good}");
            assert!(!is_caption(good, "Hebrew"), "{good}");
        }
        assert!(is_caption("שמשיות צבעוניות על החול", "Hebrew"));
        for bad in [
            "",
            ":[{",
            "Chania, 13.07.2023, 13:00",
            "calm sea, beach umbrellas, sun, blue sky",
            "Chania, Greece, afternoon, buildings, sun, calm, sea",
            "sailboats",
            "The user wants a single English caption for the provided travel photo",
        ] {
            assert!(!is_caption(bad, "English"), "{bad}");
        }
    }
}
