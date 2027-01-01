//! How a day's photos follow each other down a page: in turns of one, two or
//! three, each told apart from the one before. Photos keep their order, and
//! each is there once. The same trip always gives the same page.

use serde::Serialize;

use crate::trips::Size;

/// What the plan needs to know of a photo.
#[derive(Debug, Clone, Copy)]
pub struct Seen {
    /// Width over height.
    pub aspect: f64,
    pub size: Size,
    /// Taken after dark, and dark itself.
    pub night: bool,
    pub said: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// One wide photo from edge to edge.
    Full,
    /// One photo beside its words, or beside nothing.
    Lean,
    /// Two beside each other, equally high.
    Pair,
    /// Two upright ones, the second a step lower.
    Step,
    /// A big one beside two small ones.
    Stack,
    /// Three in a row.
    Row,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Part {
    pub kind: Kind,
    /// Places in the day's list of photos.
    pub photos: Vec<usize>,
    /// The other way round: the big one or the words on the other side.
    pub flip: bool,
    pub night: bool,
}

/// A number that is the same for the same words, for choices that should
/// differ from trip to trip and never from one making to the next.
pub fn seed(of: &str) -> u64 {
    use sha2::{Digest, Sha256};
    let hash = Sha256::digest(of.as_bytes());
    u64::from_le_bytes(hash[..8].try_into().unwrap_or_default())
}

/// How poorly these photos suit this kind, or nothing when they can't.
fn cost(kind: Kind, photos: &[Seen]) -> Option<f64> {
    use Kind::*;
    let wide = |p: &Seen| p.aspect >= 1.2;
    let tall = |p: &Seen| p.aspect < 0.95;
    let small = photos.iter().filter(|p| p.size == Size::Small).count() as f64;
    // Someone asked for it to have a row to itself.
    if photos.len() > 1 && photos.iter().any(|p| p.size == Size::Wide) {
        return None;
    }
    let off = |aspect: f64, best: f64| (aspect / best).ln().powi(2);
    let whole: f64 = photos.iter().map(|p| p.aspect).sum();
    Some(match (kind, photos) {
        (Full, [p]) if p.size == Size::Wide => -3.0,
        (Full, [p]) => (if wide(p) { 0.25 } else { 3.0 }) + small * 3.0,
        // What is said about a photo has room here.
        (Lean, [p]) if p.size != Size::Wide => {
            (if p.said { 0.25 } else { 0.95 }) + off(p.aspect, 1.1) * 0.3 + small * 0.5
        }
        (Pair, [a, b]) => 0.5 + off(whole, 2.4) * 3.0 + off(a.aspect, b.aspect) * 0.1,
        (Step, [a, b]) if tall(a) && tall(b) => 0.3,
        (Stack, [a, b, c]) => {
            // One big one and two that lie flat, first or last.
            let first = wide(b) && wide(c) && !wide(a);
            let last = wide(a) && wide(b) && !wide(c);
            let all = wide(a) && wide(b) && wide(c);
            if !(first || last || all) {
                return None;
            }
            0.55 - small * 0.2
        }
        (Row, [_, _, _]) => 0.8 + off(whole, 3.2) * 3.0 - small * 0.3,
        _ => return None,
    })
}

/// Lay a day's photos out. `seed` turns equals into choices.
pub fn lay_out(photos: &[Seen], seed: u64) -> Vec<Part> {
    use Kind::*;
    const KINDS: [(Kind, usize); 6] = [
        (Full, 1),
        (Lean, 1),
        (Pair, 2),
        (Step, 2),
        (Stack, 3),
        (Row, 3),
    ];
    #[derive(Clone)]
    struct Way {
        cost: f64,
        parts: Vec<(Kind, usize, usize)>,
    }
    let n = photos.len();
    let mut best: Vec<Option<Way>> = vec![None; n + 1];
    best[0] = Some(Way {
        cost: 0.0,
        parts: Vec::new(),
    });
    for start in 0..n {
        let Some(before) = best[start].clone() else {
            continue;
        };
        for (k, (kind, count)) in KINDS.into_iter().enumerate() {
            let end = start + count;
            if end > n {
                continue;
            }
            let these = &photos[start..end];
            // Night doesn't share a row with day.
            if these.iter().any(|p| p.night != these[0].night) {
                continue;
            }
            let Some(own) = cost(kind, these) else {
                continue;
            };
            let again = before
                .parts
                .iter()
                .rev()
                .take(3)
                .enumerate()
                .filter(|(_, p)| p.0 == kind)
                .map(|(back, _)| [1.1, 0.45, 0.15][back])
                .sum::<f64>();
            // A day of many photos needs one that fills the screen now and then.
            let calm = before.parts.iter().rev().take(4);
            let rest = if kind == Full && n > 4 && calm.into_iter().all(|p| p.0 != Full) {
                -1.3
            } else {
                0.0
            };
            let taste = (seed.rotate_left((start * 7 + k * 11) as u32) % 100) as f64 / 250.0;
            // Each part takes a screen of its own, so a full day needs fewer.
            let long = 0.5 + n as f64 * 0.045;
            let cost = before.cost + own + again + rest + taste + long;
            if best[end].as_ref().is_none_or(|b| cost < b.cost) {
                let mut parts = before.parts.clone();
                parts.push((kind, start, end));
                best[end] = Some(Way { cost, parts });
            }
        }
    }
    let parts = best.pop().flatten().map(|w| w.parts).unwrap_or_default();
    let mut flip = seed.is_multiple_of(2);
    parts
        .into_iter()
        .map(|(kind, start, end)| {
            flip = match kind {
                Lean | Step | Pair => !flip,
                // The big one is where the one that doesn't lie flat is.
                Stack if photos[start].aspect < 1.2 => false,
                Stack if photos[end - 1].aspect < 1.2 => true,
                Stack => !flip,
                _ => flip,
            };
            Part {
                kind,
                photos: (start..end).collect(),
                flip,
                night: photos[start].night,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(aspect: f64) -> Seen {
        Seen {
            aspect,
            size: Size::Auto,
            night: false,
            said: false,
        }
    }

    #[test]
    fn every_photo_once_and_in_order() {
        let shapes = [
            1.5, 0.67, 1.5, 1.33, 0.75, 0.67, 0.67, 2.2, 1.0, 1.5, 1.5, 1.5,
        ];
        for n in 0..60 {
            let mut photos: Vec<Seen> = (0..n).map(|i| seen(shapes[(i * 5 + n) % 12])).collect();
            for (i, p) in photos.iter_mut().enumerate() {
                p.night = i % 9 > 6;
                p.said = i % 4 == 0;
                p.size = [Size::Auto, Size::Wide, Size::Small][if i % 7 == 3 { i % 3 } else { 0 }];
            }
            let parts = lay_out(&photos, seed(&format!("trip {n}")));
            let order: Vec<usize> = parts.iter().flat_map(|p| p.photos.clone()).collect();
            assert_eq!(order, (0..n).collect::<Vec<_>>());
            for p in &parts {
                assert!(p.photos.iter().all(|&i| photos[i].night == p.night));
            }
        }
    }

    #[test]
    fn nothing_twice_in_a_row_without_need() {
        let photos = vec![seen(1.5); 14];
        let parts = lay_out(&photos, 7);
        assert!(
            parts.windows(2).all(|w| w[0].kind != w[1].kind),
            "{parts:?}"
        );
        assert!(parts.iter().any(|p| p.kind == Kind::Full));
    }

    #[test]
    fn a_photo_made_wide_is_alone() {
        let mut photos = vec![seen(1.5); 7];
        photos[3].size = Size::Wide;
        let parts = lay_out(&photos, 1);
        assert!(parts
            .iter()
            .any(|p| p.kind == Kind::Full && p.photos == [3]));
    }

    #[test]
    fn trips_differ_and_stay() {
        let photos = vec![seen(1.5); 12];
        let all: std::collections::HashSet<String> = (0..12)
            .map(|i| format!("{:?}", lay_out(&photos, seed(&i.to_string()))))
            .collect();
        assert!(all.len() > 2, "{}", all.len());
        assert_eq!(lay_out(&photos, 5), lay_out(&photos, 5));
    }
}
