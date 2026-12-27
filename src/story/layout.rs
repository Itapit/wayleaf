//! Collages: how a day's photos sit together.
//!
//! Photos keep their order and are never cut to fit. They go into rows whose
//! photos share a height, and into blocks of one big photo beside two
//! stacked ones. Of all the ways to do that, the one closest to the style's
//! rhythm wins.

use serde::Serialize;

use crate::trips::{Size, Style};

/// One line of a collage: columns side by side, each one photo or two
/// stacked. Numbers are places in the day's list of photos.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Row {
    pub columns: Vec<Column>,
    /// Width over height of the whole row.
    pub aspect: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Column {
    pub photos: Vec<usize>,
    /// Its share of the row's width: with it, all columns are equally high.
    pub aspect: f64,
}

/// How wide a row wants to be for its height, and how much blocks are liked.
fn rhythm(style: Style) -> (f64, usize) {
    match style {
        Style::Beach => (1.75, 2),
        Style::Trek => (2.7, 3),
        Style::City => (3.0, 4),
        Style::Road => (2.6, 3),
        Style::Classic => (2.6, 3),
    }
}

fn column(photos: &[usize], aspects: &[f64]) -> Column {
    Column {
        photos: photos.to_vec(),
        aspect: 1.0 / photos.iter().map(|&i| 1.0 / aspects[i]).sum::<f64>(),
    }
}

fn row(columns: Vec<Column>) -> Row {
    let aspect = columns.iter().map(|c| c.aspect).sum();
    Row { columns, aspect }
}

pub fn collage(aspects: &[f64], sizes: &[Size], style: Style) -> Vec<Row> {
    let n = aspects.len();
    let aspects: Vec<f64> = aspects
        .iter()
        .map(|a| {
            if a.is_finite() {
                a.clamp(0.3, 4.0)
            } else {
                1.0
            }
        })
        .collect();
    let size = |i: usize| sizes.get(i).copied().unwrap_or_default();
    let (target, most) = rhythm(style);

    // best[i]: the cheapest way to lay out the first i photos, with the kind
    // of its last row so that kinds take turns.
    #[derive(Clone)]
    struct Way {
        cost: f64,
        rows: Vec<Row>,
        kind: u8,
    }
    let mut best: Vec<Option<Way>> = vec![None; n + 1];
    best[0] = Some(Way {
        cost: 0.0,
        rows: Vec::new(),
        kind: 0,
    });
    for start in 0..n {
        let Some(before) = best[start].clone() else {
            continue;
        };
        let mut offer = |end: usize, kind: u8, cost: f64, row: Row| {
            let again = if kind == before.kind { 0.25 } else { 0.0 };
            let cost = before.cost + cost + again;
            if best[end].as_ref().is_none_or(|b| cost < b.cost) {
                let mut rows = before.rows.clone();
                rows.push(row);
                best[end] = Some(Way { cost, rows, kind });
            }
        };
        for len in 1..=most.min(n - start) {
            let ids: Vec<usize> = (start..start + len).collect();
            if len > 1 && ids.iter().any(|&i| size(i) == Size::Wide) {
                break;
            }
            let row = row(ids.iter().map(|&i| column(&[i], &aspects)).collect());
            let off = (row.aspect / target).ln();
            let mut cost = off * off * 4.0;
            if len == 1 {
                let i = start;
                cost = match size(i) {
                    Size::Wide => 0.0,
                    // A small one shouldn't be alone unless it has to be.
                    Size::Small => 4.0,
                    // One tall photo across the whole width fills the screen
                    // twice over.
                    Size::Auto if aspects[i] < 1.2 => 2.5,
                    // The day's first photo may open it, alone.
                    Size::Auto if i == 0 && n > 3 => 0.05,
                    Size::Auto => cost + 0.3,
                };
            } else if ids.iter().any(|&i| size(i) == Size::Small) {
                cost *= 0.5;
            }
            offer(start + len, len.min(4) as u8, cost, row);
        }
        if start + 3 <= n && most >= 3 {
            let [a, b, c] = [start, start + 1, start + 2];
            let plain = [a, b, c].iter().all(|&i| size(i) != Size::Wide);
            for (kind, big, pair) in [(5, a, [b, c]), (6, c, [a, b])] {
                let flat = pair.iter().all(|&i| aspects[i] >= 1.1);
                if !plain || !flat || size(big) == Size::Small {
                    continue;
                }
                let stack = column(&pair, &aspects);
                let one = column(&[big], &aspects);
                let columns = if big == a {
                    vec![one, stack]
                } else {
                    vec![stack, one]
                };
                let row = row(columns);
                // These are taller than a row on purpose.
                let off = (row.aspect / (target * 0.72)).ln();
                offer(start + 3, kind, off * off * 4.0 + 0.1, row);
            }
        }
    }
    best.pop().flatten().map(|w| w.rows).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn order(rows: &[Row]) -> Vec<usize> {
        rows.iter()
            .flat_map(|r| &r.columns)
            .flat_map(|c| c.photos.clone())
            .collect()
    }

    #[test]
    fn every_photo_once_and_in_order() {
        let aspects = [1.5, 0.67, 1.5, 1.33, 1.33, 0.75, 1.78, 1.0, 0.67, 1.5, 1.5];
        for style in [
            Style::Trek,
            Style::Beach,
            Style::City,
            Style::Road,
            Style::Classic,
        ] {
            for n in 0..=aspects.len() {
                let rows = collage(&aspects[..n], &vec![Size::Auto; n], style);
                assert_eq!(order(&rows), (0..n).collect::<Vec<_>>());
            }
        }
    }

    #[test]
    fn a_wide_photo_has_a_row_to_itself() {
        let mut sizes = [Size::Auto; 7];
        sizes[3] = Size::Wide;
        let rows = collage(&[1.5; 7], &sizes, Style::City);
        assert!(rows
            .iter()
            .any(|r| r.columns.len() == 1 && r.columns[0].photos == [3]));
    }

    #[test]
    fn the_beach_is_calmer_than_the_city() {
        let sizes = [Size::Auto; 12];
        let beach = collage(&[1.5; 12], &sizes, Style::Beach).len();
        let city = collage(&[1.5; 12], &sizes, Style::City).len();
        assert!(beach > city, "{beach} rows against {city}");
    }

    #[test]
    fn stacked_photos_are_as_high_as_the_big_one() {
        let rows = collage(&[1.5, 1.5, 1.5], &[Size::Auto; 3], Style::Trek);
        for row in rows {
            for c in &row.columns {
                let height: f64 = c.photos.iter().map(|_| 1.0 / 1.5).sum();
                assert!((c.aspect - 1.0 / height).abs() < 1e-9);
            }
        }
    }
}
