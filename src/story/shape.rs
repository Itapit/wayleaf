//! Which page shapes suit a trip, told from the trip alone.
//!
//! The style gives a site its colours and letters; the shape is how the page
//! is built. Any shape goes with any style.

use std::collections::HashSet;

use serde::Serialize;

use crate::trips::{MapDetail, Shape, Style, Trip};

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Fit {
    pub shape: Shape,
    /// Why it suits the trip, to show the person.
    pub because: String,
}

/// The shapes this trip can have, the best first.
pub fn rank(trip: &Trip) -> Vec<Fit> {
    let photos = trip.photos().count();
    let days = trip.days.iter().filter(|d| !d.photos.is_empty()).count();
    let a_day = photos as f64 / days.max(1) as f64;
    let share = |n: usize| n as f64 / photos.max(1) as f64;
    let upright = share(trip.photos().filter(|p| p.aspect() < 0.95).count());
    let style = trip.told_as();
    let towns: HashSet<&str> = trip
        .photos()
        .filter(|p| p.at().is_some())
        .filter_map(|p| p.photo.city.as_deref())
        .collect();

    let mut fits: Vec<(f64, Shape, String)> = Vec::new();
    fits.push(match style {
        Style::Trek if !trip.tracks.is_empty() && trip.map == MapDetail::Exact => (
            2.0,
            Shape::Story,
            "its hills lead down the page as you scroll".into(),
        ),
        Style::Beach => (
            1.35,
            Shape::Story,
            "slow days suit one wide, quiet column".into(),
        ),
        _ => (
            1.0,
            Shape::Story,
            "days one after another, photos side by side".into(),
        ),
    });
    fits.push(if photos <= 8 {
        (
            1.2,
            Shape::Strip,
            "with few photos, each can fill the screen".into(),
        )
    } else if upright >= 0.5 {
        (
            1.3,
            Shape::Strip,
            "most photos are upright, and a strip shows those large".into(),
        )
    } else {
        (
            0.8,
            Shape::Strip,
            "each day runs sideways like a film".into(),
        )
    });
    let city = if style == Style::City { 0.15 } else { 0.0 };
    fits.push(if a_day >= 7.0 {
        (
            1.2 + city,
            Shape::Wall,
            format!("about {a_day:.0} photos a day fill a wall well"),
        )
    } else {
        (
            0.7 + city,
            Shape::Wall,
            "photos pinned up together, words and all".into(),
        )
    });
    // Without a map there is nothing to lead.
    if trip.map != MapDetail::Off && trip.photos().any(|p| p.at().is_some()) {
        fits.push(if towns.len() >= 3 && days >= 3 {
            let far = if style == Style::Road { 0.5 } else { 0.1 };
            (
                1.0 + far,
                Shape::Atlas,
                format!("it went through {} places", towns.len()),
            )
        } else {
            (
                0.5,
                Shape::Atlas,
                "the map stays in view beside the days".into(),
            )
        });
    }
    // Equals keep the order above.
    fits.sort_by(|a, b| b.0.total_cmp(&a.0));
    fits.into_iter()
        .map(|(_, shape, because)| Fit { shape, because })
        .collect()
}

/// The person's choice while the trip can have it, else the best.
pub fn chosen(trip: &Trip) -> Shape {
    let fits = rank(trip);
    trip.shape
        .filter(|s| fits.iter().any(|f| f.shape == *s))
        .unwrap_or(fits[0].shape)
}
