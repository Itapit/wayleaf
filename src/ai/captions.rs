//! Writing a trip's captions with the model on this computer: a few a day,
//! with the names of the people in them.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::PathBuf;

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};

use super::choose::{bare, choose, stays, Known};
use super::local::{translated, Local};
use super::names::{self, Faces};
use super::said::Rules;
use super::spell::{self, Called};
use super::voice::{self, Noted, Tone};
use crate::app::App;
use crate::engine::Library;
use crate::jobs::{Event, Handle};
use crate::trips::{By, Trip, TripPhoto};

/// English captions finished by the vision model and waiting for translation.
/// Saved in the trip's folder so stopping a Hebrew job halfway keeps finished work.
/// By what each photo is, not its number: that is another one after a fresh start.
#[derive(Debug, Default, Serialize, Deserialize)]
struct Drafts {
    #[serde(default)]
    english: BTreeMap<String, String>,
    /// What was seen in photos whose caption isn't written yet: who was said
    /// to be in it, and the note.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    notes: BTreeMap<String, (String, String)>,
    /// What names are called in them.
    #[serde(default)]
    called: Called,
    /// While everything is written again: the photos that are done, so that
    /// it goes on from there after a stop.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    again: Option<BTreeSet<String>>,
}

impl Drafts {
    fn load(path: &std::path::Path) -> Self {
        std::fs::read(path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    fn note(&mut self, done: &TripPhoto) {
        self.again
            .get_or_insert_default()
            .insert(done.photo.hash.clone());
    }

    fn save(&self, path: &std::path::Path) -> Result<()> {
        if self.english.is_empty() && self.notes.is_empty() && self.again.is_none() {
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

/// Whether that is a phrase someone could put under a photo.
/// `names` may be in other letters than the language's.
fn is_caption(text: &str, language: &str, names: &[&str]) -> bool {
    let mut text = text.to_string();
    for name in names.iter().flat_map(|n| n.split_whitespace()) {
        text = text.replace(name, "אאא");
    }
    let text = text.as_str();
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
            // A name typed in Hebrew is fine in an English caption.
            hebrew * 2 < letters
        }
}

/// How many of the trip's captions the model is told, so as not to repeat them.
const MANY: usize = 12;

/// The lines that may stand under a photo. The one that is there already only
/// when there is no other.
fn passing(lines: &[String], rules: &Rules, said: &[(i64, String)], now: &str) -> Vec<String> {
    // Small models also like to hand back the examples.
    let examples = [Tone::Smile, Tone::Diary].map(Tone::examples);
    let said: Vec<&str> = said
        .iter()
        .map(|(_, text)| text.as_str())
        .chain(examples.into_iter().flatten().copied())
        .collect();
    let mut good: Vec<String> = Vec::new();
    for line in lines {
        let line = tidy(line);
        if !is_caption(&line, rules.language, &[]) {
            tracing::info!("an answer that is no caption");
        } else if let Some(why) = rules.broken(&line, &said) {
            tracing::info!("a caption that {why}");
        } else if !good.contains(&line) {
            good.push(line);
        }
    }
    if good.iter().any(|l| l != now) {
        good.retain(|l| l != now);
    }
    good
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

pub struct Writer {
    pub app: App,
    pub trip: String,
    pub language: String,
    /// When set, write or rewrite only this one photo's caption.
    pub photo: Option<i64>,
    /// When true, choose again and write again what Wayleaf wrote before. The
    /// person's own words are still never replaced.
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

    fn caption(&self, id: i64, text: String) -> Result<()> {
        self.app.trips.change(&self.trip, None, |trip| {
            // The person may have written something meanwhile.
            if let Some(p) = trip
                .photos_mut()
                .find(|p| p.photo.id == id && !p.missing && self.may_write(p))
            {
                p.caption = text;
                p.caption_by = Some(By::Local);
            }
            Ok(())
        })?;
        self.app.jobs.send(Event::Trip {
            id: self.trip.clone(),
        });
        Ok(())
    }

    /// Whether what is there may be replaced. Only asking for that one photo
    /// replaces words that don't say who wrote them.
    fn may_write(&self, p: &TripPhoto) -> bool {
        match self.photo {
            // The model only looks at photos.
            _ if p.is_video() => false,
            Some(_) => p.caption.is_empty() || p.caption_by != Some(By::You),
            None => !stays(p) && !bare(p),
        }
    }

    /// Whether everything is being written again, and this one is done.
    fn done(&self, drafts: &Drafts, p: &TripPhoto) -> bool {
        let again = drafts.again.as_ref().filter(|_| self.everything_again());
        again.is_some_and(|done| done.contains(&p.photo.hash))
    }

    fn everything_again(&self) -> bool {
        self.rewrite && self.photo.is_none()
    }

    /// The photos to write for, in the order of the trip.
    fn chosen<'a>(&self, trip: &'a Trip, known: &Known, drafts: &Drafts) -> Vec<&'a TripPhoto> {
        let ids: HashSet<i64> = match self.photo {
            Some(id) => [id].into(),
            None => {
                let begun = trip
                    .photos()
                    .filter(|p| drafts.english.contains_key(&p.photo.hash) || self.done(drafts, p))
                    .map(|p| p.photo.id)
                    .collect();
                choose(trip, known, &begun, self.rewrite)
            }
        };
        trip.photos()
            .filter(|p| ids.contains(&p.photo.id) && !p.missing && self.may_write(p))
            .filter(|p| !self.done(drafts, p))
            .collect()
    }

    /// After everything was written again: take away Wayleaf's older captions
    /// on photos that aren't among those worth one now.
    fn clear_others(&self, kept: &HashSet<i64>) -> Result<()> {
        let mut any = false;
        self.app.trips.change(&self.trip, None, |trip| {
            for p in trip.photos_mut() {
                let ours = matches!(p.caption_by, Some(By::Local | By::Facts));
                if ours && !p.missing && !kept.contains(&p.photo.id) {
                    p.caption.clear();
                    p.caption_by = None;
                    any = true;
                }
            }
            Ok(())
        })?;
        if any {
            self.app.jobs.send(Event::Trip {
                id: self.trip.clone(),
            });
        }
        Ok(())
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
        let ids: Vec<i64> = trip.photos().map(|p| p.photo.id).collect();
        let known = Known {
            faces: names::faces(library, trip.photos())?,
            seen: library.seen(&ids),
        };
        let by_way_of_english = translated(&self.language);
        let language = if by_way_of_english {
            "English"
        } else {
            self.language.as_str()
        };
        let drafts_path = self.drafts_path()?;
        let mut drafts = Drafts::load(&drafts_path);
        if !by_way_of_english {
            drafts.english.clear();
        }
        // Everything again, from the start and not after a stop.
        let anew = self.everything_again() && drafts.again.is_none();
        if anew {
            drafts.again = Some(BTreeSet::new());
            drafts.save(&drafts_path)?;
        }
        if by_way_of_english {
            // Writing again asks the caption model anew rather than reusing
            // an older draft.
            if anew {
                drafts.english.clear();
            }
            if let Some(p) = self.photo.and_then(|id| trip.photo(id)) {
                drafts.english.remove(&p.photo.hash);
            }
            // Drop drafts for photos that are no longer in the trip or now have
            // the person's own caption.
            drafts
                .english
                .retain(|hash, _| trip.photos().any(|p| p.photo.hash == *hash && !stays(p)));
            drafts.save(&drafts_path)?;
        }
        let photos = self.chosen(&trip, &known, &drafts);
        let mut written: HashSet<i64> = HashSet::new();

        let need_pen: Vec<&TripPhoto> = photos
            .iter()
            .copied()
            .filter(|p| !drafts.english.contains_key(&p.photo.hash))
            .collect();
        let total = photos.len() as u64;
        let already_drafted = photos.len().saturating_sub(need_pen.len()) as u64;

        let nobody = Faces::default();
        if !need_pen.is_empty() {
            let mut every_name = names::all(library)?;
            let places = trip
                .photos()
                .flat_map(|p| [p.photo.city.clone(), p.photo.country.clone()])
                .flatten()
                .collect();
            // What the trip says so far, in the language the model writes.
            let mut said: Vec<(i64, String)> = trip
                .photos()
                .filter(|p| {
                    !p.caption.is_empty() && !photos.iter().any(|c| c.photo.id == p.photo.id)
                })
                .filter(|p| !self.rewrite || stays(p) || self.done(&drafts, p))
                .filter(|p| !by_way_of_english || is_caption(&p.caption, language, &[]))
                .map(|p| (p.photo.id, p.caption.clone()))
                .collect();
            for p in &photos {
                if let Some(text) = drafts.english.get(&p.photo.hash) {
                    said.push((p.photo.id, text.clone()));
                }
            }
            let pen = pen().await?;
            let names: Vec<&str> = need_pen
                .iter()
                .filter_map(|p| known.faces.get(&p.photo.id))
                .flat_map(|f| f.named.iter().map(|n| n.name.as_str()))
                .collect();
            spell::call(&mut drafts.called, &names, &pen).await?;
            every_name.extend(drafts.called.values().cloned());
            let mut left = total - already_drafted;
            for day in &trip.days {
                let photos: Vec<&TripPhoto> = need_pen
                    .iter()
                    .copied()
                    .filter(|p| day.photos.iter().any(|q| q.photo.id == p.photo.id))
                    .collect();
                // Look at each first, so that the lines are written with the
                // whole day in mind.
                let mut noted: Vec<(&TripPhoto, Faces, String)> = Vec::new();
                for p in photos {
                    job.check()?;
                    job.step("Writing captions on this computer", total - left, total);
                    left -= 1;
                    let faces = known.faces.get(&p.photo.id).unwrap_or(&nobody);
                    let called = spell::as_called(faces, &drafts.called);
                    let who = called.described();
                    if let Some((_, note)) =
                        drafts.notes.get(&p.photo.hash).filter(|(w, _)| *w == who)
                    {
                        noted.push((p, called, note.clone()));
                        continue;
                    }
                    let picture = match picture(library, p) {
                        Ok(jpeg) => jpeg,
                        Err(e) => {
                            tracing::warn!("photo {} has no caption: {e:#}", p.photo.id);
                            continue;
                        }
                    };
                    // Room to spare: one that is cut off doesn't count.
                    let note = pen.ask(&voice::look(&called), &picture, 300, 0.2).await?;
                    let note = note.trim().to_string();
                    if note.is_empty() {
                        tracing::info!("nothing was seen in a photo");
                        continue;
                    }
                    drafts
                        .notes
                        .insert(p.photo.hash.clone(), (who, note.clone()));
                    drafts.save(&drafts_path)?;
                    noted.push((p, called, note));
                }
                // That day's own ones last, where the model is told them.
                said.sort_by_key(|(id, _)| day.photos.iter().any(|q| q.photo.id == *id));
                for tone in [Tone::Smile, Tone::Diary] {
                    let mut open: Vec<_> = noted
                        .iter()
                        .filter(|(_, faces, _)| Tone::of(faces) == tone)
                        .collect();
                    // Asked again, a model mostly does better.
                    for warmth in [0.8, 0.9, 1.0] {
                        if open.is_empty() {
                            break;
                        }
                        job.check()?;
                        let photos: Vec<Noted> = open
                            .iter()
                            .map(|(_, faces, note)| Noted { faces, note })
                            .collect();
                        // A good joke comes back every day if it may. The
                        // last few are enough to tell the model, and all of
                        // them are checked below.
                        let before = &said[said.len().saturating_sub(MANY)..];
                        let before: Vec<&str> = before.iter().map(|(_, t)| t.as_str()).collect();
                        let words = voice::lines(tone, language, &photos, &before);
                        let answer = pen.list(words, voice::most(open.len()), warmth).await?;
                        let mut still = Vec::new();
                        for (one, lines) in open.iter().zip(voice::read(&answer, open.len())) {
                            let (p, called, note) = *one;
                            let rules = Rules {
                                language,
                                faces: called,
                                names: &every_name,
                                places: &places,
                            };
                            let good = passing(&lines, &rules, &said, &p.caption);
                            // Even one alone may claim what isn't there, but
                            // there is nothing to choose it over.
                            let text = if good.len() > 1 {
                                let answer = pen.say(voice::pick(note, &good), 4, 0.0).await?;
                                voice::picked(&answer, &good)
                            } else {
                                good.into_iter().next()
                            };
                            let Some(text) = text else {
                                still.push(*one);
                                continue;
                            };
                            said.push((p.photo.id, text.clone()));
                            drafts.notes.remove(&p.photo.hash);
                            if by_way_of_english {
                                drafts.english.insert(p.photo.hash.clone(), text);
                            } else {
                                let faces = known.faces.get(&p.photo.id).unwrap_or(&nobody);
                                self.caption(
                                    p.photo.id,
                                    spell::as_typed(&text, faces, &drafts.called),
                                )?;
                                written.insert(p.photo.id);
                                if self.everything_again() {
                                    drafts.note(p);
                                }
                            }
                            drafts.save(&drafts_path)?;
                        }
                        open = still;
                    }
                    // No caption is better than a poor one.
                    for (p, _, _) in open {
                        drafts.notes.remove(&p.photo.hash);
                    }
                }
            }
            drafts.notes.clear();
            drafts.save(&drafts_path)?;
            drop(pen);
        }

        let to_translate: Vec<(&TripPhoto, String)> = photos
            .iter()
            .filter_map(|p| Some((*p, drafts.english.get(&p.photo.hash).cloned()?)))
            .collect();
        if !to_translate.is_empty() {
            let tongue = tongue().await?;
            let mut in_hebrew = BTreeMap::new();
            let total = to_translate.len() as u64;
            for (i, (p, text)) in to_translate.into_iter().enumerate() {
                job.check()?;
                let step = format!("Translating captions into {}", self.language);
                job.step(&step, i as u64, total);
                let faces = known.faces.get(&p.photo.id).unwrap_or(&nobody);
                let new = spell::translate(
                    &text,
                    &self.language,
                    faces,
                    &drafts.called,
                    &mut in_hebrew,
                    &tongue,
                )
                .await?
                .map(|t| tidy(&t))
                .unwrap_or_default();
                drafts.english.remove(&p.photo.hash);
                let names: Vec<&str> = faces.named.iter().map(|n| n.name.as_str()).collect();
                if is_caption(&new, &self.language, &names) {
                    self.caption(p.photo.id, new)?;
                    written.insert(p.photo.id);
                    if self.everything_again() {
                        drafts.note(p);
                    }
                } else {
                    tracing::info!("an answer that is no translation");
                }
                drafts.save(&drafts_path)?;
            }
        }
        if self.everything_again() {
            let mut kept = written.clone();
            kept.extend(
                trip.photos()
                    .filter(|p| self.done(&drafts, p))
                    .map(|p| p.photo.id),
            );
            self.clear_others(&kept)?;
            drafts.again = None;
            drafts.save(&drafts_path)?;
        }
        if self.photo.is_some() && written.is_empty() {
            bail!("Wayleaf found no good caption for this photo. Try again, or write your own");
        }
        Ok(written.len())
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
    fn the_examples_and_what_was_said_never_come_back() {
        let rules = Rules {
            language: "English",
            faces: &Faces::default(),
            names: &BTreeSet::new(),
            places: &BTreeSet::new(),
        };
        let lines = [
            "There we were, shoes in hand and in no hurry to put them on.",
            "We rowed home under an orange sky.",
            "We had the whole beach to ourselves.",
        ]
        .map(String::from);
        let said = [(1, "We rowed home under a red and orange sky".to_string())];
        let only = ["We had the whole beach to ourselves"];
        assert_eq!(passing(&lines, &rules, &said, ""), only);
        // What stands there now is only kept when there is nothing else.
        assert_eq!(passing(&lines[2..], &rules, &said, only[0]), only);
    }

    #[test]
    fn what_a_small_model_says_that_is_no_caption() {
        for good in [
            "Morning at the beach with umbrellas on the sand",
            "Four bowls of green and purple on a wooden table",
            "White boats on a calm sea, with an island far behind",
        ] {
            assert!(is_caption(good, "English", &[]), "{good}");
            assert!(!is_caption(good, "Hebrew", &[]), "{good}");
        }
        assert!(is_caption("שמשיות צבעוניות על החול", "Hebrew", &[]));
        assert!(is_caption("Dana אוכלת גלידה", "Hebrew", &["Dana"]));
        assert!(is_caption("דנה eats an ice cream", "English", &[]));
        for bad in [
            "",
            ":[{",
            "Chania, 13.07.2023, 13:00",
            "calm sea, beach umbrellas, sun, blue sky",
            "Chania, Greece, afternoon, buildings, sun, calm, sea",
            "sailboats",
            "The user wants a single English caption for the provided travel photo",
        ] {
            assert!(!is_caption(bad, "English", &[]), "{bad}");
        }
    }
}
