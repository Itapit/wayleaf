//! Who is in a photo, by the names the person typed. Names are given to the
//! models on this computer and go nowhere else.

use std::collections::{BTreeSet, HashMap};

use anyhow::Result;

use super::said::mentions;
use crate::engine::Library;
use crate::trips::{Crop, TripPhoto};

/// Smaller than this, a face is someone in the background.
const CLOSE: f64 = 0.1;

#[derive(Debug, Clone, PartialEq)]
pub struct Named {
    pub name: String,
    /// The middle of the face from the left, as part of what is shown.
    pub x: f64,
}

/// The faces in one photo, as far as its crop shows them.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Faces {
    /// From left to right, each name once.
    pub named: Vec<Named>,
    /// Faces nobody gave a name.
    pub others: usize,
    /// Those of them that are more than background.
    pub others_close: usize,
}

impl Faces {
    pub fn has(&self, name: &str) -> bool {
        self.named.iter().any(|n| n.name == name)
    }

    /// The names a caption uses, as it uses them: "Dana Levi" may be Dana.
    pub fn said_in(&self, text: &str) -> Vec<&str> {
        self.named
            .iter()
            .flat_map(|n| {
                if mentions(text, &n.name) {
                    vec![n.name.as_str()]
                } else {
                    n.name
                        .split_whitespace()
                        .filter(|w| mentions(text, w))
                        .collect()
                }
            })
            .collect()
    }

    /// "Dana (on the left), Tal (on the right)", for a model to tell them apart.
    pub fn described(&self) -> String {
        // Alone in it, there's nobody to mix them up with.
        if let ([one], 0) = (self.named.as_slice(), self.others) {
            return one.name.clone();
        }
        let where_is = |x: f64| match x {
            x if x < 0.38 => "on the left",
            x if x > 0.62 => "on the right",
            _ => "in the middle",
        };
        let mut before: Option<&Named> = None;
        let mut said = Vec::new();
        for n in &self.named {
            said.push(match before {
                Some(b) if where_is(b.x) == where_is(n.x) => {
                    format!("{} (to the right of {})", n.name, b.name)
                }
                _ => format!("{} ({})", n.name, where_is(n.x)),
            });
            before = Some(n);
        }
        said.join(", ")
    }
}

/// Where a face is in what the crop leaves, or nothing when its middle is cut
/// off.
fn within(crop: Option<Crop>, x: f64, y: f64) -> Option<f64> {
    let Some(c) = crop else { return Some(x) };
    let inside = x >= c.x && x <= c.x + c.w && y >= c.y && y <= c.y + c.h;
    inside.then_some((x - c.x) / c.w)
}

/// The faces in these photos. Someone the person set aside stays unnamed.
pub fn faces<'a>(
    library: &Library,
    photos: impl Iterator<Item = &'a TripPhoto>,
) -> Result<HashMap<i64, Faces>> {
    let conn = library.conn();
    let mut stmt = conn.prepare(
        "SELECT f.bbox_x + f.bbox_width / 2, f.bbox_y + f.bbox_height / 2, f.bbox_height,
                CASE WHEN COALESCE(m.set_aside, 0) = 0 THEN TRIM(COALESCE(c.name, '')) ELSE '' END
           FROM faces f
           LEFT JOIN face_clusters c ON c.id = f.cluster_id
           LEFT JOIN person_marks m ON m.cluster_id = c.id
          WHERE f.photo_id = ?1 ORDER BY f.bbox_x + f.bbox_width / 2",
    )?;
    let mut out = HashMap::new();
    for p in photos {
        let mut faces = Faces::default();
        let rows = stmt.query_map([p.photo.id], |r| {
            Ok((
                r.get::<_, f64>(0)?,
                r.get::<_, f64>(1)?,
                r.get::<_, f64>(2)?,
                r.get::<_, String>(3)?,
            ))
        })?;
        for row in rows {
            let (x, y, high, name) = row?;
            let Some(x) = within(p.crop, x, y) else {
                continue;
            };
            if name.is_empty() {
                faces.others += 1;
                faces.others_close += usize::from(high >= CLOSE);
            } else if !faces.has(&name) {
                faces.named.push(Named { name, x });
            }
        }
        if faces != Faces::default() {
            out.insert(p.photo.id, faces);
        }
    }
    Ok(out)
}

/// Every name typed for anyone in the library.
pub fn all(library: &Library) -> Result<BTreeSet<String>> {
    let conn = library.conn();
    let mut stmt = conn.prepare(
        "SELECT DISTINCT TRIM(name) FROM face_clusters WHERE TRIM(COALESCE(name, '')) != ''",
    )?;
    let names = stmt.query_map([], |r| r.get(0))?;
    Ok(names.collect::<rusqlite::Result<_>>()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn faces(named: &[(&str, f64)], others: usize) -> Faces {
        Faces {
            named: named
                .iter()
                .map(|(name, x)| Named {
                    name: name.to_string(),
                    x: *x,
                })
                .collect(),
            others,
            others_close: 0,
        }
    }

    #[test]
    fn people_are_told_apart_by_where_they_are() {
        assert_eq!(faces(&[("Dana", 0.5)], 0).described(), "Dana");
        assert_eq!(
            faces(&[("Dana", 0.5)], 1).described(),
            "Dana (in the middle)"
        );
        assert_eq!(
            faces(&[("Dana", 0.1), ("Tal", 0.3), ("Avi", 0.8)], 0).described(),
            "Dana (on the left), Tal (to the right of Dana), Avi (on the right)"
        );
    }

    #[test]
    fn a_face_that_was_cut_off_is_not_there() {
        let crop = Some(Crop {
            x: 0.5,
            y: 0.0,
            w: 0.5,
            h: 1.0,
        });
        assert_eq!(within(crop, 0.2, 0.5), None);
        assert_eq!(within(crop, 0.75, 0.5), Some(0.5));
        assert_eq!(within(None, 0.2, 0.5), Some(0.2));
    }

    #[test]
    fn a_first_name_is_enough() {
        let f = faces(&[("Dana Levi", 0.1), ("Tal", 0.8)], 0);
        assert_eq!(f.said_in("Dana and Tal eat"), ["Dana", "Tal"]);
        assert_eq!(f.said_in("Dana Levi eats"), ["Dana Levi"]);
    }
}
