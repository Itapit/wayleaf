//! Finished sites: plain files, one folder a trip, that open anywhere.
//!
//! A trip's site is in its own folder (`Trips/<trip>/site`) and needs
//! nothing outside it. The home site (`Trips/.home`) lists the trips.

pub mod map;
pub mod pictures;

use std::collections::HashSet;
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
use crate::jobs::Handle;
use crate::paths::write_atomic;
use crate::story::{self, shape};
use crate::trips::{Built, MapDetail, Shape, Style, Ticket, TicketKind, Trip, TripPhoto};
use pictures::Picture;

#[derive(RustEmbed)]
#[folder = "src/site/fonts"]
#[include = "*.woff2"]
struct Fonts;

const BASE: &str = include_str!("look/base.css");
const SCRIPT: &str = include_str!("look/site.js");

/// Each kind of trip's name, its colours and letters, and its own page.
fn look(style: Style) -> (&'static str, &'static str, &'static str) {
    macro_rules! look {
        ($name:literal) => {
            (
                $name,
                include_str!(concat!("look/inks/", $name, ".css")),
                include_str!(concat!("look/", $name, ".css")),
            )
        };
    }
    match style {
        Style::Trek => look!("trek"),
        Style::Beach => look!("beach"),
        Style::City => look!("city"),
        Style::Road => look!("road"),
        Style::Classic => look!("classic"),
    }
}

/// A shape's name, and its style sheet unless each style has its own.
fn build_of(shape: Shape) -> (&'static str, Option<&'static str>) {
    match shape {
        Shape::Story => ("story", None),
        Shape::Strip => ("strip", Some(include_str!("look/strip.css"))),
        Shape::Wall => ("wall", Some(include_str!("look/wall.css"))),
        Shape::Atlas => ("atlas", Some(include_str!("look/atlas.css"))),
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
        write_atomic(&path, bytes)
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

    /// The style sheet with the fonts it names. A preview uses the fonts of
    /// the site at `site`.
    fn put_look(&mut self, look: &str, site: &str) -> Result<String> {
        let fonts = if site.is_empty() {
            String::new()
        } else {
            format!("../{site}assets/")
        };
        let mut css = String::new();
        for (family, file, weight) in [
            ("Karantina", "karantina-{}-700-normal", "700"),
            ("Bellefair", "bellefair-{}-400-normal", "400"),
            ("Assistant", "assistant-{}-wght-normal", "200 800"),
            ("Rubik", "rubik-{}-wght-normal", "300 900"),
        ] {
            if !look.contains(family) {
                continue;
            }
            for (letters, range) in RANGES {
                let name = file.replace("{}", letters);
                let font = Fonts::get(&format!("{name}.woff2"))
                    .with_context(|| format!("{name} is missing"))?;
                if site.is_empty() {
                    self.put(&format!("assets/{name}.woff2"), &font.data)?;
                }
                css.push_str(&format!(
                    "@font-face{{font-family:{family};font-weight:{weight};font-display:swap;\
                     src:url({fonts}{name}.woff2) format(\"woff2\");unicode-range:{range}}}\n"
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
    aspect: f64,
    caption: &'a str,
    alt: String,
    size: crate::trips::Size,
    /// The share of the page's width it takes, for choosing a file.
    share: u32,
}

#[derive(Serialize)]
struct RowOut<'a> {
    columns: Vec<ColumnOut<'a>>,
    stacked: bool,
}

#[derive(Serialize)]
struct ColumnOut<'a> {
    aspect: f64,
    photos: Vec<Shown<'a>>,
}

/// One photo with what the page needs to show it.
fn shown<'a>(p: &'a TripPhoto, picture: &'a Picture, he: bool, share: u32) -> Shown<'a> {
    Shown {
        id: p.photo.id,
        picture,
        aspect: picture.w as f64 / picture.h.max(1) as f64,
        caption: &p.caption,
        alt: alt(p, he),
        size: p.size,
        share,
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
        ("story", include_str!("look/story.html")),
        ("strip", include_str!("look/strip.html")),
        ("wall", include_str!("look/wall.html")),
        ("atlas", include_str!("look/atlas.html")),
        ("home", include_str!("look/home.html")),
        ("map", include_str!("look/map.html")),
    ] {
        env.add_template(name, text)
            .expect("the templates are right");
    }
    env
}

/// How the hosting should serve it. Photos never change under their names;
/// search engines stay out unless the person wants them in.
fn hosting(searchable: bool) -> serde_json::Value {
    let mut all = vec![
        serde_json::json!({ "key": "X-Content-Type-Options", "value": "nosniff" }),
        serde_json::json!({ "key": "Referrer-Policy", "value": "strict-origin-when-cross-origin" }),
        serde_json::json!({ "key": "Content-Security-Policy", "value":
            "default-src 'self'; img-src 'self' data:; style-src 'self' 'unsafe-inline'; base-uri 'none'; form-action 'none'" }),
    ];
    if !searchable {
        all.push(serde_json::json!({ "key": "X-Robots-Tag", "value": "noindex, nofollow" }));
    }
    serde_json::json!({
        "$schema": "https://openapi.vercel.sh/vercel.json",
        "headers": [
            { "source": "/(.*)", "headers": all },
            { "source": "/(img|assets)/(.*)", "headers": [
                { "key": "Cache-Control", "value": "public, max-age=31536000, immutable" }
            ]},
        ],
    })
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
    job: &Handle,
) -> Result<Built> {
    let home = trips.join(&trip.id);
    let mut folder = Folder::new(folder(trips, &trip.id))?;
    let style = trip.told_as();
    let (name, ink, own) = look(style);
    let shape = shape::chosen(trip);

    // The photos get what the page, fonts and shared picture leave.
    let pictures = pictures::make_all(
        library,
        trip,
        &folder.dir,
        &home.join("pictures.json"),
        budget.saturating_sub(900_000),
        job,
    )?;
    job.step("Drawing the map", 0, 0);
    let gpx = story::read_tracks(&home, trip);
    let all: Vec<_> = trip.photos().map(|p| p.photo.clone()).collect();
    let tracks = story::day_tracks(trip, &gpx, &all);
    let numbered = matches!(style, Style::Trek | Style::Road);
    let map = map::of(
        trip,
        &tracks,
        numbered,
        if style == Style::Road { 2.0 } else { 1.6 },
    );
    // Beside the page rather than across it, so taller than wide.
    let tall = map::of(trip, &tracks, numbered, 0.66);
    // The shape of the hills would give a hidden place away.
    let profile = (style == Style::Trek && trip.map == MapDetail::Exact)
        .then(|| map::profile(trip, &tracks))
        .flatten();

    let tickets: Vec<&Ticket> = trip.tickets.iter().filter(|t| t.shown).collect();
    let he = is_hebrew(&trip.title);
    let on = |t: &Ticket, d: NaiveDate| t.starts.is_some_and(|s| s.date() == d);
    let mut days = Vec::new();
    for (i, day) in trip.days.iter().enumerate() {
        let mut there = day.clone();
        there
            .photos
            .retain(|p| pictures.by_id.contains_key(&p.photo.id));
        let there: &crate::trips::Day = &there;
        let rows: Vec<RowOut> = story::collage(there, style)
            .into_iter()
            .map(|row| RowOut {
                stacked: row.columns.iter().any(|c| c.photos.len() > 1),
                columns: row
                    .columns
                    .iter()
                    .map(|c| ColumnOut {
                        aspect: (c.aspect * 1000.0).round() / 1000.0,
                        photos: c
                            .photos
                            .iter()
                            .map(|&n| {
                                let p = &there.photos[n];
                                let share = (c.aspect / row.aspect * 100.0).ceil() as u32;
                                shown(p, &pictures.by_id[&p.photo.id], he, share)
                            })
                            .collect(),
                    })
                    .collect(),
            })
            .collect();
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
        days.push(context! {
            number => i + 1,
            date => date(day.date, he),
            title => day.title.as_str(),
            text => value(paragraphs(&day.text)),
            effort,
            tickets => tickets.iter().filter(|t| on(t, day.date)).map(|t| value(stub(t, he))).collect::<Vec<_>>(),
            rows => value(&rows),
            photos => value(there.photos.iter().map(|p| shown(p, &pictures.by_id[&p.photo.id], he, 100)).collect::<Vec<_>>()),
            long => day.text.chars().count() > 180 || tickets.iter().any(|t| on(t, day.date)),
            place => value(tall.as_ref().and_then(|m| m.places[i])),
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
        .reduce(crate::gpx::Effort::plus)
        .map(|e| {
            context! {
                km => km(e.km),
                up => (e.up_m / 10.0).round() as i64 * 10,
                walked => tracks.iter().filter(|t| !t.parts.is_empty()).count(),
            }
        });

    let share = match &pictures.cover {
        Some(cover) => {
            let bytes = pictures::share(&folder.dir, cover)?;
            Some(folder.put_named("share", "jpg", &bytes)?)
        }
        None => None,
    };
    folder.put("icon.svg", include_bytes!("look/icon.svg"))?;
    folder.put(
        "vercel.json",
        &serde_json::to_vec_pretty(&hosting(trip.searchable))?,
    )?;
    let env = templates();
    let draw = |folder: &mut Folder, shape: Shape, at: &str| -> Result<()> {
        let (build, sheet) = build_of(shape);
        let css = folder.put_look(&format!("{ink}{}", sheet.unwrap_or(own)), at)?;
        let js = folder.put_named("site", "js", SCRIPT.as_bytes())?;
        let page = env.get_template("trip")?.render(context! {
            // Where the photos are: here, or for a preview, in the site.
            at,
            look => name,
            shape => build,
            numbered,
            title => trip.title.as_str(),
            subtitle => trip.subtitle.as_str(),
            he,
            dates => dates(trip.start, trip.end, he),
            intro => value(paragraphs(&trip.intro)),
            cover => value(&pictures.cover),
            cover_alt => trip.cover_photo().map(|p| alt(p, he)),
            share => &share,
            // Filled in when it is published, as only then the address is known.
            address => trip.published.as_ref().map(|p| p.url.trim_end_matches('/').to_string()),
            searchable => trip.searchable,
            css,
            js,
            days => &days,
            tickets => value(&apart),
            effort => &whole,
            map => value(if shape == Shape::Atlas { &tall } else { &map }),
            profile => value(&profile),
        })?;
        // Last, so the page never names a file that isn't there yet.
        folder.put("index.html", page.as_bytes())
    };
    draw(&mut folder, shape, "")?;
    // The shapes to choose from, on the same photos. Never published.
    for fit in shape::rank(trip) {
        let mut folder = Folder::new(home.join("shapes").join(build_of(fit.shape).0))?;
        std::fs::create_dir_all(folder.dir.join("assets"))?;
        draw(&mut folder, fit.shape, "../../site/")?;
        folder.sweep()?;
    }
    folder.sweep()?;
    for path in &pictures.skipped {
        tracing::warn!("left out of {}: {path}", trip.id);
    }
    Ok(Built {
        at: Utc::now(),
        rev: trip.rev,
        bytes: size(&folder.dir),
        photos: pictures.by_id.len(),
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

/// Which trips the home site shows, and where they lead.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Home {
    /// Every trip with a site, linked in its folder: for looking at here.
    Preview,
    /// Published trips only, at their addresses.
    Published,
}

impl Home {
    pub fn folder(self, trips: &Path) -> PathBuf {
        trips.join(".home").join(match self {
            Home::Preview => "preview",
            Home::Published => "site",
        })
    }
}

/// Make the site that holds all trips.
pub fn build_home(
    trips_dir: &Path,
    trips: &[Trip],
    title: &str,
    kind: Home,
    address: Option<&str>,
) -> Result<Built> {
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
    let mut folder = Folder::new(kind.folder(trips_dir))?;
    std::fs::create_dir_all(folder.dir.join("img"))?;
    let mut years: Vec<(i32, Vec<Card>)> = Vec::new();
    let mut places = Vec::new();
    let mut photos = 0;
    let mut used = HashSet::new();
    for trip in trips {
        let site = self::folder(trips_dir, &trip.id);
        let href = match (kind, &trip.published) {
            (Home::Preview, _) => format!("../../{}/site/index.html", trip.id),
            (Home::Published, Some(p)) => p.url.clone(),
            (Home::Published, None) => continue,
        };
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
            let name: String = Sha256::digest(format!("{}{:?}{}", p.photo.hash, p.crop, trip.id))
                [..6]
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
            look: look(trip.told_as()).0,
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
    let css = folder.put_look(include_str!("look/home.css"), "")?;
    folder.put("icon.svg", include_bytes!("look/icon.svg"))?;
    let searchable = trips.iter().all(|t| t.searchable) && count > 0;
    folder.put(
        "vercel.json",
        &serde_json::to_vec_pretty(&hosting(searchable))?,
    )?;
    let page = templates().get_template("home")?.render(context! {
        title,
        css,
        years => value(&years),
        map => value(&map),
        count,
        photos,
        searchable,
        address => address.map(|a| a.trim_end_matches('/').to_string()),
    })?;
    folder.put("index.html", page.as_bytes())?;
    folder.sweep()?;
    Ok(Built {
        at: Utc::now(),
        rev: 0,
        bytes: size(&folder.dir),
        photos: count,
    })
}

/// Make a trip's site and note it on the trip.
pub fn build_and_note(app: &App, id: &str, job: &Handle) -> Result<Trip> {
    let library = app.need_library()?;
    let trip = app.trips.load(id)?;
    let budget = u64::from(app.settings().site_budget_mb) * 1_000_000;
    let built = build(&library, &app.paths.trips, &trip, budget, job)?;
    app.trips.note(id, |t| t.built = Some(built))
}
