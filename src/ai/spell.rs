//! Names in the letters each model does well with, and back again. The
//! caption model spells a Hebrew name its own way in an English sentence, and
//! the translator spells a Latin one its own way in Hebrew ("Itamar" lost a
//! letter). So each gets a stand-in, and the name goes back as it was typed.

use std::collections::BTreeMap;

use anyhow::Result;

use super::local::Local;
use super::names::{Faces, Named};
use super::said::mentions;

/// Hebrew writes "and", "to" and a few more onto the next word.
const JOINED: [char; 7] = ['ו', 'ל', 'ב', 'ש', 'מ', 'ה', 'כ'];

fn hebrew(name: &str) -> bool {
    name.chars().any(|c| ('א'..='ת').contains(&c))
}

fn latin(name: &str) -> bool {
    name.chars()
        .filter(|c| c.is_alphabetic())
        .all(|c| c < '\u{250}')
}

/// A name that a model answered with, if it is one.
fn tidy(said: &str) -> String {
    said.trim()
        .trim_matches(['"', '.', '\'', '*'])
        .trim()
        .to_string()
}

fn is_name(said: &str) -> bool {
    !said.is_empty()
        && said.chars().count() <= 40
        && said.split_whitespace().count() <= 3
        && said
            .chars()
            .all(|c| c.is_alphabetic() || c.is_whitespace() || ['-', '\'', '׳', '״'].contains(&c))
}

/// Put `to` in the place of whole words, leaving what is around them.
fn swap(text: &str, from: &str, to: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find(from) {
        let end = at + from.len();
        let before = rest[..at].chars().next_back().or(out.chars().next_back());
        let after = rest[end..].chars().next();
        let whole = |c: Option<char>| !c.is_some_and(char::is_alphanumeric);
        out.push_str(&rest[..at]);
        out.push_str(if whole(before) && whole(after) {
            to
        } else {
            from
        });
        rest = &rest[end..];
    }
    out + rest
}

/// What each name is called in the caption model's sentences, by how it was
/// typed. Only names that aren't in Latin letters are in it.
pub type Called = BTreeMap<String, String>;

/// Ask for stand-ins for the names that need one and have none yet.
pub async fn call(called: &mut Called, names: &[&str], pen: &Local) -> Result<()> {
    for name in names {
        if latin(name) || called.contains_key(*name) {
            continue;
        }
        let words =
            format!("Write the name {name} in English letters. Answer with the name alone.");
        let mut said = tidy(&pen.say(words, 20, 0.0).await?);
        if !is_name(&said) || !latin(&said) {
            said = "Robin".into();
        }
        // Two names mustn't share one.
        while called.values().any(|c| *c == said) || names.contains(&said.as_str()) {
            said.push('a');
        }
        called.insert(name.to_string(), said);
    }
    Ok(())
}

/// The faces with their stand-ins, for the caption model.
pub fn as_called(faces: &Faces, called: &Called) -> Faces {
    let named = faces.named.iter().map(|n| Named {
        name: called.get(&n.name).unwrap_or(&n.name).clone(),
        x: n.x,
    });
    Faces {
        named: named.collect(),
        ..faces.clone()
    }
}

/// The names a text uses, each as it stands there and as it was typed: for
/// "Dana Levi" that may be just Dana.
fn used(text: &str, faces: &Faces, called: &Called) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for n in &faces.named {
        let stands = called.get(&n.name).unwrap_or(&n.name);
        if mentions(text, stands) {
            out.push((stands.clone(), n.name.clone()));
            continue;
        }
        let (a, b): (Vec<&str>, Vec<&str>) = (
            stands.split_whitespace().collect(),
            n.name.split_whitespace().collect(),
        );
        if a.len() == b.len() {
            for (a, b) in a.into_iter().zip(b).filter(|(a, _)| mentions(text, a)) {
                out.push((a.to_string(), b.to_string()));
            }
        }
    }
    out
}

/// A caption with the names as they were typed.
pub fn as_typed(text: &str, faces: &Faces, called: &Called) -> String {
    used(text, faces, called)
        .iter()
        .fold(text.to_string(), |t, (stands, typed)| {
            swap(&t, stands, typed)
        })
}

/// An English caption in Hebrew, with the names as they were typed. Nothing
/// when a name got lost. `written` keeps how names are written in Hebrew.
pub async fn translate(
    text: &str,
    language: &str,
    faces: &Faces,
    called: &Called,
    written: &mut BTreeMap<String, String>,
    tongue: &Local,
) -> Result<Option<String>> {
    let names = used(text, faces, called);
    let mut terms = Vec::new();
    for (stands, typed) in &names {
        let there = if hebrew(typed) {
            typed.clone()
        } else if let Some(known) = written.get(typed) {
            known.clone()
        } else {
            let said = tidy(&tongue.translate(typed, language, &[]).await?);
            if !is_name(&said) || !hebrew(&said) {
                return Ok(None);
            }
            written.insert(typed.clone(), said.clone());
            said
        };
        terms.push((stands.clone(), there));
    }
    let said = tongue.translate(text, language, &terms).await?;
    Ok(put_back(&said, &names, &terms))
}

fn put_back(said: &str, names: &[(String, String)], terms: &[(String, String)]) -> Option<String> {
    let mut said = said.to_string();
    for ((_, typed), (_, there)) in names.iter().zip(terms) {
        let joined = JOINED.map(|c| (c, format!("{c}{there}")));
        if !mentions(&said, there) && !joined.iter().any(|(_, j)| mentions(&said, j)) {
            return None;
        }
        if typed != there {
            for (c, j) in &joined {
                said = swap(&said, j, &format!("{c}-{typed}"));
            }
            said = swap(&said, there, typed);
        }
    }
    // A page takes its direction from the first letter, and an English one
    // would turn the line around. This mark is not seen.
    if said
        .chars()
        .find(|c| c.is_alphabetic())
        .is_some_and(|c| !hebrew(&c.to_string()))
    {
        said.insert(0, '\u{200f}');
    }
    Some(said)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn faces(names: &[&str]) -> Faces {
        Faces {
            named: names
                .iter()
                .map(|n| Named {
                    name: n.to_string(),
                    x: 0.5,
                })
                .collect(),
            ..Default::default()
        }
    }

    fn pairs(of: &[(&str, &str)]) -> Vec<(String, String)> {
        of.iter()
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .collect()
    }

    #[test]
    fn a_hebrew_name_comes_back_as_typed() {
        let called: Called = pairs(&[("דנה לוי", "Dana Levi"), ("טל", "Tal")])
            .into_iter()
            .collect();
        let f = faces(&["דנה לוי", "טל"]);
        assert_eq!(
            as_typed("Dana's dog sees tall Tal", &f, &called),
            "דנה's dog sees tall טל"
        );
        assert_eq!(
            as_called(&f, &called).described(),
            "Dana Levi (in the middle), Tal (to the right of Dana Levi)"
        );
    }

    #[test]
    fn a_latin_name_stays_latin_in_hebrew() {
        let names = pairs(&[("Itamar", "Itamar"), ("Tal", "Tal")]);
        let terms = pairs(&[("Itamar", "יתמר"), ("Tal", "טל")]);
        assert_eq!(
            put_back("יתמר וטל רצים", &names, &terms).as_deref(),
            Some("\u{200f}Itamar ו-Tal רצים")
        );
        // Someone was lost on the way.
        assert_eq!(put_back("יתמר רץ", &names, &terms), None);
        // A Hebrew one stays with what is joined to it.
        let names = pairs(&[("Tal", "טל")]);
        assert_eq!(
            put_back("אבא וטל רצים", &names, &names).as_deref(),
            Some("אבא וטל רצים")
        );
    }
}
