//! How captions sound. For someone with a name, light teasing; for the rest,
//! the family's own diary (Itamar, 30 December 2026). A photo is first looked
//! at and put in plain words, then the lines are written from those, and then
//! the truest one is picked.

use super::names::Faces;

/// Lines asked for each photo in one go.
const EACH: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Smile,
    Diary,
}

impl Tone {
    pub fn of(faces: &Faces) -> Self {
        if faces.named.is_empty() {
            Self::Diary
        } else {
            Self::Smile
        }
    }

    fn how(self) -> &'static str {
        match self {
            Self::Smile => {
                "with a warm smile: light, dry humour about what is going on, the way people tease someone they love. \
                 Never mean, and never about how someone looks"
            }
            Self::Diary => {
                "the way one of the people who were there writes in the family's travel diary that evening: \"we\" and \
                 \"us\", past tense, honest and warm. Take what the photo shows and say it as someone who was part of it"
            }
        }
    }

    /// A small model follows these far better than any description.
    pub fn examples(self) -> &'static [&'static str] {
        match self {
            Self::Smile => &[
                "Ben, moments before finding out that the water was cold.",
                "The sandwich never stood a chance against Ruth.",
                "Ruth and Ben, taking the map very seriously.",
                "Ruth, guarding the last cookie with her life.",
            ],
            Self::Diary => &[
                "There we were, shoes in hand and in no hurry to put them back on.",
                "We put everything on one small table and still found room for the cake.",
                "We all stopped for the same view, and nobody was the first to leave.",
            ],
        }
    }
}

/// A photo, in words.
pub struct Noted<'a> {
    pub faces: &'a Faces,
    pub note: &'a str,
}

/// Asked with the picture. The answer is what the others work from.
pub fn look(faces: &Faces) -> String {
    let who = if faces.named.is_empty() {
        "Nobody in it is known by name.".to_string()
    } else {
        format!("People in it: {}. Use their names.", faces.described())
    };
    format!(
        "Look closely at this photo. {who}\n\
         Tell someone who can't see it, in 2 or 3 short sentences: who is there, what each one is doing right now, how \
         they hold themselves, and one small thing that stands out. Only what you can clearly see."
    )
}

/// Asks for a few lines for each photo. All of them have the same tone.
/// `said` is what other photos of the trip say already.
pub fn lines(tone: Tone, language: &str, photos: &[Noted], said: &[&str]) -> String {
    let mut ask = String::from("Photos from one day of a family trip:\n\n");
    for (i, p) in photos.iter().enumerate() {
        let who = if p.faces.named.is_empty() {
            "Nobody in it is known by name.".to_string()
        } else {
            format!("In it: {}.", p.faces.described())
        };
        ask += &format!("Photo {}. {who} {}\n", i + 1, p.note);
    }
    ask += &format!(
        "\nWrite the line that stands under each photo in the family's travel album, in {language}. Write it {}.\n\n\
         Lines in this tone, from another trip:\n",
        tone.how()
    );
    for example in tone.examples() {
        ask += &format!("- {example}\n");
    }
    ask += "\nThe reader sees the photo, so don't describe it. ";
    ask += match tone {
        Tone::Smile => {
            "Call people by the names given for that photo, at least one in every line, and never \"the man\" or \"the \
             girl\". Use no other names. Only kind jokes, about what they are doing: nothing about danger, looks or \
             clothes, and no joke that needs explaining, such as one with \"because\"."
        }
        // Without a name to tease, it soon makes up a whole day.
        Tone::Diary => {
            "Don't name anyone. Everything in the line must be there in the photo: not how long it took, what it \
             tasted like, what hurt, or what anyone thought or wanted."
        }
    };
    ask += " Make up no events and no talk, and don't guess how people are related.\n\
            Plain words, the way people really talk: no poetry, no puns. Leave out places, dates and the weather. One \
            sentence of 4 to 16 words.\n";
    if !said.is_empty() {
        ask += &format!(
            "Already written for this trip, so say something else:\n- {}\n",
            said.join("\n- ")
        );
    }
    ask + "\nWrite three lines for each photo, each with another idea. Answer with the lines alone, like this:\n\
           1a. ...\n1b. ...\n1c. ..."
}

/// How long that answer may be.
pub fn most(photos: usize) -> u32 {
    (photos * EACH * 40) as u32
}

/// The lines for each photo in an answer.
pub fn read(answer: &str, photos: usize) -> Vec<Vec<String>> {
    let mut out = vec![Vec::new(); photos];
    for line in answer.lines() {
        let line = line.trim().trim_start_matches(['-', '*', ' ']);
        let digits = line.chars().take_while(char::is_ascii_digit).count();
        let Ok(n) = line[..digits].parse::<usize>() else {
            continue;
        };
        let rest = line[digits..]
            .trim_start_matches(|c: char| ('a'..='c').contains(&c))
            .strip_prefix(['.', ')', ':']);
        if let (Some(rest), true) = (rest, (1..=photos).contains(&n)) {
            out[n - 1].push(rest.trim().to_string());
        }
    }
    out
}

/// Asks which of a photo's lines is best, by its number.
pub fn pick(note: &str, lines: &[String]) -> String {
    let all: String = lines
        .iter()
        .enumerate()
        .map(|(i, l)| format!("{}. {l}\n", i + 1))
        .collect();
    format!(
        "A photo in a family's travel album shows this: {note}\n\n\
         Which of these lines should stand under it?\n{all}\n\
         First rule out every line that claims something the photo can't show: pain, heat, taste, talk, thoughts, a \
         reason, how long it took, or something that happened before or after. Rule out remarks about looks, \
         clothes or danger too. A joke that nobody would take for a fact is fine. Of the rest, take the warmest and \
         most natural one. Answer with its number alone."
    )
}

/// The line that was picked, or the first when the answer is no number.
pub fn picked(answer: &str, lines: &[String]) -> Option<String> {
    let n: String = answer.chars().filter(char::is_ascii_digit).collect();
    n.parse::<usize>()
        .ok()
        .and_then(|n| lines.get(n.checked_sub(1)?))
        .or(lines.first())
        .cloned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::names::Named;

    fn dana() -> Faces {
        Faces {
            named: vec![Named {
                name: "Dana".into(),
                x: 0.5,
            }],
            ..Default::default()
        }
    }

    #[test]
    fn a_name_brings_a_smile_and_the_rest_is_a_diary() {
        let strangers = Faces {
            others: 2,
            others_close: 2,
            ..Default::default()
        };
        assert_eq!(Tone::of(&dana()), Tone::Smile);
        assert_eq!(Tone::of(&strangers), Tone::Diary);
        assert_eq!(Tone::of(&Faces::default()), Tone::Diary);
    }

    #[test]
    fn lines_are_read_by_photo() {
        let answer = "Here they are:\n1a. Dana, busy.\n1b) Dana, still busy.\n\n2a. We stayed.\n**2b. no\n3a. Too many\n2c";
        let read = read(answer, 2);
        assert_eq!(read[0], ["Dana, busy.", "Dana, still busy."]);
        assert_eq!(read[1], ["We stayed.", "no"]);
    }

    #[test]
    fn a_pick_is_always_one_of_the_lines() {
        let lines = ["one".to_string(), "two".to_string()];
        assert_eq!(picked("2", &lines).unwrap(), "two");
        assert_eq!(picked("2.", &lines).unwrap(), "two");
        for odd in ["", "0", "7", "neither"] {
            assert_eq!(picked(odd, &lines).unwrap(), "one");
        }
        assert_eq!(picked("1", &[]), None);
    }
}
