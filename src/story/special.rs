//! What was special in a trip. The model on this computer says what is in each
//! photo; counting what keeps turning up is done here, by rule; and then the
//! model is asked whether that is a story. Kept beside the trip, in
//! `special.json`, so nothing is looked at twice.

use std::collections::{BTreeMap, HashSet};
use std::path::Path;

use anyhow::Result;
use serde::{Deserialize, Serialize};

use crate::paths::write_replace;
use crate::site::design::{Template, Used};
use crate::trips::{Trip, TripPhoto};

const FILE: &str = "special.json";

/// One thing that kept turning up, and the words about it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Joke {
    /// "camel".
    pub thing: String,
    /// More of them, as the site says it: "camels".
    pub many: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Special {
    /// What is in each photo, the most noticeable first, by its content.
    #[serde(default)]
    pub things: BTreeMap<String, Vec<String>>,
    /// The same photos, each in one plain sentence.
    #[serde(default)]
    pub seen: BTreeMap<String, String>,
    /// What the model was asked about last, so that it isn't asked again
    /// until the trip has changed.
    #[serde(default)]
    pub asked: String,
    #[serde(default)]
    pub joke: Option<Joke>,
    /// Which page tells the trip best, when more than one could.
    #[serde(default)]
    pub pick: Option<Template>,
    /// English lines that wait for the translator, by what they are for.
    #[serde(default)]
    pub english: BTreeMap<String, String>,
    /// The line about it that Wayleaf wrote last. While it is still the trip's
    /// own, it may be written again.
    #[serde(default)]
    pub wrote: Option<String>,
    /// How the site looks. Chosen once, so that it doesn't change with every
    /// new caption.
    #[serde(default)]
    pub used: Option<Used>,
}

impl Special {
    pub fn load(folder: &Path) -> Self {
        std::fs::read(folder.join(FILE))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, folder: &Path) -> Result<()> {
        write_replace(&folder.join(FILE), &serde_json::to_vec_pretty(self)?)?;
        Ok(())
    }
}

/// In so many photos anyway that they say nothing about a trip, or the place
/// itself rather than something met there.
const EVERYWHERE: [&str; 118] = [
    "person",
    "people",
    "man",
    "woman",
    "boy",
    "girl",
    "child",
    "kid",
    "baby",
    "crowd",
    "face",
    "hand",
    "arm",
    "leg",
    "foot",
    "hair",
    "head",
    "sky",
    "cloud",
    "sun",
    "sunlight",
    "sunset",
    "sunrise",
    "light",
    "shadow",
    "moon",
    "star",
    "fog",
    "mist",
    "water",
    "sea",
    "ocean",
    "wave",
    "beach",
    "sand",
    "lake",
    "river",
    "shore",
    "coast",
    "horizon",
    "island",
    "pool",
    "reflection",
    "rock",
    "stone",
    "cliff",
    "mountain",
    "peak",
    "hill",
    "valley",
    "canyon",
    "desert",
    "dune",
    "snow",
    "ice",
    "ground",
    "soil",
    "dirt",
    "earth",
    "landscape",
    "field",
    "meadow",
    "grass",
    "plant",
    "bush",
    "tree",
    "leaf",
    "branch",
    "forest",
    "wood",
    "log",
    "flower",
    "garden",
    "park",
    "road",
    "street",
    "path",
    "trail",
    "sidewalk",
    "pavement",
    "square",
    "city",
    "town",
    "village",
    "building",
    "house",
    "home",
    "tower",
    "church",
    "wall",
    "roof",
    "window",
    "door",
    "doorway",
    "floor",
    "ceiling",
    "stair",
    "fence",
    "railing",
    "pole",
    "sign",
    "lamp",
    "table",
    "chair",
    "bench",
    "shirt",
    "clothes",
    "jacket",
    "pants",
    "dress",
    "shoe",
    "hat",
    "sunglasses",
    "glasses",
    "bag",
    "backpack",
    "phone",
    "car",
];

/// The simplest form of a word: "Wild camels" is "wild camel".
pub fn plain(word: &str) -> String {
    let word = word
        .trim()
        .trim_matches(|c: char| !c.is_alphanumeric())
        .to_lowercase();
    let word = ["a ", "an ", "the ", "some "]
        .iter()
        .find_map(|a| word.strip_prefix(a))
        .unwrap_or(&word);
    one(word)
}

fn one(word: &str) -> String {
    const ODD: [(&str, &str); 8] = [
        ("people", "person"),
        ("men", "man"),
        ("women", "woman"),
        ("children", "child"),
        ("leaves", "leaf"),
        ("geese", "goose"),
        ("mice", "mouse"),
        ("feet", "foot"),
    ];
    if let Some((_, one)) = ODD.iter().find(|(many, _)| word == *many) {
        return (*one).to_string();
    }
    for (end, to) in [
        ("ies", "y"),
        ("ches", "ch"),
        ("shes", "sh"),
        ("sses", "ss"),
        ("xes", "x"),
    ] {
        if let Some(stem) = word.strip_suffix(end).filter(|s| s.len() > 2) {
            return format!("{stem}{to}");
        }
    }
    match word.strip_suffix('s') {
        Some(stem) if stem.len() > 2 && !stem.ends_with(['s', 'u', 'i']) => stem.to_string(),
        _ => word.to_string(),
    }
}

/// The words of a short line that say something.
fn words(line: &str) -> HashSet<String> {
    const SMALL: [&str; 17] = [
        "the", "a", "an", "of", "on", "in", "and", "at", "to", "with", "is", "are", "for", "its",
        "their", "out", "by",
    ];
    line.split(|c: char| !c.is_alphanumeric())
        .map(str::to_lowercase)
        .filter(|w| !w.is_empty() && !SMALL.contains(&w.as_str()))
        .map(|w| plain(&w))
        .collect()
}

/// Whether two short lines share most of their words.
pub fn close(a: &str, b: &str) -> bool {
    let (a, b) = (words(a), words(b));
    a == b || a.intersection(&b).count() * 3 >= a.union(&b).count() * 2
}

/// Whether two titles play on the same word.
pub fn same_idea(a: &str, b: &str) -> bool {
    let long = |t: &str| -> HashSet<String> {
        let all = words(t).into_iter();
        all.filter(|w| w.chars().count() > 3).collect()
    };
    !long(a).is_disjoint(&long(b))
}

/// Whether a headline only says again what one photo shows. The model likes
/// to hand back the sentence it was given.
pub fn repeats(line: &str, sentence: &str) -> bool {
    let (line, sentence) = (words(line), words(sentence));
    line.len() >= 3 && line.intersection(&sentence).count() * 4 >= line.len() * 3
}

/// More than one of it, in English.
pub fn many(word: &str) -> String {
    match word {
        w if w.ends_with("sheep") || w.ends_with("fish") || w.ends_with("deer") => w.into(),
        w if w.ends_with("goose") => format!("{}geese", w.trim_end_matches("goose")),
        w if w.ends_with("mouse") => format!("{}mice", w.trim_end_matches("mouse")),
        w if w.ends_with(['s', 'x']) || w.ends_with("ch") || w.ends_with("sh") => format!("{w}es"),
        w if w.ends_with('y') && !w.ends_with("ey") && !w.ends_with("ay") && !w.ends_with("oy") => {
            format!("{}ies", w.trim_end_matches('y'))
        }
        w => format!("{w}s"),
    }
}

/// Something that turned up again and again.
#[derive(Debug, Clone, PartialEq)]
pub struct Again {
    pub thing: String,
    /// The photos it is in, in the order of the trip.
    pub photos: Vec<i64>,
    /// Those that are about it: it was named first or second.
    pub portraits: Vec<i64>,
}

/// Whether a thing is this one, or a kind of it: a baby camel is a camel.
fn is_a(thing: &str, kind: &str) -> bool {
    thing == kind
        || thing
            .strip_suffix(kind)
            .is_some_and(|rest| rest.ends_with(' '))
}

/// Fewer isn't a story, and the wall needs at least three beside the first.
pub const FEWEST: usize = 4;

/// What kept turning up, most first. By counting alone.
pub fn again(trip: &Trip, special: &Special) -> Vec<Again> {
    let photos: Vec<(&TripPhoto, &Vec<String>)> = trip
        .stills()
        .filter_map(|p| Some((p, special.things.get(&p.photo.hash)?)))
        .collect();
    let everywhere: HashSet<&str> = EVERYWHERE.into();
    // "Camel" is one word of "baby camel", and may only be seen that way.
    let mut kinds: HashSet<&str> = HashSet::new();
    for thing in photos.iter().flat_map(|(_, things)| things.iter()) {
        kinds.insert(thing);
        kinds.extend(thing.rsplit(' ').next());
    }
    let mut found: Vec<Again> = kinds
        .into_iter()
        .filter(|k| k.chars().count() > 2 && !everywhere.contains(k))
        .filter(|k| !everywhere.contains(k.rsplit(' ').next().unwrap_or(k)))
        .filter_map(|kind| {
            let with = |first: usize| -> Vec<i64> {
                photos
                    .iter()
                    .filter(|(_, things)| things.iter().take(first).any(|t| is_a(t, kind)))
                    .map(|(p, _)| p.photo.id)
                    .collect()
            };
            let (all, mut portraits) = (with(usize::MAX), with(2));
            let enough = all.len() >= FEWEST.max(photos.len() / 6) && portraits.len() >= FEWEST;
            // Those with nothing else in front of it, when that is enough.
            let alone = with(1);
            if alone.len() >= FEWEST {
                portraits = alone;
            }
            enough.then(|| Again {
                thing: kind.to_string(),
                photos: all,
                portraits,
            })
        })
        .collect();
    found.sort_by(|a, b| {
        let by = |x: &Again| (x.portraits.len(), x.photos.len());
        by(b).cmp(&by(a)).then(a.thing.cmp(&b.thing))
    });
    // "Ferris wheel" and "wheel" are the same photos.
    let mut out: Vec<Again> = Vec::new();
    for one in found {
        if !out
            .iter()
            .any(|o| o.photos == one.photos || is_a(&one.thing, &o.thing))
        {
            out.push(one);
        }
    }
    out
}

/// The joke of this trip as it is now, when there still are enough photos
/// of it.
pub fn joke<'a>(trip: &Trip, special: &'a Special) -> Option<(&'a Joke, Again)> {
    let joke = special.joke.as_ref()?;
    let found = again(trip, special)
        .into_iter()
        .find(|a| a.thing == joke.thing)?;
    Some((joke, found))
}

/// What the model answers about a photo: a sentence, and the things in it on
/// a line of their own. A single line is only the things.
pub fn read_look(answer: &str) -> (String, Vec<String>) {
    let lines: Vec<&str> = answer
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    match lines.as_slice() {
        [sentence, things, ..] => (sentence.to_string(), read_things(things)),
        [things] => (String::new(), read_things(things)),
        [] => Default::default(),
    }
}

/// Names of things, as the model answers them.
pub fn read_things(answer: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for word in answer.split([',', '\n', ';']) {
        let word = plain(word);
        let short = (1..=3).contains(&word.split(' ').count()) && word.chars().count() <= 30;
        if short && !word.is_empty() && !out.contains(&word) {
            out.push(word);
        }
    }
    out.truncate(6);
    out
}

/// What is in photos, for asking: only what this trip still has.
pub fn forget_others(trip: &Trip, special: &mut Special) {
    let here: HashSet<&str> = trip.photos().map(|p| p.photo.hash.as_str()).collect();
    special
        .things
        .retain(|hash, _| here.contains(hash.as_str()));
    special.seen.retain(|hash, _| here.contains(hash.as_str()));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_description_is_no_headline() {
        let seen = "A man stands inside a cave looking out at a large stone building.";
        assert!(repeats("A man standing inside a cave looking out", seen));
        assert!(!repeats("The Treasury was worth the walk", seen));
        assert!(!repeats("Nobody left the cave", seen));
        assert!(same_idea("Boss of the sand", "Unbothered boss"));
        assert!(!same_idea("Needs a nap", "Boss of the sand"));
    }

    #[test]
    fn words_come_down_to_one() {
        for (from, to) in [
            ("Camels", "camel"),
            ("a dog", "dog"),
            ("The Treasury", "treasury"),
            ("cherries", "cherry"),
            ("benches", "bench"),
            ("glass", "glass"),
            ("bus", "bus"),
            ("people.", "person"),
            ("ice creams", "ice cream"),
        ] {
            assert_eq!(plain(from), to);
        }
        for (one, more) in [
            ("camel", "camels"),
            ("cherry", "cherries"),
            ("donkey", "donkeys"),
            ("bus", "buses"),
            ("sheep", "sheep"),
        ] {
            assert_eq!(many(one), more);
        }
    }

    #[test]
    fn an_answer_is_a_short_list() {
        assert_eq!(
            read_things(
                "Camel, baby camel, sand, mountains, camel, a very long story about a hat.\n"
            ),
            ["camel", "baby camel", "sand", "mountain"]
        );
        assert_eq!(
            read_things("one, two, three, four, five, six, seven").len(),
            6
        );
        assert!(read_things("").is_empty());
    }

    #[test]
    fn a_baby_camel_is_a_camel() {
        assert!(is_a("baby camel", "camel") && is_a("camel", "camel"));
        assert!(!is_a("caramel", "camel") && !is_a("hotdog", "dog"));
    }
}
