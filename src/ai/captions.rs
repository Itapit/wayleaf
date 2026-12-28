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
        if self.english.is_empty() && self.again.is_none() {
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

/// What the model is asked. Told more than this, small ones make things up.
/// `said` are the captions already on that day.
fn question(language: &str, faces: &Faces, said: &[&str]) -> String {
    let who = if faces.named.is_empty() {
        "Nobody in it is known by name, so don't name anyone.".to_string()
    } else {
        format!(
            "People in it: {}. Use their names, and call nobody else by a name.",
            faces.described()
        )
    };
    let before = if said.is_empty() {
        String::new()
    } else {
        format!(
            "\nAlready written for this day:\n- {}\nSay something different, in other words.",
            said.join("\n- ")
        )
    };
    format!(
        "Write the caption for this photo in a family's travel album, in {language}: one short, plain sentence of \
         4 to 14 words about what is happening.\n\
         {who}\n\
         The page already says where and when, so leave out the place, the date and the weather.\n\
         Say only what you can clearly see. No guesses about feelings or how people are related.\
         {before}\n\
         Answer with the caption alone."
    )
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
            // Writing again asks the vision model anew rather than reusing an
            // older draft.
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
            // What each day says so far, in the language the model writes.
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
                let day = trip
                    .days
                    .iter()
                    .find(|d| d.photos.iter().any(|q| q.photo.id == p.photo.id));
                let today: Vec<&str> = said
                    .iter()
                    .filter(|(id, _)| {
                        day.is_some_and(|d| d.photos.iter().any(|q| q.photo.id == *id))
                    })
                    .map(|(_, text)| text.as_str())
                    .collect();
                let faces = known.faces.get(&p.photo.id).unwrap_or(&nobody);
                let called = spell::as_called(faces, &drafts.called);
                let rules = Rules {
                    language,
                    faces: &called,
                    names: &every_name,
                    places: &places,
                };
                let words = question(language, &called, &today);
                let mut text = String::new();
                // Asked again, a model mostly does better. When there is a
                // caption already, start a little warmer for a fresh one.
                let warmths = if p.caption.is_empty() {
                    [0.2, 0.6, 0.9]
                } else {
                    [0.6, 0.8, 0.95]
                };
                for warmth in warmths {
                    let new = tidy(&pen.ask(&words, &picture, 60, warmth).await?);
                    if !is_caption(&new, language, &[]) {
                        tracing::info!("an answer that is no caption");
                    } else if let Some(why) = rules.broken(&new, &today) {
                        tracing::info!("a caption that {why}");
                    } else {
                        let same = new == p.caption;
                        text = new;
                        if !same {
                            break;
                        }
                    }
                }
                // No caption is better than a poor one.
                if text.is_empty() {
                    continue;
                }
                said.push((p.photo.id, text.clone()));
                if by_way_of_english {
                    drafts.english.insert(p.photo.hash.clone(), text);
                    drafts.save(&drafts_path)?;
                } else {
                    self.caption(p.photo.id, spell::as_typed(&text, faces, &drafts.called))?;
                    written.insert(p.photo.id);
                    if self.everything_again() {
                        drafts.note(p);
                        drafts.save(&drafts_path)?;
                    }
                }
            }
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
