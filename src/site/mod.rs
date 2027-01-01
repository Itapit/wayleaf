//! Finished sites: plain files, one folder a trip, that open anywhere.
//!
//! A trip's site is in its own folder (`Trips/<trip>/site`) and needs
//! nothing outside it. The home site (`Trips/.home`) lists the trips.

mod colour;
pub mod design;
pub mod films;
pub mod map;
pub mod pictures;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use chrono::{Datelike, NaiveDate, NaiveDateTime, Utc};
use minijinja::value::Serde;
use minijinja::{context, AutoEscape, Environment, Value};
use rust_embed::RustEmbed;
use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::app::App;
use crate::engine::Library;
use crate::jobs::{Event, Handle, Job};
use crate::paths::write_replace;
use crate::story::{self, special::Special};
use crate::trips::{Built, MapDetail, Style, Ticket, TicketKind, Trip, TripPhoto};
use design::{Design, Shot, Template};
use pictures::Picture;

#[derive(RustEmbed)]
#[folder = "src/site/fonts"]
#[include = "*.woff2"]
struct Fonts;

const BASE: &str = include_str!("look/base.css");
const SCRIPT: &str = include_str!("look/site.js");

/// What a trip's card on the home site is drawn like.
fn kind(style: Style) -> &'static str {
    match style {
        Style::Trek => "trek",
        Style::Beach => "beach",
        Style::City => "city",
        Style::Road => "road",
        Style::Classic => "classic",
    }
}

fn sheet_of(template: Template) -> &'static str {
    match template {
        Template::Joke => include_str!("pages/joke.css"),
        Template::Way => include_str!("pages/way.css"),
        Template::Diary => include_str!("pages/diary.css"),
    }
}

/// Which characters each font file is for, so a page loads only what it shows.
const RANGES: [(&str, &str); 3] = [
    (
        "hebrew",
        "U+307-308,U+5B0-5BC,U+5BE-5BF,U+5C1-5C2,U+5C7,U+5D0-5EA,U+5F2-5F4,U+20AA,U+FB2A-FB4B",
    ),
    (
        "latin-ext",
        "U+100-130,U+132-151,U+154-17F,U+192,U+218-21B,U+237,U+1E80-1E85,U+1E9E",
    ),
    (
        "latin",
        "U+20-7E,U+A0-FF,U+131,U+152-153,U+2C6,U+2DA,U+2DC,U+2013-2014,U+2018-201A,U+201C-201E,U+2022,U+2026,U+20AC,U+2212",
    ),
];

/// The files of a site, and which of them are still in use.
struct Folder {
    dir: PathBuf,
    used: HashSet<PathBuf>,
}

impl Folder {
    fn new(dir: PathBuf) -> Result<Self> {
        std::fs::create_dir_all(&dir)
            .with_context(|| format!("{} couldn't be made", dir.display()))?;
        Ok(Self {
            dir,
            used: HashSet::new(),
        })
    }

    fn put(&mut self, name: &str, bytes: &[u8]) -> Result<()> {
        let path = self.dir.join(name);
        self.used.insert(path.clone());
        if std::fs::read(&path).is_ok_and(|now| now == bytes) {
            return Ok(());
        }
        write_replace(&path, bytes)
            .with_context(|| format!("{} couldn't be written", path.display()))
    }

    /// A file named after what is in it, so browsers may keep it for good.
    fn put_named(&mut self, name: &str, end: &str, bytes: &[u8]) -> Result<String> {
        let hash: String = Sha256::digest(bytes)[..4]
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        let name = format!("assets/{name}-{hash}.{end}");
        self.put(&name, bytes)?;
        Ok(name)
    }

    /// The style sheet with the fonts it names.
    fn put_look(&mut self, look: &str) -> Result<String> {
        let mut css = String::new();
        for (family, file, weight) in [
            ("Karantina", "karantina-{}-700-normal", "700"),
            ("Bellefair", "bellefair-{}-400-normal", "400"),
            ("Assistant", "assistant-{}-wght-normal", "200 800"),
            ("Rubik", "rubik-{}-wght-normal", "300 900"),
            ("Suez One", "suez-one-{}-400-normal", "400"),
            ("Secular One", "secular-one-{}-400-normal", "400"),
            (
                "Frank Ruhl Libre",
                "frank-ruhl-libre-{}-wght-normal",
                "300 900",
            ),
            ("Fredoka", "fredoka-{}-wght-normal", "300 700"),
        ] {
            if !look.contains(family) {
                continue;
            }
            for (letters, range) in RANGES {
                let name = file.replace("{}", letters);
                let font = Fonts::get(&format!("{name}.woff2"))
                    .with_context(|| format!("{name} is missing"))?;
                self.put(&format!("assets/{name}.woff2"), &font.data)?;
                css.push_str(&format!(
                    "@font-face{{font-family:\"{family}\";font-weight:{weight};font-display:swap;\
                     src:url({name}.woff2) format(\"woff2\");unicode-range:{range}}}\n"
                ));
            }
        }
        css.push_str(BASE);
        css.push_str(look);
        self.put_named("style", "css", css.as_bytes())
    }

    /// Take out what an earlier version of the site left behind.
    fn sweep(&self) -> Result<()> {
        for folder in [self.dir.clone(), self.dir.join("assets")] {
            for file in std::fs::read_dir(folder)?.flatten() {
                let path = file.path();
                if path.is_file() && !self.used.contains(&path) {
                    std::fs::remove_file(path)?;
                }
            }
        }
        Ok(())
    }
}

/// How big a folder is, all in all.
pub fn size(dir: &Path) -> u64 {
    walkdir::WalkDir::new(dir)
        .into_iter()
        .flatten()
        .filter_map(|e| e.metadata().ok())
        .filter(|m| m.is_file())
        .map(|m| m.len())
        .sum()
}

/// A trip with a Hebrew title gets its dates and labels in Hebrew too.
pub fn is_hebrew(title: &str) -> bool {
    title.chars().any(|c| ('א'..='ת').contains(&c))
}

const HE_MONTHS: [&str; 12] = [
    "ינואר",
    "פברואר",
    "מרץ",
    "אפריל",
    "מאי",
    "יוני",
    "יולי",
    "אוגוסט",
    "ספטמבר",
    "אוקטובר",
    "נובמבר",
    "דצמבר",
];
const HE_DAYS: [&str; 7] = ["ראשון", "שני", "שלישי", "רביעי", "חמישי", "שישי", "שבת"];

/// "3 April".
fn day_month(d: NaiveDate, he: bool) -> String {
    if he {
        format!("{} ב{}", d.day(), HE_MONTHS[d.month0() as usize])
    } else {
        d.format("%-d %B").to_string()
    }
}

pub fn date(d: NaiveDate, he: bool) -> String {
    if he {
        let day = HE_DAYS[d.weekday().num_days_from_sunday() as usize];
        format!("יום {day}, {}", day_month(d, he))
    } else {
        d.format("%A %-d %B").to_string()
    }
}

/// "3 to 6 April 2026".
pub fn dates(a: NaiveDate, b: NaiveDate, he: bool) -> String {
    let to = if he { "עד" } else { "to" };
    let end = format!("{} {}", day_month(b, he), b.year());
    if a == b {
        end
    } else if (a.year(), a.month()) == (b.year(), b.month()) {
        format!("{} {to} {end}", a.day())
    } else if a.year() == b.year() {
        format!("{} {to} {end}", day_month(a, he))
    } else {
        format!("{} {} {to} {end}", day_month(a, he), a.year())
    }
}

fn paragraphs(text: &str) -> Vec<&str> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect()
}

#[derive(Serialize)]
struct Shown<'a> {
    id: i64,
    #[serde(flatten)]
    picture: &'a Picture,
    /// Its picture is of a video, `clips/<name>.mp4`.
    film: bool,
    aspect: f64,
    caption: &'a str,
    alt: String,
}

/// One photo with what the page needs to show it.
fn shown<'a>(p: &'a TripPhoto, (picture, film): (&'a Picture, bool), he: bool) -> Shown<'a> {
    Shown {
        id: p.photo.id,
        picture,
        film,
        aspect: picture.w as f64 / picture.h.max(1) as f64,
        caption: &p.caption,
        alt: alt(p, he),
    }
}

fn alt(p: &TripPhoto, he: bool) -> String {
    if !p.caption.is_empty() {
        return p.caption.clone();
    }
    match (&p.photo.city, p.photo.taken) {
        (Some(city), Some(at)) => format!(
            "{city}, {}, {}",
            day_month(at.date(), he),
            at.format("%H:%M")
        ),
        (Some(city), None) => city.clone(),
        (None, Some(at)) => format!("{}, {}", day_month(at.date(), he), at.format("%H:%M")),
        (None, None) if p.is_video() => if he { "סרטון" } else { "Video" }.into(),
        (None, None) => if he { "תמונה" } else { "Photo" }.into(),
    }
}

/// A ticket without its private parts. They aren't in here to leak.
#[derive(Serialize)]
struct Stub {
    kind: &'static str,
    title: String,
    from: String,
    to: String,
    starts: Option<String>,
    ends: Option<String>,
    detail: String,
}

fn stub(t: &Ticket, he: bool) -> Stub {
    let kind = match t.kind {
        TicketKind::Flight if he => "טיסה",
        TicketKind::Train if he => "רכבת",
        TicketKind::Bus if he => "אוטובוס",
        TicketKind::Ferry if he => "מעבורת",
        TicketKind::Car if he => "רכב",
        TicketKind::Stay if he => "לינה",
        TicketKind::Entry if he => "כרטיס",
        TicketKind::Other if he => "הזמנה",
        TicketKind::Flight => "Flight",
        TicketKind::Train => "Train",
        TicketKind::Bus => "Bus",
        TicketKind::Ferry => "Ferry",
        TicketKind::Car => "Car",
        TicketKind::Stay => "Stay",
        TicketKind::Entry => "Ticket",
        TicketKind::Other => "Booking",
    };
    let stay = matches!(t.kind, TicketKind::Stay | TicketKind::Car);
    let when = |at: NaiveDateTime| {
        if stay {
            day_month(at.date(), he)
        } else {
            at.format("%H:%M").to_string()
        }
    };
    Stub {
        kind,
        title: t.title.clone(),
        from: t.from.clone(),
        to: t.to.clone(),
        starts: t.starts.map(when),
        ends: t.ends.map(when),
        detail: t.detail.clone(),
    }
}

/// Kilometres as said out loud: 8.4, then 24.
fn km(km: f64) -> String {
    if km < 10.0 {
        format!("{km:.1}")
    } else {
        format!("{km:.0}")
    }
}

/// Anything that can be written as JSON, for a template.
fn value(it: impl Serialize) -> Value {
    Value::from(Serde(it))
}

fn templates() -> Environment<'static> {
    let mut env = Environment::new();
    env.set_auto_escape_callback(|_| AutoEscape::Html);
    for (name, text) in [
        ("trip", include_str!("look/trip.html")),
        ("page", include_str!("pages/page.html")),
        ("home", include_str!("look/home.html")),
        ("map", include_str!("look/map.html")),
    ] {
        env.add_template(name, text)
            .expect("the templates are right");
    }
    env.add_filter("fit", fit);
    env
}

/// What a style sheet needs to know to fit large words on a line: how long
/// the longest is, and how much smaller many of them have to be.
fn fit(words: &str) -> String {
    let longest = words
        .split_whitespace()
        .map(|w| w.chars().count())
        .max()
        .unwrap_or(1);
    let small = match words.chars().count() {
        0..=14 => 1.0,
        15..=24 => 0.82,
        25..=40 => 0.64,
        41..=64 => 0.5,
        _ => 0.4,
    };
    format!("--w:{};--s:{small}", longest.max(3))
}

/// The photos as their small copies look, to choose colours and order by.
fn look_at(dir: &Path, pictures: &HashMap<i64, &Picture>) -> HashMap<i64, Shot> {
    use rayon::prelude::*;
    pictures
        .par_iter()
        .filter_map(|(id, p)| {
            let file = dir.join("img").join(format!("{}-s.webp", p.name));
            let image = image::open(&file)
                .map_err(|e| tracing::warn!("{}: {e}", file.display()))
                .ok()?;
            let shot = Shot {
                aspect: f64::from(p.w) / f64::from(p.h.max(1)),
                look: colour::look(&image.to_rgb8()),
            };
            Some((*id, shot))
        })
        .collect()
}

/// Where a day was: "Petra and Aqaba".
fn place_of(day: &crate::trips::Day, he: bool) -> String {
    let mut towns: Vec<&str> = Vec::new();
    for city in day.photos.iter().filter_map(|p| p.photo.city.as_deref()) {
        if !towns.contains(&city) {
            towns.push(city);
        }
    }
    match towns.as_slice() {
        [] => String::new(),
        [one] => (*one).to_string(),
        [first, .., last] if he => format!("{first}, {last}"),
        [first, .., last] => format!("{first} and {last}"),
    }
}

/// The line that turns the page to what kept turning up.
fn twist(trip: &Trip, special: &Special, he: bool) -> String {
    if let Some(twist) = &trip.twist {
        return twist.clone();
    }
    match &special.joke {
        // The model's word may be in other letters than the page.
        Some(joke) if he == is_hebrew(&joke.many) => {
            if he {
                format!("ואז הגיעו {}", joke.many)
            } else {
                format!("Then came the {}", joke.many)
            }
        }
        _ => String::new(),
    }
}

/// A plan as the page reads it, with photos in the place of their numbers.
fn with_photos(plan: &impl Serialize, by_id: &HashMap<i64, Shown>) -> Value {
    use serde_json::Value as Json;
    fn fill(it: &mut Json, name: &str, photos: &HashMap<i64, Shown>) {
        match it {
            Json::Number(n) if ["photo", "lead", "last", "photos", "wall"].contains(&name) => {
                let photo = n.as_i64().and_then(|id| photos.get(&id));
                *it = serde_json::to_value(photo).unwrap_or_default();
            }
            Json::Array(all) => all.iter_mut().for_each(|one| fill(one, name, photos)),
            Json::Object(all) => all.iter_mut().for_each(|(k, v)| fill(v, k, photos)),
            _ => {}
        }
    }
    let mut it = serde_json::to_value(plan).unwrap_or_default();
    fill(&mut it, "", by_id);
    value(it)
}

/// The trip in one sentence, for its end. `walked` is how far, when every day
/// was recorded.
fn count(
    trip: &Trip,
    special: &Special,
    design: &Design,
    walked: Option<f64>,
    photos: usize,
    he: bool,
) -> String {
    if let (Some(turn), Some(joke)) = (&design.turn, &special.joke) {
        let mut many = joke.many.chars();
        let many: String = many
            .next()
            .map(|c| c.to_uppercase().chain(many).collect())
            .unwrap_or_default();
        return if he {
            format!("{many} ב־{} מתוך {photos} תמונות", turn.times)
        } else {
            format!("{many} in {} of {photos} photos", turn.times)
        };
    }
    let days = trip.days.len();
    let straight = || design.days.iter().filter_map(|d| d.km).sum();
    let km: f64 = walked.unwrap_or_else(straight);
    let days = match (days, he) {
        (1, true) => "יום אחד".to_string(),
        (2, true) => "יומיים".to_string(),
        (n, true) => format!("{n} ימים"),
        (1, false) => "One day".to_string(),
        (n, false) => format!("{n} days"),
    };
    match (design.template == Template::Way && km >= 10.0, he) {
        (true, true) => format!("{days} ו־{km:.0} ק״מ בדרך"),
        (true, false) => format!("{days} and {km:.0} km along the way"),
        (false, _) if photos == 0 => days,
        (false, true) if photos == 1 => format!("{days} ותמונה אחת"),
        (false, true) => format!("{days} ו־{photos} תמונות"),
        (false, false) if photos == 1 => format!("{days} and one photo"),
        (false, false) => format!("{days} and {photos} photos"),
    }
}

pub fn folder(trips: &Path, id: &str) -> PathBuf {
    trips.join(id).join("site")
}

/// Make a trip's site from the trip as it is now.
pub fn build(
    library: &Library,
    trips: &Path,
    trip: &Trip,
    budget: u64,
    film: Option<&Path>,
    job: &Handle,
) -> Result<Built> {
    let home = trips.join(&trip.id);
    let mut folder = Folder::new(folder(trips, &trip.id))?;
    let style = trip.told_as();

    // The photos get what the page and fonts leave.
    let pictures = pictures::make_all(
        library,
        trip,
        &folder.dir,
        &home.join("pictures.json"),
        budget.saturating_sub(900_000),
        job,
    )?;
    // And the videos get what the photos leave.
    let films = films::make_all(
        library,
        film,
        trip,
        &folder.dir,
        &home.join("clips.json"),
        budget.saturating_sub(900_000 + pictures.bytes()),
        job,
    )?;
    let on_site = |id: &i64| {
        let film = || films.by_id.get(id).map(|f| (&f.picture, true));
        pictures.by_id.get(id).map(|p| (p, false)).or_else(film)
    };
    job.step("Drawing the map", 0, 0);
    let gpx = story::read_tracks(&home, trip);
    let all: Vec<_> = trip.photos().map(|p| p.photo.clone()).collect();
    let tracks = story::day_tracks(trip, &gpx, &all);
    let numbered = matches!(style, Style::Trek | Style::Road);
    let wide = if style == Style::Road { 2.0 } else { 1.6 };
    let map = map::of(trip, &tracks, numbered, wide);
    // The shape of the hills would give a hidden place away.
    let profile = (style == Style::Trek && trip.map == MapDetail::Exact)
        .then(|| map::profile(trip, &tracks))
        .flatten();

    let he = is_hebrew(&trip.title);
    let there: HashMap<i64, &Picture> = trip
        .photos()
        .filter_map(|p| Some((p.photo.id, on_site(&p.photo.id)?.0)))
        .collect();
    let mut special = Special::load(&home);
    let design = design::of(
        trip,
        &special,
        &look_at(&folder.dir, &there),
        &tracks,
        profile.is_some(),
        he,
        &design::recent(trips, &trip.id),
    );
    if special.used.as_ref() != Some(&design.used()) {
        special.used = Some(design.used());
        special.save(&home)?;
    }
    let by_id: HashMap<i64, Shown> = trip
        .photos()
        .filter_map(|p| Some((p.photo.id, shown(p, on_site(&p.photo.id)?, he))))
        .collect();

    let tickets: Vec<&Ticket> = trip.tickets.iter().filter(|t| t.shown).collect();
    let on = |t: &Ticket, d: NaiveDate| t.starts.is_some_and(|s| s.date() == d);
    let mut days = Vec::new();
    for (i, day) in trip.days.iter().enumerate() {
        let effort = tracks
            .iter()
            .find(|t| t.date == day.date && !t.parts.is_empty())
            .map(|t| {
                context! {
                    km => km(t.effort.km),
                    up => (t.effort.up_m / 10.0).round() as i64 * 10,
                    down => (t.effort.down_m / 10.0).round() as i64 * 10,
                }
            });
        // Nothing to show for this day. The others keep their numbers.
        let told = day.yours && !(day.title.trim().is_empty() && day.text.trim().is_empty());
        if !day.photos.iter().any(|p| by_id.contains_key(&p.photo.id))
            && !told
            && effort.is_none()
            && !tickets.iter().any(|t| on(t, day.date))
        {
            continue;
        }
        let place = place_of(day, he);
        days.push(context! {
            number => i + 1,
            date => date(day.date, he),
            title => day.title.as_str(),
            place => if place == day.title || !day.headline { "" } else { place.as_str() },
            text => value(paragraphs(&day.text)),
            effort,
            tickets => tickets.iter().filter(|t| on(t, day.date)).map(|t| value(stub(t, he))).collect::<Vec<_>>(),
            plan => with_photos(&design.days[i], &by_id),
        });
    }
    let apart: Vec<Stub> = tickets
        .iter()
        .filter(|t| !trip.days.iter().any(|d| on(t, d.date)))
        .map(|t| stub(t, he))
        .collect();
    let whole = tracks
        .iter()
        .filter(|t| !t.parts.is_empty())
        .map(|t| t.effort)
        .reduce(crate::gpx::Effort::plus);
    let all_walked = tracks.iter().all(|t| !t.parts.is_empty());
    let on_foot = whole.as_ref().filter(|_| all_walked).map(|e| e.km);
    let whole = whole.map(|e| {
        context! {
            km => km(e.km),
            up => (e.up_m / 10.0).round() as i64 * 10,
            walked => tracks.iter().filter(|t| !t.parts.is_empty()).count(),
        }
    });

    folder.put("icon.svg", include_bytes!("look/icon.svg"))?;
    let env = templates();
    let css = folder.put_look(&format!(
        "{}{}{}",
        design.css,
        include_str!("pages/page.css"),
        sheet_of(design.template)
    ))?;
    let js = folder.put_named("site", "js", SCRIPT.as_bytes())?;
    let page = env.get_template("trip")?.render(context! {
        design => with_photos(&design, &by_id),
        twist => twist(trip, &special, he),
        count => count(trip, &special, &design, on_foot, pictures.by_id.len(), he),
        all => trip.photos().filter_map(|p| by_id.get(&p.photo.id)).map(value).collect::<Vec<_>>(),
        numbered,
        title => trip.title.as_str(),
        subtitle => trip.subtitle.as_str(),
        he,
        dates => dates(trip.start, trip.end, he),
        intro => value(paragraphs(&trip.intro)),
        cover => value(pictures.cover.as_ref().or(films.cover.as_ref())),
        cover_alt => trip.cover_photo().map(|p| alt(p, he)),
        searchable => trip.searchable,
        css,
        js,
        days => &days,
        tickets => value(&apart),
        effort => &whole,
        map => value(&map),
        profile => value(&profile),
    })?;
    // Last, so the page never names a file that isn't there yet.
    folder.put("index.html", page.as_bytes())?;
    folder.sweep()?;
    for path in &pictures.skipped {
        tracing::warn!("left out of {}: {path}", trip.id);
    }
    Ok(Built {
        at: Utc::now(),
        rev: trip.rev,
        bytes: size(&folder.dir),
        photos: pictures.by_id.len(),
        videos: films.by_id.len(),
        without: films.without,
    })
}

fn ridge_of(trips: &Path, trip: &Trip) -> Option<String> {
    if trip.told_as() != Style::Trek || trip.map != MapDetail::Exact {
        return None;
    }
    let gpx = story::read_tracks(&trips.join(&trip.id), trip);
    let all: Vec<_> = trip.photos().map(|p| p.photo.clone()).collect();
    map::profile(trip, &story::day_tracks(trip, &gpx, &all)).map(|p| p.area)
}

pub fn home_folder(trips: &Path) -> PathBuf {
    trips.join(".home").join("preview")
}

/// Make the site that holds all trips, linked in their folders.
pub fn build_home(trips_dir: &Path, trips: &[Trip], title: &str) -> Result<Built> {
    #[derive(Serialize)]
    struct Card {
        title: String,
        subtitle: String,
        dates: String,
        look: &'static str,
        href: String,
        cover: Option<String>,
        colour: String,
        w: u32,
        h: u32,
        small: Option<String>,
        small_w: u32,
        /// The walk's own hills, along the bottom of its cover.
        ridge: Option<String>,
    }
    let mut folder = Folder::new(home_folder(trips_dir))?;
    std::fs::create_dir_all(folder.dir.join("img"))?;
    let mut years: Vec<(i32, Vec<Card>)> = Vec::new();
    let mut places = Vec::new();
    let mut photos = 0;
    let mut used = HashSet::new();
    for trip in trips {
        let site = self::folder(trips_dir, &trip.id);
        let href = format!("../../{}/site/index.html", trip.id);
        let Some(built) = trip
            .built
            .as_ref()
            .filter(|_| site.join("index.html").is_file())
        else {
            continue;
        };
        photos += built.photos;
        // The cover, shrunk once more from the trip's own site.
        let cover = trip.cover_photo().and_then(|p| {
            let mut what = format!("{}{:?}{}", p.photo.hash, p.crop, trip.id);
            if let Some(cut) = p.cut() {
                // Another part has another first picture.
                what += &format!("{cut:?}");
            }
            let name: String = Sha256::digest(what)[..6]
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect();
            pictures::card(&site, &trip.id, trips_dir, &folder.dir.join("img"), &name)
                .map_err(|e| tracing::warn!("cover of {}: {e:#}", trip.id))
                .ok()
        });
        if let Some(c) = &cover {
            used.insert(c.name.clone());
        }
        let year = trip.start.format("%Y").to_string().parse().unwrap_or(0);
        if years.last().is_none_or(|(y, _)| *y != year) {
            years.push((year, Vec::new()));
        }
        let ridge = ridge_of(trips_dir, trip);
        let card = Card {
            ridge,
            title: trip.title.clone(),
            subtitle: trip.subtitle.clone(),
            dates: dates(trip.start, trip.end, is_hebrew(&trip.title)),
            look: kind(trip.told_as()),
            href,
            colour: cover
                .as_ref()
                .map_or("#ccd5d0".into(), |c| c.colour.clone()),
            w: cover.as_ref().map_or(3, |c| c.w),
            h: cover.as_ref().map_or(2, |c| c.h),
            small_w: cover.as_ref().map_or(0, |c| c.small_w),
            cover: cover.as_ref().map(|c| format!("img/{}.webp", c.name)),
            small: cover.as_ref().map(|c| format!("img/{}-s.webp", c.name)),
        };
        if let Some((_, cards)) = years.last_mut() {
            cards.push(card);
        }
        let at: Vec<(f64, f64)> = trip.photos().filter_map(TripPhoto::at).collect();
        if trip.map != MapDetail::Off && !at.is_empty() {
            let n = at.len() as f64;
            let mid = at
                .iter()
                .fold((0.0, 0.0), |s, p| (s.0 + p.0 / n, s.1 + p.1 / n));
            places.push((mid, places.len() + 1, trip.title.clone()));
        }
    }
    for file in std::fs::read_dir(folder.dir.join("img"))?.flatten() {
        let name = file.file_name().to_string_lossy().to_string();
        if !used.contains(name.split(['.', '-']).next().unwrap_or("")) {
            std::fs::remove_file(file.path())?;
        }
    }
    let map = (!places.is_empty()).then(|| map::world(&places));
    let count: usize = years.iter().map(|(_, c)| c.len()).sum();
    let css = folder.put_look(include_str!("look/home.css"))?;
    folder.put("icon.svg", include_bytes!("look/icon.svg"))?;
    let searchable = trips.iter().all(|t| t.searchable) && count > 0;
    let he = is_hebrew(title);
    let page = templates().get_template("home")?.render(context! {
        title,
        he,
        css,
        years => value(&years),
        map => value(&map),
        count,
        photos,
        searchable,
    })?;
    folder.put("index.html", page.as_bytes())?;
    folder.sweep()?;
    Ok(Built {
        at: Utc::now(),
        rev: 0,
        bytes: size(&folder.dir),
        photos: count,
        videos: 0,
        without: Vec::new(),
    })
}

/// Make a trip's site and note it on the trip.
/// Make a trip's site in the background.
pub fn start(app: &App, id: &str) -> Job {
    let (own, trip) = (app.clone(), id.to_string());
    app.jobs
        .start("build", Some(id.into()), move |job| async move {
            let built = tokio::task::spawn_blocking({
                let (own, trip) = (own.clone(), trip.clone());
                move || build_and_note(&own, &trip, &job)
            })
            .await??;
            own.jobs.send(Event::Trip { id: trip });
            Ok(Some(serde_json::to_value(built.built)?))
        })
}

pub fn build_and_note(app: &App, id: &str, job: &Handle) -> Result<Trip> {
    let library = app.need_library()?;
    let trip = app.trips.load(id)?;
    let budget = u64::from(app.settings().site_budget_mb) * 1_000_000;
    let film = crate::film::program(&app.paths);
    let built = build(
        &library,
        &app.paths.trips,
        &trip,
        budget,
        film.as_deref(),
        job,
    )?;
    app.trips.note(id, |t| t.built = Some(built))
}
