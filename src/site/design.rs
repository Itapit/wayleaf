//! How a trip's page is built. Each of the three pages tells another kind of
//! story, and each is put together from parts that fit this trip: by rule,
//! from its photos, so that the same trip always gives the same page. Only
//! the words come from a model or the person.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use chrono::Timelike;
use serde::{Deserialize, Serialize};

use super::colour::{self, Field, Hsl, Look};
use crate::geo;
use crate::gpx::DayTrack;
use crate::story::plan::{self, seed, Kind, Part, Seen};
use crate::story::special::{self, Special};
use crate::trips::{MapDetail, Size, Style, Trip, TripPhoto};

/// What a page is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Template {
    /// One thing kept turning up, and the page is about it.
    Joke,
    /// From place to place, along one line.
    Way,
    /// Day after day, each its own story. Any trip can be told so.
    Diary,
}

/// How a page begins.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Opening {
    /// The title on a photo that fills the screen.
    Cover,
    /// The title on a colour, and the photo over its edge.
    Poster,
    /// Title and photo side by side.
    Split,
    /// The photo in a wide frame, the title beneath.
    Frame,
    /// The map first.
    Map,
    /// The walk's own hills cut the photo.
    Hills,
}

/// How a page ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Ending {
    /// One last photo, as wide as the screen.
    Last,
    /// The trip in one sentence.
    Count,
    /// All photos once more, small.
    Sheet,
}

/// How a day begins.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Start {
    /// The headline on the day's first photo.
    Over,
    /// The headline on a field of colour.
    Field,
    /// The headline beside a photo.
    Side,
    /// A photo first, then the headline.
    Under,
    /// Only words.
    Plain,
}

/// The letters of a page: two families that go together.
struct Letters {
    name: &'static str,
    css: &'static str,
    /// The pages they suit.
    on: &'static [Template],
}

/// `--top` is how large the largest heading gets, against its own letters:
/// some are drawn smaller than others. `--wide` is how wide one letter is.
const LETTERS: [Letters; 7] = {
    use Template::*;
    [
        Letters {
            name: "suez",
            css: "--display:'Suez One',Georgia,serif;--body:Assistant,system-ui,sans-serif;--heavy:400;--top:7rem;--wide:.56;--tight:1;--track:-.01em",
            on: &[Joke, Diary],
        },
        Letters {
            name: "fredoka",
            css: "--display:Fredoka,system-ui,sans-serif;--body:Assistant,system-ui,sans-serif;--heavy:600;--top:7rem;--wide:.57;--tight:.96;--track:-.02em",
            on: &[Joke],
        },
        Letters {
            name: "karantina",
            css: "--display:Karantina,Impact,sans-serif;--body:Assistant,system-ui,sans-serif;--heavy:700;--top:11.5rem;--wide:.36;--tight:.82;--track:0em",
            on: &[Joke, Way, Diary],
        },
        Letters {
            name: "secular",
            css: "--display:'Secular One',system-ui,sans-serif;--body:Assistant,system-ui,sans-serif;--heavy:400;--top:6.75rem;--wide:.57;--tight:1;--track:-.015em",
            on: &[Joke, Way],
        },
        Letters {
            name: "rubik",
            css: "--display:Rubik,system-ui,sans-serif;--body:Rubik,system-ui,sans-serif;--heavy:800;--top:6.25rem;--wide:.64;--tight:.98;--track:-.035em",
            on: &[Way, Diary],
        },
        Letters {
            name: "frank",
            css: "--display:'Frank Ruhl Libre',Georgia,serif;--body:Assistant,system-ui,sans-serif;--heavy:800;--top:7rem;--wide:.53;--tight:.98;--track:-.02em",
            on: &[Way, Diary],
        },
        Letters {
            name: "bellefair",
            css: "--display:Bellefair,Georgia,serif;--body:Assistant,system-ui,sans-serif;--heavy:400;--top:8.5rem;--wide:.5;--tight:.92;--track:-.01em",
            on: &[Diary],
        },
    ]
};

/// What a trip's page looked like, so that it stays so, and the next trips
/// look different.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Used {
    pub template: Template,
    pub opening: Opening,
    pub letters: String,
}

/// A photo as the page sees it: its shape on the site and its colours.
#[derive(Debug, Clone, Copy)]
pub struct Shot {
    pub aspect: f64,
    pub look: Look,
}

#[derive(Debug, Clone, Serialize)]
pub struct DayPlan {
    pub start: Start,
    /// Dark words on its first photo.
    pub dark: bool,
    /// The photo the day begins with, when that is apart from the others.
    pub lead: Option<i64>,
    pub parts: Vec<Block>,
    /// Pale, behind the day.
    pub paper: Field,
    /// Strong, behind its headline.
    pub field: Field,
    /// Where the line comes in and goes out, from 0 to 100.
    pub line: Option<(f64, f64)>,
    /// From where the night before was, in kilometres.
    pub km: Option<f64>,
}

/// A part of a day with its photos by number.
#[derive(Debug, Clone, Serialize)]
pub struct Block {
    pub kind: Kind,
    pub photos: Vec<i64>,
    pub flip: bool,
    /// Its ground, when it is dark there.
    pub night: Option<Field>,
    pub line: Option<(f64, f64)>,
    /// The line is on the right half here.
    pub right: bool,
    /// Two or three that lie flat get a row each on a phone.
    pub flat: bool,
}

/// The joke: a photo beside the line about it, then all the others.
#[derive(Debug, Clone, Serialize)]
pub struct Turn {
    pub photo: i64,
    pub wall: Vec<i64>,
    pub field: Field,
    /// How many photos it is in.
    pub times: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct Design {
    pub template: Template,
    pub opening: Opening,
    pub ending: Ending,
    pub paper: Field,
    pub field: Field,
    /// Words on the cover: dark ones on a light sky.
    pub dark_words: bool,
    pub turn: Option<Turn>,
    pub last: Option<i64>,
    /// Where the line ends.
    pub home: Option<f64>,
    /// By the trip's days, also those that aren't shown.
    pub days: Vec<DayPlan>,
    #[serde(skip)]
    pub letters: &'static str,
    #[serde(skip)]
    pub css: String,
}

impl Design {
    pub fn used(&self) -> Used {
        Used {
            template: self.template,
            opening: self.opening,
            letters: self.letters.into(),
        }
    }
}

/// How the trips made last look, the newest first.
pub fn recent(trips: &Path, but: &str) -> Vec<Used> {
    let mut all: Vec<_> = std::fs::read_dir(trips)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_name() != but)
        .filter_map(|e| {
            let used = Special::load(&e.path()).used?;
            let at = e.path().join("trip.json").metadata().ok()?.created();
            Some((at.ok(), e.file_name(), used))
        })
        .collect();
    all.sort_by(|a, b| (b.0, &b.1).cmp(&(a.0, &a.1)));
    all.into_iter().take(3).map(|(_, _, used)| used).collect()
}

/// Farther apart than this is another place.
const PLACE_KM: f64 = 12.0;

/// Where each day's photos were, and how far the line swings at each.
struct Line {
    /// By photo, from 0 to 100.
    at: HashMap<i64, f64>,
    /// By day: kilometres from where the day before ended.
    km: Vec<Option<f64>>,
}

/// Where the trip went: when it kept going from place to place, and a page
/// may say so.
fn line(trip: &Trip, tracks: &[DayTrack], he: bool) -> Option<Line> {
    let place = |p: &TripPhoto| {
        let at = p.at()?;
        Some(if trip.map == MapDetail::Rough {
            super::map::blur(at)
        } else {
            at
        })
    };
    if trip.map == MapDetail::Off {
        return None;
    }
    let days: Vec<Vec<(i64, (f64, f64))>> = trip
        .days
        .iter()
        .map(|d| {
            let there = d.photos.iter();
            there
                .filter_map(|p| Some((p.photo.id, place(p)?)))
                .collect()
        })
        .collect();
    // Where each day ended, as far as the photos know.
    let mut ends: Vec<(f64, f64)> = Vec::new();
    let mut places: Vec<(f64, f64)> = Vec::new();
    let (mut moves, mut new) = (0, 0);
    let mut km = Vec::new();
    for day in &days {
        let Some(&(_, end)) = day.last() else {
            km.push(None);
            continue;
        };
        let gone = ends.last().map(|&before| geo::km(before, end));
        km.push(gone);
        if gone.is_none_or(|g| g > PLACE_KM) {
            moves += 1;
            if !places.iter().any(|p| geo::km(*p, end) < PLACE_KM) {
                places.push(end);
                new += 1;
            }
        }
        ends.push(end);
    }
    let walked = tracks.iter().filter(|t| !t.parts.is_empty()).count();
    // Outings from one base aren't a way: most days end somewhere new.
    let kept_going = new >= 3 && new * 5 >= ends.len() * 3;
    let on_foot = trip.told_as() == Style::Trek && ends.len() >= 2 && (walked >= 2 || moves >= 2);
    if !(kept_going || on_foot) {
        return None;
    }

    // East is right, unless the way went mostly north or south: then that
    // moves the line, or it would fall straight down.
    let all: Vec<(f64, f64)> = days.iter().flatten().map(|(_, at)| *at).collect();
    let squeeze = all.first()?.0.to_radians().cos().max(0.2);
    let span = |of: &dyn Fn(&(f64, f64)) -> f64| {
        let least = all.iter().map(of).fold(f64::MAX, f64::min);
        let most = all.iter().map(of).fold(f64::MIN, f64::max);
        (least, (most - least).max(1e-6))
    };
    let (west, wide) = span(&|a| a.1 * squeeze);
    let (south, high) = span(&|a| a.0);
    let sideways = wide * 1.6 >= high;
    let x = |at: (f64, f64)| {
        let share = if sideways {
            (at.1 * squeeze - west) / wide
        } else if he {
            1.0 - (at.0 - south) / high
        } else {
            (at.0 - south) / high
        };
        10.0 + share * 80.0
    };
    let at = days.iter().flatten().map(|&(id, at)| (id, x(at))).collect();
    // A recorded walk says how long it was. A straight line beside it would
    // only contradict that.
    if walked > 0 {
        km.fill(None);
    }
    Some(Line { at, km })
}

fn daylight(p: &TripPhoto, shot: &Shot) -> (f64, bool) {
    let hour = p
        .photo
        .taken
        .map_or(12.0, |t| f64::from(t.hour()) + f64::from(t.minute()) / 60.0);
    let late = !(5.0..19.0).contains(&hour);
    (hour, shot.look.light < if late { 0.36 } else { 0.13 })
}

/// A strong ground for a photo's colour, as light as the hour.
fn strong(p: &TripPhoto, shot: &Shot) -> Field {
    let (hour, night) = daylight(p, shot);
    let light = if night { 0.13 } else { colour::daylight(hour) };
    colour::field(shot.look.main, light.min(0.76))
}

fn paper(of: Hsl) -> Field {
    colour::field(Hsl(of.0, of.1 * 0.7, of.2), 0.945)
}

fn pick<T: Copy + PartialEq>(from: &[T], avoid: &[T], n: u64) -> Option<T> {
    let fresh: Vec<T> = from
        .iter()
        .copied()
        .filter(|t| !avoid.contains(t))
        .collect();
    let pool = if fresh.is_empty() { from } else { &fresh };
    (!pool.is_empty()).then(|| pool[(n % pool.len() as u64) as usize])
}

/// Which pages suit the trip. The diary always does.
pub fn fitting(trip: &Trip, special: &Special, tracks: &[DayTrack]) -> Vec<Template> {
    let mut out = Vec::new();
    if special::joke(trip, special).is_some() {
        out.push(Template::Joke);
    }
    if line(trip, tracks, false).is_some() {
        out.push(Template::Way);
    }
    out.push(Template::Diary);
    out
}

/// Everything about the page but its words. `shots` has the photos that are
/// on the site, `hills` is whether the walk's heights can be shown.
pub fn of(
    trip: &Trip,
    special: &Special,
    shots: &HashMap<i64, Shot>,
    tracks: &[DayTrack],
    hills: bool,
    he: bool,
    recent: &[Used],
) -> Design {
    let fits = fitting(trip, special, tracks);
    let template = special.pick.filter(|t| fits.contains(t)).unwrap_or(fits[0]);
    let n = seed(&trip.id);
    let was = special.used.as_ref().filter(|u| u.template == template);

    let cover = trip
        .cover_photo()
        .and_then(|p| Some((p, shots.get(&p.photo.id)?)));
    let main = cover.map_or(Hsl(0.45, 0.2, 0.5), |(_, s)| s.look.main);
    let on_photo = cover
        .is_some_and(|(_, s)| s.aspect > 1.2 && s.look.calm && !(0.36..0.52).contains(&s.look.top));
    let mapped = trip.map != MapDetail::Off && trip.photos().any(|p| p.at().is_some());

    // The openings that fit, and one of them that the last trips didn't have.
    let mut openings = Vec::new();
    if template == Template::Way && hills && cover.is_some() {
        openings.push(Opening::Hills);
    } else {
        if on_photo {
            openings.push(Opening::Cover);
        }
        match cover.map(|(_, s)| s.aspect) {
            Some(a) if a < 1.2 => openings.push(Opening::Split),
            Some(_) => openings.extend([Opening::Poster, Opening::Frame, Opening::Split]),
            None => openings.push(Opening::Poster),
        }
        if template == Template::Way && mapped {
            openings.push(Opening::Map);
        }
    }
    let avoid: Vec<Opening> = recent.iter().map(|u| u.opening).collect();
    let opening = was
        .map(|u| u.opening)
        .filter(|o| openings.contains(o))
        .or_else(|| pick(&openings, &avoid, n >> 8))
        .unwrap_or(Opening::Poster);

    let suited: Vec<&'static str> = LETTERS
        .iter()
        .filter(|l| l.on.contains(&template))
        .map(|l| l.name)
        .collect();
    let avoid: Vec<&'static str> = suited
        .iter()
        .copied()
        .filter(|l| recent.iter().any(|u| u.letters == *l))
        .collect();
    let letters = was
        .and_then(|u| suited.iter().copied().find(|l| *l == u.letters))
        .or_else(|| pick(&suited, &avoid, n >> 16))
        .unwrap_or("rubik");
    let css = LETTERS
        .iter()
        .find(|l| l.name == letters)
        .map_or("", |l| l.css);

    // Photos that have a place of their own, so their day goes without them.
    let mut apart: HashSet<i64> = HashSet::new();
    let left = |apart: &HashSet<i64>, id: i64| {
        let day = trip
            .days
            .iter()
            .find(|d| d.photos.iter().any(|p| p.photo.id == id));
        day.map_or(0, |d| {
            let there = d.photos.iter().map(|p| p.photo.id);
            there
                .filter(|i| shots.contains_key(i) && !apart.contains(i))
                .count()
        })
    };
    let turn = (template == Template::Joke)
        .then(|| turn(trip, special, shots, &mut apart, left))
        .flatten();

    let sheet = shots.len() >= 16;
    let last = trip.stills().last().filter(|p| {
        shots.get(&p.photo.id).is_some_and(|s| s.aspect >= 1.2)
            && !apart.contains(&p.photo.id)
            && Some(p.photo.id) != trip.cover
            && left(&apart, p.photo.id) > 3
    });
    let mut endings = vec![Ending::Count];
    if last.is_some() {
        endings.push(Ending::Last);
    }
    if sheet && template == Template::Diary {
        endings.push(Ending::Sheet);
    }
    let ending = match template {
        Template::Joke => Ending::Count,
        _ => pick(&endings, &[], n >> 24).unwrap_or(Ending::Count),
    };
    let last = last.filter(|_| ending == Ending::Last).map(|p| p.photo.id);
    apart.extend(last);

    let line = (template == Template::Way)
        .then(|| line(trip, tracks, he))
        .flatten();
    let days = days(trip, template, shots, &apart, line.as_ref(), n);

    Design {
        template,
        opening,
        ending,
        paper: paper(main),
        field: cover.map_or_else(|| colour::field(main, 0.7), |(p, s)| strong(p, s)),
        dark_words: cover.is_some_and(|(_, s)| s.look.top > 0.5),
        turn,
        last,
        home: days
            .last()
            .and_then(|d| d.parts.last().and_then(|b| b.line).or(d.line))
            .map(|l| l.1),
        days,
        letters,
        css: format!(":root{{{css}}}{}", map_inks(main)),
    }
}

/// The map's sea, land and way, in the page's own colours.
fn map_inks(main: Hsl) -> String {
    let grey = Hsl(main.0, main.1.min(0.35), main.2);
    let way = Hsl(main.0, main.1.max(0.45), 0.5);
    format!(
        ":root{{--sea:{};--land:{};--mark:{}}}",
        colour::field(grey, 0.83).ground,
        colour::field(grey, 0.985).ground,
        colour::field(way, 0.36).ground,
    )
}

/// The best portrait for the turn, and the others for the wall.
fn turn(
    trip: &Trip,
    special: &Special,
    shots: &HashMap<i64, Shot>,
    apart: &mut HashSet<i64>,
    left: impl Fn(&HashSet<i64>, i64) -> usize,
) -> Option<Turn> {
    /// More is a wall of the same thing.
    const MOST: usize = 9;
    let (_, again) = special::joke(trip, special)?;
    let free = |id: &i64| {
        Some(*id) != trip.cover
            && trip.photo(*id).is_some_and(|p| p.size != Size::Wide)
            && shots.contains_key(id)
    };
    let mut portraits: Vec<i64> = again.portraits.iter().copied().filter(free).collect();
    // Upright ones stand up to the words best, and light ones to their ground.
    let worth = |id: &i64| {
        let s = &shots[id];
        let shape = (s.aspect / 0.8).ln().abs();
        shape + if s.look.light < 0.25 { 1.0 } else { 0.0 }
    };
    // Not a day's only photo, unless they all are.
    let alone = |id: &i64| left(apart, *id) < 2;
    let first = portraits.iter().copied().min_by(|a, b| {
        let by = |id| (alone(id), worth(id));
        let ((a, x), (b, y)) = (by(a), by(b));
        a.cmp(&b).then(x.total_cmp(&y))
    })?;
    portraits.retain(|id| *id != first);
    apart.insert(first);
    let mut wall = Vec::new();
    for id in portraits {
        // A day isn't left empty for the wall.
        if wall.len() < MOST && left(apart, id) > 1 {
            apart.insert(id);
            wall.push(id);
        }
    }
    let p = trip.photo(first)?;
    Some(Turn {
        photo: first,
        wall,
        field: strong(p, &shots[&first]),
        times: again.photos.len(),
    })
}

fn days(
    trip: &Trip,
    template: Template,
    shots: &HashMap<i64, Shot>,
    apart: &HashSet<i64>,
    line: Option<&Line>,
    n: u64,
) -> Vec<DayPlan> {
    let mut before: Vec<Start> = Vec::new();
    let mut hue: Option<Hsl> = None;
    // Where the line is when nobody knows better.
    let mut x = line
        .and_then(|l| {
            let mut all = trip.photos();
            all.find_map(|p| l.at.get(&p.photo.id)).copied()
        })
        .unwrap_or(50.0);
    let mut out = Vec::new();
    for (i, day) in trip.days.iter().enumerate() {
        let n = n.rotate_left(i as u32 * 5);
        let mut photos: Vec<(&TripPhoto, Shot)> = day
            .photos
            .iter()
            .filter(|p| !apart.contains(&p.photo.id))
            .filter_map(|p| Some((p, *shots.get(&p.photo.id)?)))
            .collect();

        // The day's colour: of its first good photo that isn't the colour of
        // the day before.
        let every: Vec<(&TripPhoto, Shot)> = day
            .photos
            .iter()
            .filter_map(|p| Some((p, *shots.get(&p.photo.id)?)))
            .collect();
        let toned = every
            .iter()
            .find(|(_, s)| {
                s.look.main.1 > 0.18
                    && s.look.light > 0.2
                    && hue.is_none_or(|h| colour::apart(h, s.look.main) > 0.06)
            })
            .or(every.first());
        let (paper, field) = match toned {
            Some((p, s)) => {
                hue = Some(s.look.main);
                (paper(s.look.main), strong(p, s))
            }
            None => {
                let grey = hue.unwrap_or(Hsl(0.45, 0.2, 0.5));
                (self::paper(grey), colour::field(grey, 0.76))
            }
        };

        let first = photos.first().map(|(p, s)| (p.photo.id, *s, p.size));
        let start = match template {
            // The headline is the line's own stop, or kept short between the
            // photos of the joke.
            Template::Way => Start::Plain,
            Template::Joke if photos.len() < 4 => Start::Plain,
            _ => {
                let mut can = Vec::new();
                if let Some((_, s, size)) = first {
                    let clear = s.look.calm && !(0.36..0.52).contains(&s.look.top);
                    if template == Template::Diary && s.aspect > 1.3 && clear {
                        can.push(Start::Over);
                    }
                    if size != Size::Wide {
                        can.push(Start::Side);
                    }
                    if template == Template::Diary && s.aspect >= 1.2 && photos.len() > 1 {
                        can.push(Start::Under);
                    }
                }
                if photos.len() > 1 || every.is_empty() {
                    can.push(Start::Field);
                }
                let near = &before[before.len().saturating_sub(2)..];
                pick(&can, near, n >> 3).unwrap_or(Start::Plain)
            }
        };
        before.push(start);
        let lead = matches!(start, Start::Over | Start::Side | Start::Under)
            .then(|| photos.remove(0).0.photo.id);

        let seen: Vec<Seen> = photos
            .iter()
            .map(|(p, s)| Seen {
                aspect: s.aspect,
                size: p.size,
                night: daylight(p, s).1,
                said: !p.caption.is_empty(),
            })
            .collect();
        let at = |id: i64| line.and_then(|l| l.at.get(&id)).copied();
        // The headline stands where the day's first photo was taken.
        let came = x;
        if let Some(to) = day.photos.iter().find_map(|p| at(p.photo.id)) {
            x = to;
        }
        let head = line.map(|_| (came, x));
        let parts = plan::lay_out(&seen, n)
            .into_iter()
            .map(|part| block(part, &photos, line.is_some(), &mut x, &at))
            .collect();
        out.push(DayPlan {
            start,
            dark: start == Start::Over && first.is_some_and(|(_, s, _)| s.look.top > 0.5),
            lead,
            parts,
            paper,
            field,
            line: head,
            km: line.and_then(|l| l.km[i]).filter(|km| *km >= 1.0),
        });
    }
    out
}

fn block(
    part: Part,
    photos: &[(&TripPhoto, Shot)],
    lined: bool,
    x: &mut f64,
    at: &impl Fn(i64) -> Option<f64>,
) -> Block {
    let these: Vec<&(&TripPhoto, Shot)> = part.photos.iter().map(|&i| &photos[i]).collect();
    let from = *x;
    if let Some(to) = these.iter().rev().find_map(|(p, _)| at(p.photo.id)) {
        *x = to;
    }
    let darkest = these
        .iter()
        .min_by(|a, b| a.1.look.light.total_cmp(&b.1.look.light));
    Block {
        kind: part.kind,
        flip: part.flip,
        night: darkest
            .filter(|_| part.night)
            .map(|(_, s)| colour::field(s.look.main, 0.11)),
        line: lined.then_some((from, *x)),
        right: (from + *x) / 2.0 > 50.0,
        flat: these.iter().map(|(_, s)| s.aspect).sum::<f64>() > 2.1,
        photos: these.iter().map(|(p, _)| p.photo.id).collect(),
    }
}
