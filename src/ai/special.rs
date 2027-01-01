//! Finding what was special in a trip, and the headings of its page. The
//! model says what is in each photo, whether the thing that kept turning up
//! is a story, and writes the words. Counting, colours and the page itself
//! are done by rule (`story/special.rs`, `site/design.rs`).

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use anyhow::Result;
use sha2::{Digest, Sha256};

use super::captions::{picture, tidy};
use super::local::{translated, Local};
use super::names::{self, Faces};
use super::said::Rules;
use super::spell::{self, Called};
use super::voice;
use crate::app::App;
use crate::jobs::{Event, Handle};
use crate::site::design::{self, Template};
use crate::story;
use crate::story::special::{self, Joke, Special};
use crate::trips::{By, Day, Trip, TripPhoto};

const THINGS: &str = "Answer in two lines.\n\
    First line: one short, plain sentence that says what is happening in this photo, or what an animal or person in it \
    is doing and how they look. Only what you can clearly see.\n\
    Second line: up to 6 things that can clearly be seen, the most noticeable first. For each, the simplest everyday \
    word, singular, one or two words: \"dog\", not \"golden retriever\". Animals, food, vehicles, objects, buildings and \
    nature. The words alone, separated by commas.";

/// Shown to the model for their tone. It likes to hand them back, and then
/// they don't count.
const TWISTS: [&str; 3] = [
    "The goats had other plans",
    "Nobody had invited the seagulls",
    "We came for the museums, the cats disagreed",
];
const TITLES: [(&str, &str); 3] = [
    (
        "A seagull stares at a plate of fries",
        "Saw the fries first",
    ),
    ("A seagull stands on a sign by the gate", "Head of security"),
    (
        "A seagull with messy feathers in the wind",
        "Not a morning person",
    ),
];
const HEADLINES: [&str; 3] = [
    "Four ice creams before noon",
    "The day it never stopped raining",
    "Up the tower, slowly",
];

/// Portraits that get a title.
const MOST_TITLES: usize = 10;

pub struct Finder {
    pub app: App,
    pub trip: String,
    pub language: String,
    /// Everything again, also what was found before.
    pub again: bool,
}

impl Finder {
    fn folder(&self) -> Result<PathBuf> {
        self.app.trips.folder(&self.trip)
    }

    /// What the words are made from. While it is the same, they stay.
    fn about(&self, trip: &Trip) -> String {
        let mut of = Sha256::new();
        of.update(&self.language);
        for day in &trip.days {
            of.update(day.date.to_string());
            for p in &day.photos {
                of.update(&p.photo.hash);
            }
        }
        of.finalize()[..8]
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect()
    }

    fn change(&self, change: impl FnOnce(&mut Trip)) -> Result<()> {
        self.app.trips.change(&self.trip, None, |trip| {
            change(trip);
            Ok(())
        })?;
        self.app.jobs.send(Event::Trip {
            id: self.trip.clone(),
        });
        Ok(())
    }

    /// `pen` and `tongue` are started only when they are needed, and never
    /// at the same time: few computers have the memory for both.
    pub async fn with_local(
        &self,
        pen: impl AsyncFnOnce() -> Result<Local>,
        tongue: impl AsyncFnOnce() -> Result<Local>,
        job: &Handle,
    ) -> Result<()> {
        let trip = self.app.trips.load(&self.trip)?;
        let folder = self.folder()?;
        let mut special = Special::load(&folder);
        special::forget_others(&trip, &mut special);
        let about = self.about(&trip);
        if trip.stills().next().is_none() {
            return Ok(());
        }
        if self.again || special.asked != about {
            let pen = pen().await?;
            self.find(&trip, &mut special, &pen, job).await?;
            special.asked = about;
            self.keep(&special)?;
            drop(pen);
        }
        if !special.english.is_empty() {
            let tongue = tongue().await?;
            self.translate(&mut special, &tongue, job).await?;
        }
        Ok(())
    }

    /// Keep what was found. How the site looks, and the line that stands on it,
    /// are written elsewhere and maybe meanwhile.
    fn keep(&self, special: &Special) -> Result<()> {
        let folder = self.folder()?;
        let mut special = special.clone();
        let now = Special::load(&folder);
        (special.used, special.wrote) = (now.used, now.wrote);
        special.save(&folder)
    }

    async fn find(
        &self,
        trip: &Trip,
        special: &mut Special,
        pen: &Local,
        job: &Handle,
    ) -> Result<()> {
        self.look(&some_of(trip), special, pen, job).await?;
        job.check()?;
        job.step("Writing the headings", 0, 0);
        special.english.clear();
        special.joke = None;
        for again in special::again(trip, special).into_iter().take(3) {
            let ask = story_or_not(trip, special, &again);
            let said = pen.say(ask, 6, 0.0).await?;
            if said.to_lowercase().contains("story") {
                special.joke = Some(Joke {
                    many: special::many(&again.thing),
                    thing: again.thing,
                });
                // Now it is worth finding all of them.
                self.look(&trip.stills().collect::<Vec<_>>(), special, pen, job)
                    .await?;
                break;
            }
        }
        self.choose(trip, special, pen).await?;
        let library = self.app.need_library()?;
        let names = names::all(&library)?;
        if let (Some(joke), Some(Template::Joke)) = (special.joke.clone(), special.pick) {
            self.tell_joke(trip, special, &joke, &names, pen, job)
                .await?;
        }
        self.headlines(trip, special, &names, pen, job).await
    }

    /// Ask what is in photos, each only once.
    async fn look(
        &self,
        photos: &[&TripPhoto],
        special: &mut Special,
        pen: &Local,
        job: &Handle,
    ) -> Result<()> {
        let library = self.app.need_library()?;
        let new: Vec<&TripPhoto> = photos
            .iter()
            .copied()
            .filter(|p| !p.missing && !special.things.contains_key(&p.photo.hash))
            .collect();
        let total = new.len() as u64;
        for (i, p) in new.into_iter().enumerate() {
            job.check()?;
            job.step("Looking for what made this trip special", i as u64, total);
            match picture(&library, p) {
                Ok(jpeg) => {
                    let said = pen.look(THINGS, &jpeg, 140).await?;
                    let (sentence, things) = special::read_look(&said);
                    special.things.insert(p.photo.hash.clone(), things);
                    if !sentence.is_empty() {
                        special.seen.insert(p.photo.hash.clone(), sentence);
                    }
                    self.keep(special)?;
                }
                Err(e) => tracing::warn!("photo {} wasn't looked at: {e:#}", p.photo.id),
            }
        }
        Ok(())
    }

    /// Which page tells the trip, when it could be told in more than one way.
    async fn choose(&self, trip: &Trip, special: &mut Special, pen: &Local) -> Result<()> {
        special.pick = None;
        let gpx = story::read_tracks(&self.folder()?, trip);
        let all: Vec<_> = trip.photos().map(|p| p.photo.clone()).collect();
        let fits = design::fitting(trip, special, &story::day_tracks(trip, &gpx, &all));
        special.pick = Some(fits[0]);
        if let (Some(joke), true) = (&special.joke, fits.contains(&Template::Way)) {
            let towns = towns(trip);
            let ask = format!(
                "A family went on a trip: {}. Two people want to tell its story.\n\
                 1. One tells about the {}, which kept turning up in {} of {} photos.\n\
                 2. The other tells about the way from {} to {}.\n\
                 Whose story would their friends rather hear? Answer with its number alone.",
                trip.title,
                joke.many,
                special::joke(trip, special).map_or(0, |(_, a)| a.photos.len()),
                trip.stills().count(),
                towns.first().map_or("the start", String::as_str),
                towns.last().map_or("the end", String::as_str),
            );
            if pen.say(ask, 4, 0.0).await?.contains('2') {
                special.pick = Some(Template::Way);
            }
        }
        Ok(())
    }

    /// The line about it, and a title for each portrait without words.
    async fn tell_joke(
        &self,
        trip: &Trip,
        special: &mut Special,
        joke: &Joke,
        names: &BTreeSet<String>,
        pen: &Local,
        job: &Handle,
    ) -> Result<()> {
        let Some((_, again)) = special::joke(trip, special) else {
            return Ok(());
        };
        let by_way = translated(&self.language);
        if !by_way && self.language != "English" {
            let ask = format!(
                "What is \"{}\" in {}? Answer with the word alone.",
                joke.many, self.language
            );
            let said = tidy(&pen.say(ask, 12, 0.0).await?).to_lowercase();
            if let Some(joke) = special.joke.as_mut().filter(|_| !said.is_empty()) {
                joke.many = said;
            }
        }
        if by_way {
            special.english.insert("many".into(), joke.many.clone());
        }

        let language = if by_way { "English" } else { &self.language };
        for warmth in [0.7, 0.9, 1.0] {
            job.check()?;
            let ask = twist(
                &joke.many,
                &trip.title,
                again.photos.len(),
                trip.stills().count(),
                language,
            );
            let answer = pen.list(ask, 120, warmth).await?;
            let good = lines(&answer, 2..=8, &TWISTS).into_iter().find(|l| {
                // In another language the word may bend.
                (language != "English" || l.to_lowercase().contains(&joke.many))
                    && !names.iter().any(|n| super::said::mentions(l, n))
            });
            if let Some(line) = good {
                self.say(special, "twist", line)?;
                break;
            }
        }

        let noted: Vec<(&TripPhoto, &str)> = again
            .portraits
            .iter()
            .filter_map(|id| trip.photo(*id))
            .filter(|p| !p.missing && self.may_title(p))
            .filter_map(|p| Some((p, special.seen.get(&p.photo.hash)?.as_str())))
            .take(MOST_TITLES)
            .collect();
        if noted.is_empty() {
            return Ok(());
        }
        job.check()?;
        let notes: Vec<&str> = noted.iter().map(|(_, n)| *n).collect();
        let answer = pen
            .list(
                titles(&joke.many, &notes, language),
                60 * notes.len() as u32,
                0.8,
            )
            .await?;
        let mut given: Vec<String> = Vec::new();
        let mut titled = Vec::new();
        for ((p, _), lines) in noted.iter().zip(voice::read(&answer, notes.len())) {
            let new = lines
                .iter()
                .flat_map(|l| self::lines(l, 1..=5, &TITLES.map(|(_, t)| t)))
                .find(|l| {
                    !given
                        .iter()
                        .any(|g| special::close(g, l) || special::same_idea(g, l))
                        && !is_name(l, &joke.thing)
                });
            if let Some(title) = new {
                given.push(title.clone());
                titled.push((format!("photo {}", p.photo.hash), title));
            }
        }
        for (what, title) in titled {
            self.say(special, &what, title)?;
        }
        Ok(())
    }

    fn may_title(&self, p: &TripPhoto) -> bool {
        p.caption_by != Some(By::You)
            && (p.caption.is_empty() || (self.again && p.caption_by == Some(By::Local)))
    }

    /// A headline for each day that nobody gave a title.
    async fn headlines(
        &self,
        trip: &Trip,
        special: &mut Special,
        names: &BTreeSet<String>,
        pen: &Local,
        job: &Handle,
    ) -> Result<()> {
        let language = if translated(&self.language) {
            "English"
        } else {
            &self.language
        };
        let mut said: Vec<String> = Vec::new();
        let days: Vec<&Day> = trip.days.iter().filter(|d| !d.yours).collect();
        let total = days.len() as u64;
        for (i, day) in days.into_iter().enumerate() {
            job.check()?;
            job.step("Writing the headings", i as u64, total);
            let seen: Vec<String> = day
                .photos
                .iter()
                .filter_map(|p| special.seen.get(&p.photo.hash))
                .cloned()
                .collect();
            // One photo doesn't say what the day was.
            if seen.len() < 2 {
                continue;
            }
            let rules = Rules {
                language,
                faces: &Faces::default(),
                names,
                // A headline may say where it was.
                places: &BTreeSet::new(),
            };
            let place = day.photos.iter().find_map(|p| p.photo.city.as_deref());
            let mut good: Vec<String> = Vec::new();
            for warmth in [0.7, 0.9] {
                let answer = pen
                    .list(headline(place, &seen, &said, language), 110, warmth)
                    .await?;
                let before: Vec<&str> = said.iter().map(String::as_str).collect();
                good = lines(&answer, 2..=8, &HEADLINES)
                    .into_iter()
                    .filter(|l| rules.broken(l, &before).is_none())
                    .filter(|l| !seen.iter().any(|s| special::repeats(l, s)))
                    .collect();
                if !good.is_empty() {
                    break;
                }
            }
            let best = if good.len() > 1 {
                let answer = pen.say(truest(&seen, &good), 4, 0.0).await?;
                voice::picked(&answer, &good)
            } else {
                good.pop()
            };
            if let Some(line) = best {
                said.push(line.clone());
                self.say(special, &format!("day {}", day.date), line)?;
            }
        }
        Ok(())
    }

    /// A line is done, or waits for the translator.
    fn say(&self, special: &mut Special, what: &str, line: String) -> Result<()> {
        if translated(&self.language) {
            special.english.insert(what.into(), line);
            self.keep(special)
        } else {
            self.put(what, line)
        }
    }

    /// Write a line where it belongs, unless the person wrote there meanwhile.
    fn put(&self, what: &str, line: String) -> Result<()> {
        let before = Special::load(&self.folder()?).wrote;
        if what == "twist" {
            self.change(|trip| {
                if trip.twist.is_none() || trip.twist == before {
                    trip.twist = Some(line.clone());
                }
            })?;
            let folder = self.folder()?;
            let mut special = Special::load(&folder);
            special.wrote = Some(line);
            return special.save(&folder);
        }
        self.change(|trip| match what.split_once(' ') {
            Some(("day", date)) => {
                let day = trip.days.iter_mut().find(|d| d.date.to_string() == date);
                if let Some(day) = day.filter(|d| !d.yours) {
                    (day.title, day.headline) = (line, true);
                }
            }
            Some(("photo", hash)) => {
                let photo = trip.photos_mut().find(|p| p.photo.hash == hash);
                if let Some(p) = photo.filter(|p| self.may_title(p)) {
                    (p.caption, p.caption_by) = (line, Some(By::Local));
                }
            }
            _ => {}
        })
    }

    async fn translate(&self, special: &mut Special, tongue: &Local, job: &Handle) -> Result<()> {
        let total = special.english.len() as u64;
        let mut written = BTreeMap::new();
        // The word itself first, so that the line about it says the same.
        let mut all: Vec<(String, String)> = special.english.clone().into_iter().collect();
        all.sort_by_key(|(what, _)| what != "many");
        for (i, (what, english)) in all.into_iter().enumerate() {
            job.check()?;
            let step = format!("Translating the headings into {}", self.language);
            job.step(&step, i as u64, total);
            let new = spell::translate(
                &english,
                &self.language,
                &Faces::default(),
                &Called::default(),
                &mut written,
                tongue,
            )
            .await?
            .map(|t| tidy(&t))
            .unwrap_or_default();
            let letters = new.chars().filter(|c| c.is_alphabetic()).count();
            let hebrew = new.chars().filter(|c| ('א'..='ת').contains(c)).count();
            let right = self.language != "Hebrew" || hebrew * 10 >= letters * 8;
            special.english.remove(&what);
            if !new.is_empty() && right && new.split_whitespace().count() <= 14 {
                if what == "many" {
                    if let Some(joke) = special.joke.as_mut() {
                        joke.many = new;
                    }
                } else {
                    self.put(&what, new)?;
                }
            } else {
                tracing::info!("an answer that is no translation");
            }
            self.keep(special)?;
        }
        Ok(())
    }
}

/// Looking at a photo can take half a minute, and a few from each day show
/// what a trip was about.
fn some_of(trip: &Trip) -> Vec<&TripPhoto> {
    const ENOUGH: usize = 24;
    let days: Vec<Vec<&TripPhoto>> = trip
        .days
        .iter()
        .map(|d| {
            d.photos
                .iter()
                .filter(|p| !p.is_video())
                .collect::<Vec<_>>()
        })
        .filter(|d| !d.is_empty())
        .collect();
    let each = (ENOUGH / days.len().max(1)).max(2);
    days.iter()
        .flat_map(|day| {
            let n = day.len().min(each);
            (0..n).map(move |i| day[i * day.len() / n])
        })
        .collect()
}

fn towns(trip: &Trip) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for city in trip.photos().filter_map(|p| p.photo.city.as_ref()) {
        if out.last() != Some(city) {
            out.push(city.clone());
        }
    }
    out
}

fn story_or_not(trip: &Trip, special: &Special, again: &special::Again) -> String {
    let seen: String = trip
        .stills()
        .filter(|p| again.photos.contains(&p.photo.id))
        .filter_map(|p| special.things.get(&p.photo.hash))
        .take(12)
        .map(|t| format!("- {}\n", t.join(", ")))
        .collect();
    format!(
        "A family is looking through the photos of their trip: {}. In {} of {} photos there is a {thing}. What is in \
         those photos:\n{seen}\
         Is the {thing} something funny or special that kept turning up on this trip, so that the family would still \
         laugh or talk about it years later? Or is it only a part of the place, or an everyday thing that is in most \
         people's photos? Answer with one word: story or background.",
        trip.title,
        again.photos.len(),
        trip.stills().count(),
        thing = again.thing,
    )
}

fn twist(many: &str, place: &str, times: usize, all: usize, language: &str) -> String {
    format!(
        "A family went on a trip: {place}. Looking at the photos afterwards, there are {many} everywhere: in {times} of \
         {all} photos.\nWrite the line that opens the photo album after the cover, in {language}. It says, with a warm \
         and dry smile, that the {many} took over the trip. At most 7 words. It has to have the word \"{many}\" in it.\n\
         Lines from other albums, about other things, only to show the tone:\n{}\n\
         Write 5 different ones, the best first, one on each line, without numbers.",
        TWISTS.join("\n")
    )
}

fn titles(many: &str, notes: &[&str], language: &str) -> String {
    let all: String = notes
        .iter()
        .enumerate()
        .map(|(i, n)| format!("Portrait {}. {n}\n", i + 1))
        .collect();
    let shown: String = TITLES
        .iter()
        .map(|(seen, title)| format!("{seen}: {title}\n"))
        .collect();
    format!(
        "A family met these {many} on a trip. Their photo album has a portrait of each, with a short funny title under \
         it, as if it were a person with a job, an opinion or a mood.\n\n{all}\n\
         For each portrait write 3 titles of 2 to 5 words, in {language}. Begin from what that one is doing or how it \
         looks, and say what it seems to be thinking, wanting or in charge of. Simple words that anyone would say \
         aloud. Kind, dry humour. No two portraits may have the same idea, and a title may not just describe the \
         photo.\n\
         From an album about seagulls, only to show how it works:\n{shown}\
         Answer with the titles alone, like this:\n1a. ...\n1b. ...\n1c. ..."
    )
}

fn headline(place: Option<&str>, seen: &[String], said: &[String], language: &str) -> String {
    let at = place.map(|p| format!(", in {p}")).unwrap_or_default();
    let mut ask = format!(
        "One day of a family trip{at}. Its photos, in order:\n- {}\n\n\
         Write a headline for that day, in {language}, as the family would say it when they tell friends about the day. \
         3 to 7 words, a whole thought, about the one thing from these photos that is most worth telling. Plain words, \
         a little playful. Nothing that the photos don't show, but don't just describe one of them. No colon.\n\
         Headlines of other trips, only to show the tone: {}.\n",
        seen.join("\n- "),
        HEADLINES.join(". ")
    );
    if !said.is_empty() {
        ask += &format!(
            "Headlines of this trip's other days, so say something else: {}.\n",
            said.join(". ")
        );
    }
    ask + "Write 5 different ones, one on each line, without numbers."
}

fn truest(seen: &[String], lines: &[String]) -> String {
    let all: String = lines
        .iter()
        .enumerate()
        .map(|(i, l)| format!("{}. {l}\n", i + 1))
        .collect();
    format!(
        "The photos of one day on a family trip show this:\n- {}\n\n\
         Which of these headlines fits that day?\n{all}\n\
         First rule out every one that claims something the photos don't show. Of the rest, take the one that sounds \
         most like a person said it. Answer with its number alone.",
        seen.join("\n- ")
    )
}

/// The lines of an answer that could be used: short, and not the examples.
fn lines(answer: &str, words: std::ops::RangeInclusive<usize>, examples: &[&str]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for line in answer.lines() {
        let line = line
            .trim()
            .trim_start_matches(|c: char| c.is_ascii_digit() || "-*•.) ".contains(c));
        let line = tidy(line);
        let odd = line.contains([
            ':', '[', ']', '{', '}', '|', '/', '_', '=', '<', '>', '!', '(',
        ]);
        if odd
            || !words.contains(&line.split_whitespace().count())
            || examples.iter().any(|e| special::close(e, &line))
            || out.contains(&line)
        {
            continue;
        }
        out.push(line);
    }
    out
}

/// "The camel" is what it is, not a title.
fn is_name(line: &str, thing: &str) -> bool {
    special::plain(line) == thing
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn examples_and_essays_are_no_lines() {
        let said = "1. The camels had other plans!\n- \"The camels ran the show.\"\nThe goats had other plans\n\
                    Here are five lines that could open the album of this family\nCamels: the movie\n\
                    The camels ran the show";
        assert_eq!(lines(said, 2..=8, &TWISTS), ["The camels ran the show"]);
    }

    #[test]
    fn a_title_is_more_than_what_it_is() {
        assert!(is_name("The camel", "camel") && !is_name("Head camel", "camel"));
    }
}
