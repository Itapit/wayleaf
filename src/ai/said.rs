//! What a caption may not say: a name the photo doesn't have, a place the
//! page already tells, who belongs to whom, or what was just said.

use std::collections::{BTreeSet, HashSet};

use super::names::Faces;

/// Models guess these from looks, and get families wrong.
const RELATIONS: [&str; 36] = [
    "husband",
    "wife",
    "mother",
    "father",
    "mom",
    "mum",
    "dad",
    "parent",
    "parents",
    "son",
    "sons",
    "daughter",
    "daughters",
    "brother",
    "brothers",
    "sister",
    "sisters",
    "siblings",
    "grandmother",
    "grandfather",
    "grandma",
    "grandpa",
    "grandson",
    "granddaughter",
    "grandchild",
    "uncle",
    "aunt",
    "cousin",
    "nephew",
    "niece",
    "boyfriend",
    "girlfriend",
    "couple",
    "family",
    "stranger",
    "strangers",
];

/// Too common to say that two captions are alike.
const SMALL: [&str; 22] = [
    "a", "an", "the", "and", "in", "on", "at", "of", "with", "to", "by", "is", "are", "while",
    "from", "over", "near", "her", "his", "their", "as", "into",
];

fn words(text: &str) -> Vec<&str> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect()
}

/// Whether these words stand in the text, whole and in order.
pub fn mentions(text: &str, name: &str) -> bool {
    let (text, name) = (words(text), words(name));
    !name.is_empty() && text.windows(name.len()).any(|w| w == name.as_slice())
}

/// Whether a translation still has the name as it was typed. Hebrew writes
/// "and" and "to" onto the word.
pub fn keeps(text: &str, name: &str) -> bool {
    mentions(text, name)
        || ['ו', 'ל', 'ב', 'ש', 'מ', 'ה', 'כ']
            .iter()
            .any(|c| mentions(text, &format!("{c}{name}")))
}

fn alike(a: &str, b: &str) -> bool {
    let set = |t: &str| -> HashSet<String> {
        words(t)
            .into_iter()
            .map(str::to_lowercase)
            .filter(|w| !SMALL.contains(&w.as_str()))
            .collect()
    };
    let (a, b) = (set(a), set(b));
    let both = a.intersection(&b).count();
    both * 2 > a.union(&b).count()
}

pub struct Rules<'a> {
    pub language: &'a str,
    pub faces: &'a Faces,
    /// Every name in the library, to catch one that isn't in this photo.
    pub names: &'a BTreeSet<String>,
    /// Towns and countries of the trip.
    pub places: &'a BTreeSet<String>,
}

impl Rules<'_> {
    /// What is wrong with a caption, for the log. `said` are the others of
    /// that day.
    pub fn broken(&self, text: &str, said: &[&str]) -> Option<&'static str> {
        let given: Vec<&str> = self.faces.named.iter().map(|n| n.name.as_str()).collect();
        // "Dana Levi" may be called Dana.
        let given_words: HashSet<&str> = given.iter().flat_map(|n| words(n)).collect();
        let said_name = |n: &str| words(n).iter().any(|w| words(text).contains(w));
        if !given.is_empty() && !given.iter().any(|n| said_name(n)) {
            return Some("names nobody");
        }
        if self.names.iter().any(|n| {
            !given.contains(&n.as_str())
                && mentions(text, n)
                && !words(n).iter().all(|w| given_words.contains(w))
        }) {
            return Some("names someone who isn't in it");
        }
        if self
            .places
            .iter()
            .any(|p| !given_words.contains(p.as_str()) && mentions(text, p))
        {
            return Some("says the place again");
        }
        // A capital in the middle is a name of something, which nobody gave.
        // Every noun has one in German.
        if self.language != "German"
            && words(text).iter().skip(1).any(|w| {
                w.chars().count() > 1
                    && w.chars().next().is_some_and(char::is_uppercase)
                    && !given_words.contains(w)
            })
        {
            return Some("has a name nobody gave");
        }
        if words(text)
            .iter()
            .any(|w| RELATIONS.contains(&w.to_lowercase().as_str()))
        {
            return Some("guesses who belongs to whom");
        }
        if said.iter().any(|other| alike(text, other)) {
            return Some("was said already");
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::names::Named;

    fn broken(text: &str, named: &[&str], said: &[&str]) -> Option<&'static str> {
        let faces = Faces {
            named: named
                .iter()
                .map(|n| Named {
                    name: n.to_string(),
                    x: 0.5,
                })
                .collect(),
            ..Default::default()
        };
        Rules {
            language: "English",
            faces: &faces,
            names: &["Dana Levi", "Tal", "Avi", "Dana"].map(String::from).into(),
            places: &["Chania", "Greece", "Agia Roumeli", "Nice"]
                .map(String::from)
                .into(),
        }
        .broken(text, said)
    }

    #[test]
    fn only_people_in_the_photo_are_named() {
        assert_eq!(broken("Dana jumps over a wave", &["Dana Levi"], &[]), None);
        assert_eq!(broken("Dana's hat flies off", &["Dana"], &[]), None);
        assert!(broken("Tal and Dana jump over a wave", &["Dana"], &[]).is_some());
        assert!(broken("Avi eats an ice cream", &[], &[]).is_some());
        assert!(broken("Dana laughs with Michael", &["Dana"], &[]).is_some());
        // Someone known is in it, so a caption about "a woman" isn't one.
        assert!(broken("A woman jumps over a wave", &["Dana"], &[]).is_some());
        assert!(broken("Tal rides with his father", &["Tal"], &[]).is_some());
        // Tal isn't tall.
        assert_eq!(broken("Dana climbs a tall rock", &["Dana"], &[]), None);
    }

    #[test]
    fn places_and_what_was_said_arent_repeated() {
        assert!(broken("Boats in the harbour of Chania", &[], &[]).is_some());
        assert!(broken("Lunch under a tree, Agia Roumeli", &[], &[]).is_some());
        assert_eq!(broken("A nice table under a tree", &[], &[]), None);
        let said = ["Dana and Tal eat ice cream on a bench"];
        assert!(broken(
            "Tal and Dana eat ice cream by a bench",
            &["Dana", "Tal"],
            &said
        )
        .is_some());
        assert_eq!(broken("Dana feeds a goat", &["Dana"], &said), None);
    }
}
