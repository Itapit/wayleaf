//! What the editor sends back, checked before it is kept.

use std::collections::{HashMap, HashSet};

use anyhow::{bail, Result};
use chrono::NaiveDate;
use serde::Deserialize;

use super::{By, Crop, Cut, Day, MapDetail, Size, Ticket, Trip, TripPhoto};
use crate::engine::Library;

/// A trip as edited. Facts about photos aren't taken from the page; they
/// come from the index.
#[derive(Debug, Deserialize)]
pub struct Edit {
    pub rev: u64,
    pub title: String,
    pub subtitle: String,
    pub intro: String,
    #[serde(default)]
    pub twist: Option<String>,
    pub cover: Option<i64>,
    pub days: Vec<EditDay>,
    pub tickets: Vec<Ticket>,
    pub map: MapDetail,
    pub searchable: bool,
}

#[derive(Debug, Deserialize)]
pub struct EditDay {
    pub date: NaiveDate,
    pub title: String,
    pub text: String,
    #[serde(default)]
    pub yours: bool,
    pub photos: Vec<EditPhoto>,
}

#[derive(Debug, Deserialize)]
pub struct EditPhoto {
    pub id: i64,
    #[serde(default)]
    pub caption: String,
    #[serde(default, deserialize_with = "super::deserialize_caption_by")]
    pub caption_by: Option<By>,
    #[serde(default)]
    pub crop: Option<Crop>,
    #[serde(default)]
    pub size: Size,
    #[serde(default)]
    pub clip: Option<Cut>,
}

fn cut(text: &str, most: usize) -> String {
    text.trim_end().chars().take(most).collect()
}

impl Edit {
    pub fn apply(self, trip: &mut Trip, library: &Library) -> Result<()> {
        if self.title.trim().is_empty() {
            bail!("A trip needs a title");
        }
        let dates: Vec<NaiveDate> = self.days.iter().map(|d| d.date).collect();
        if dates != trip.days.iter().map(|d| d.date).collect::<Vec<_>>() {
            bail!("The trip's days changed. Load it again");
        }

        let had: HashMap<i64, TripPhoto> = trip.photos().map(|p| (p.photo.id, p.clone())).collect();
        let new: Vec<i64> = self
            .days
            .iter()
            .flat_map(|d| &d.photos)
            .map(|p| p.id)
            .filter(|id| !had.contains_key(id))
            .collect();
        let added: HashMap<i64, TripPhoto> = library
            .photos_and_videos(&new)?
            .into_iter()
            .map(|p| (p.id, TripPhoto::new(p)))
            .collect();

        let headlines: HashSet<NaiveDate> = (trip.days.iter())
            .filter(|d| d.headline)
            .map(|d| d.date)
            .collect();
        let mut used = HashSet::new();
        let mut days = Vec::with_capacity(self.days.len());
        for day in self.days {
            let mut photos = Vec::with_capacity(day.photos.len());
            for edit in day.photos {
                // Once each, and only photos that exist.
                let Some(photo) = had.get(&edit.id).or_else(|| added.get(&edit.id)) else {
                    continue;
                };
                if !used.insert(edit.id) {
                    continue;
                }
                let caption = cut(&edit.caption, 400);
                photos.push(TripPhoto {
                    caption_by: match edit.caption_by {
                        // Taken away by the person: left bare from then on.
                        Some(By::You) => Some(By::You),
                        by => (!caption.is_empty()).then(|| by.unwrap_or(By::You)),
                    },
                    caption,
                    crop: edit
                        .crop
                        .filter(|_| photo.photo.video.is_none())
                        .and_then(Crop::tidy),
                    clip: (photo.photo.video)
                        .zip(edit.clip)
                        .and_then(|(of, cut)| cut.tidy(of)),
                    size: edit.size,
                    ..photo.clone()
                });
            }
            days.push(Day {
                date: day.date,
                title: cut(&day.title, 120),
                text: cut(&day.text, 8000),
                yours: day.yours,
                headline: !day.yours && headlines.contains(&day.date),
                photos,
            });
        }

        // The file names came from this program; a page can't change them.
        let files: HashMap<&str, &Option<String>> = trip
            .tickets
            .iter()
            .map(|t| (t.id.as_str(), &t.file))
            .collect();
        let mut tickets = Vec::with_capacity(self.tickets.len());
        for ticket in self.tickets.into_iter().take(100) {
            let plain = (4..=40).contains(&ticket.id.len())
                && ticket
                    .id
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-');
            if !plain {
                bail!("That ticket couldn't be saved");
            }
            let file = files.get(ticket.id.as_str()).and_then(|f| (*f).clone());
            tickets.push(Ticket {
                title: cut(&ticket.title, 160),
                from: cut(&ticket.from, 80),
                to: cut(&ticket.to, 80),
                detail: cut(&ticket.detail, 160),
                private: cut(&ticket.private, 2000),
                file,
                ..ticket
            });
        }

        trip.title = cut(self.title.trim(), 120);
        trip.subtitle = cut(&self.subtitle, 200);
        trip.intro = cut(&self.intro, 4000);
        trip.twist = self.twist.map(|t| cut(t.trim(), 120));
        trip.days = days;
        // A cover is a photo, unless there are only videos.
        trip.cover = self
            .cover
            .filter(|id| trip.stills().any(|p| p.photo.id == *id));
        trip.tickets = tickets;
        trip.map = self.map;
        trip.searchable = self.searchable;
        Ok(())
    }
}
