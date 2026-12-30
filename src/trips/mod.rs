//! A trip: what was chosen for it, kept in its own folder.
//!
//! `Trips/<id>/trip.json` holds everything the person decided; beside it are
//! the trip's GPX files, tickets and finished site. Photos stay where they
//! are: the trip remembers each one's place and content, so it is found
//! again after it was moved or the index was made anew.

pub mod edit;
pub mod files;
pub mod folder;
mod store;

pub use store::{relink, Changed, Store};

use chrono::{DateTime, NaiveDate, NaiveDateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::engine::Photo;

/// How a trip is told.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Style {
    /// Stages on a route map, with heights.
    Trek,
    /// Calm and wide, few words, no numbers.
    Beach,
    /// A town's streets: dense photos, places by name.
    City,
    /// Many places, one long line between them.
    Road,
    /// Day by day, for everything else.
    Classic,
}

/// How the page is built. Any shape goes with any style.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Shape {
    /// Day after day down the page, photos in collages.
    Story,
    /// Each day a strip that runs sideways.
    Strip,
    /// Postcards side by side.
    Wall,
    /// A map that stays, and follows the days.
    Atlas,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MapDetail {
    /// Where photos were taken.
    #[default]
    Exact,
    /// Rounded to a few kilometres: towns, not doors.
    Rough,
    Off,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Size {
    #[default]
    Auto,
    /// A row to itself.
    Wide,
    Small,
}

/// Who wrote a caption. Only the person's own is never replaced.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum By {
    You,
    /// The model on this computer.
    Local,
    /// Put together from the place and the time, no model.
    Facts,
}

/// Reads older `trip.json` files (such as `"caption_by": "claude"`) without
/// failing or dropping the caption text.
pub(crate) fn deserialize_caption_by<'de, D>(deserializer: D) -> Result<Option<By>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let raw = Option::<String>::deserialize(deserializer)?;
    Ok(match raw.as_deref() {
        Some("you") => Some(By::You),
        Some("local") => Some(By::Local),
        Some("facts") => Some(By::Facts),
        _ => None,
    })
}

/// The part of a photo to show, in fractions of it as displayed. The photo
/// itself is never cut.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Crop {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Crop {
    /// Inside the photo and big enough to show; `None` for all of it.
    pub fn tidy(self) -> Option<Self> {
        const LEAST: f64 = 0.05;
        if ![self.x, self.y, self.w, self.h]
            .iter()
            .all(|v| v.is_finite())
        {
            return None;
        }
        let w = self.w.clamp(LEAST, 1.0);
        let h = self.h.clamp(LEAST, 1.0);
        let crop = Self {
            x: self.x.clamp(0.0, 1.0 - w),
            y: self.y.clamp(0.0, 1.0 - h),
            w,
            h,
        };
        (crop.w < 0.995 || crop.h < 0.995).then_some(crop)
    }
}

/// A photo in a trip.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TripPhoto {
    #[serde(flatten)]
    pub photo: Photo,
    #[serde(default)]
    pub caption: String,
    #[serde(default, deserialize_with = "deserialize_caption_by")]
    pub caption_by: Option<By>,
    #[serde(default)]
    pub crop: Option<Crop>,
    #[serde(default)]
    pub size: Size,
    /// Not in the photo folder now.
    #[serde(default)]
    pub missing: bool,
}

impl TripPhoto {
    pub fn new(photo: Photo) -> Self {
        Self {
            photo,
            caption: String::new(),
            caption_by: None,
            crop: None,
            size: Size::Auto,
            missing: false,
        }
    }

    /// Width over height, as shown.
    pub fn aspect(&self) -> f64 {
        let (w, h) = (self.photo.w.max(1) as f64, self.photo.h.max(1) as f64);
        match self.crop {
            Some(c) => w * c.w / (h * c.h),
            None => w / h,
        }
    }

    pub fn at(&self) -> Option<(f64, f64)> {
        self.photo.lat.zip(self.photo.lon)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Day {
    pub date: NaiveDate,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub text: String,
    /// Written by the person, so never rewritten.
    #[serde(default)]
    pub yours: bool,
    #[serde(default)]
    pub photos: Vec<TripPhoto>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TicketKind {
    Flight,
    Train,
    Bus,
    Ferry,
    Car,
    Stay,
    Entry,
    Other,
}

/// A flight, a ticket, a place slept in.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Ticket {
    pub id: String,
    pub kind: TicketKind,
    /// "Santorini caldera cruise"; for travel, may be empty.
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub from: String,
    #[serde(default)]
    pub to: String,
    #[serde(default)]
    pub starts: Option<NaiveDateTime>,
    #[serde(default)]
    pub ends: Option<NaiveDateTime>,
    /// Airline and flight number, hotel.
    #[serde(default)]
    pub detail: String,
    /// Booking reference and anything else to keep: never on the site.
    #[serde(default)]
    pub private: String,
    /// The ticket itself (PDF, picture), in the trip's folder: never on the site.
    #[serde(default)]
    pub file: Option<String>,
    /// On the trip's site, without the private parts.
    #[serde(default)]
    pub shown: bool,
}

/// A recorded walk or ride. The file is in the trip's `tracks` folder.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Track {
    pub file: String,
    pub name: String,
    pub km: f64,
    pub up_m: f64,
    pub down_m: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Built {
    pub at: DateTime<Utc>,
    /// The trip as it was then.
    pub rev: u64,
    pub bytes: u64,
    pub photos: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Trip {
    /// Its folder's name; never changes.
    pub id: String,
    /// Goes up with each change, so two open pages can't undo each other.
    pub rev: u64,
    pub made: DateTime<Utc>,
    pub title: String,
    #[serde(default)]
    pub subtitle: String,
    #[serde(default)]
    pub intro: String,
    pub start: NaiveDate,
    pub end: NaiveDate,
    /// The photo folder its photos are in. None in trips made before this was
    /// noted, until that folder is open.
    #[serde(default)]
    pub folder: Option<folder::PhotoFolder>,
    /// The found trip it was made from.
    #[serde(default)]
    pub journey: Option<String>,
    /// Chosen by the person; `None` lets the photos decide.
    #[serde(default)]
    pub style: Option<Style>,
    /// Chosen by the person; `None` takes the one that fits best.
    #[serde(default)]
    pub shape: Option<Shape>,
    /// What the photos say, and why, in words.
    pub fits: Style,
    #[serde(default)]
    pub fits_because: String,
    #[serde(default)]
    pub cover: Option<i64>,
    #[serde(default)]
    pub days: Vec<Day>,
    #[serde(default)]
    pub tickets: Vec<Ticket>,
    #[serde(default)]
    pub tracks: Vec<Track>,
    #[serde(default)]
    pub map: MapDetail,
    /// Let search engines list the site.
    #[serde(default)]
    pub searchable: bool,
    #[serde(default)]
    pub built: Option<Built>,
    /// The title and subtitle Wayleaf wrote last. While they are still the
    /// trip's own, they may be written again.
    #[serde(default)]
    pub wrote: (String, String),
}

impl Trip {
    pub fn told_as(&self) -> Style {
        self.style.unwrap_or(self.fits)
    }

    pub fn photos(&self) -> impl Iterator<Item = &TripPhoto> {
        self.days.iter().flat_map(|d| &d.photos)
    }

    pub fn photos_mut(&mut self) -> impl Iterator<Item = &mut TripPhoto> {
        self.days.iter_mut().flat_map(|d| &mut d.photos)
    }

    pub fn photo(&self, id: i64) -> Option<&TripPhoto> {
        self.photos().find(|p| p.photo.id == id)
    }

    /// The cover, or the first photo when it has none.
    pub fn cover_photo(&self) -> Option<&TripPhoto> {
        self.cover
            .and_then(|id| self.photo(id))
            .or_else(|| self.photos().next())
    }
}

/// A name for a folder or an address: "Sea to Sea!" is "sea-to-sea". Empty
/// for a title with no Latin letters or digits.
pub fn slug(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        let plain = match c {
            'a'..='z' | '0'..='9' => Some(c),
            'A'..='Z' => Some(c.to_ascii_lowercase()),
            'à'..='å' | 'À'..='Å' | 'ā' | 'ă' => Some('a'),
            'è'..='ë' | 'È'..='Ë' | 'ē' => Some('e'),
            'ì'..='ï' | 'Ì'..='Ï' | 'ī' => Some('i'),
            'ò'..='ö' | 'Ò'..='Ö' | 'ø' | 'ō' => Some('o'),
            'ù'..='ü' | 'Ù'..='Ü' | 'ū' => Some('u'),
            'ç' | 'Ç' => Some('c'),
            'ñ' | 'Ñ' => Some('n'),
            '\'' | '’' => continue,
            _ => None,
        };
        match plain {
            Some(c) => out.push(c),
            None if !out.is_empty() && !out.ends_with('-') => out.push('-'),
            None => {}
        }
        if out.len() >= 48 {
            break;
        }
    }
    out.trim_matches('-').to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugs() {
        assert_eq!(slug("Sea to Sea!"), "sea-to-sea");
        assert_eq!(slug("São Miguel, Açores"), "sao-miguel-acores");
        assert_eq!(slug("ים אל ים"), "");
        assert_eq!(slug("../../etc"), "etc");
    }

    #[test]
    fn a_crop_stays_inside_the_photo() {
        let c = Crop {
            x: 0.9,
            y: -1.0,
            w: 0.5,
            h: 0.5,
        }
        .tidy()
        .unwrap();
        assert_eq!((c.x, c.y, c.w, c.h), (0.5, 0.0, 0.5, 0.5));
        assert_eq!(
            Crop {
                x: 0.0,
                y: 0.0,
                w: 1.0,
                h: 1.0
            }
            .tidy(),
            None
        );
        assert_eq!(
            Crop {
                x: f64::NAN,
                y: 0.0,
                w: 0.5,
                h: 0.5
            }
            .tidy(),
            None
        );
    }

    #[test]
    fn loads_older_trip_with_removed_connection_fields() {
        let old = serde_json::json!({
            "id": "crete-2026-07",
            "rev": 3,
            "made": "2026-07-15T10:00:00Z",
            "title": "Crete",
            "start": "2026-07-11",
            "end": "2026-07-11",
            "fits": "beach",
            "external": { "allowed": true, "approved": [1] },
            "published": {
                "at": "2026-07-16T10:00:00Z",
                "rev": 3,
                "project": "prj_old",
                "url": "https://crete.vercel.app"
            },
            "days": [{
                "date": "2026-07-11",
                "photos": [{
                    "id": 1,
                    "path": "2026/07/a.jpg",
                    "hash": "abc",
                    "taken": null,
                    "lat": null,
                    "lon": null,
                    "alt": null,
                    "city": null,
                    "country": null,
                    "w": 1000,
                    "h": 800,
                    "orientation": 1,
                    "favorite": false,
                    "caption": "Boats at rest",
                    "caption_by": "claude"
                }]
            }]
        });
        let trip: Trip = serde_json::from_value(old).unwrap();
        assert_eq!(trip.days[0].photos[0].caption, "Boats at rest");
        assert_eq!(trip.days[0].photos[0].caption_by, None);
    }
}
