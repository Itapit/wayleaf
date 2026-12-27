//! Land, coasts and distances, from the bundled borders (Natural Earth
//! 1:10m, in Smriti's compact form). Nothing is ever asked of a map server:
//! that would tell it where every trip went.

use std::sync::OnceLock;

static DATA: &[u8] = include_bytes!("../data/countries.bin");

/// Longitude, latitude.
pub type Point = (f32, f32);

pub struct Land {
    pub countries: Vec<Country>,
    /// Lines with sea on one side, and with two countries.
    pub coasts: Vec<Line>,
    pub borders: Vec<Line>,
}

pub struct Country {
    pub code: String,
    /// Each an outline and its holes.
    pub polygons: Vec<Polygon>,
}

pub struct Polygon {
    pub bounds: Bounds,
    pub rings: Vec<Vec<Point>>,
}

pub struct Line {
    pub bounds: Bounds,
    pub points: Vec<Point>,
}

/// West, south, east, north.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bounds {
    pub west: f64,
    pub south: f64,
    pub east: f64,
    pub north: f64,
}

impl Bounds {
    pub fn of(points: impl IntoIterator<Item = (f64, f64)>) -> Option<Self> {
        let mut out: Option<Self> = None;
        for (x, y) in points {
            let b = out.get_or_insert(Self {
                west: x,
                south: y,
                east: x,
                north: y,
            });
            b.west = b.west.min(x);
            b.east = b.east.max(x);
            b.south = b.south.min(y);
            b.north = b.north.max(y);
        }
        out
    }

    pub fn touches(&self, o: &Self) -> bool {
        self.west <= o.east && self.east >= o.west && self.south <= o.north && self.north >= o.south
    }

    pub fn contains(&self, x: f64, y: f64) -> bool {
        (self.west..=self.east).contains(&x) && (self.south..=self.north).contains(&y)
    }
}

fn bounds(points: &[Point]) -> Bounds {
    Bounds::of(points.iter().map(|p| (p.0 as f64, p.1 as f64))).unwrap_or(Bounds {
        west: 0.0,
        south: 0.0,
        east: 0.0,
        north: 0.0,
    })
}

struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    fn bytes(&mut self, n: usize) -> Option<&[u8]> {
        let (head, rest) = self.0.split_at_checked(n)?;
        self.0 = rest;
        Some(head)
    }

    fn f64(&mut self) -> Option<f64> {
        Some(f64::from_le_bytes(self.bytes(8)?.try_into().ok()?))
    }

    fn varint(&mut self) -> Option<u32> {
        let mut value = 0;
        for shift in (0..32).step_by(7) {
            let byte = self.bytes(1)?[0];
            value |= u32::from(byte & 127) << shift;
            if byte < 128 {
                return Some(value);
            }
        }
        None
    }

    fn signed(&mut self) -> Option<i32> {
        let n = self.varint()?;
        Some((n >> 1) as i32 ^ -((n & 1) as i32))
    }
}

fn parse(data: &[u8]) -> Option<Land> {
    let mut r = Reader(data);
    if r.bytes(4)? != b"SBR1" {
        return None;
    }
    let (sx, sy, tx, ty) = (r.f64()?, r.f64()?, r.f64()?, r.f64()?);
    let mut arcs: Vec<Vec<Point>> = Vec::new();
    for _ in 0..r.varint()? {
        let (mut x, mut y) = (0i32, 0i32);
        let mut arc = Vec::new();
        for _ in 0..r.varint()? {
            x += r.signed()?;
            y += r.signed()?;
            arc.push((
                (f64::from(x) * sx + tx) as f32,
                (f64::from(y) * sy + ty) as f32,
            ));
        }
        arcs.push(arc);
    }
    // An arc two countries share is a border; one only one has is a coast.
    let mut users = vec![0u8; arcs.len()];
    let mut countries: Vec<Country> = Vec::new();
    for _ in 0..r.varint()? {
        let code = std::str::from_utf8(r.bytes(2)?).ok()?.to_string();
        let mut polygons = Vec::new();
        for _ in 0..r.varint()? {
            let mut rings = Vec::new();
            for _ in 0..r.varint()? {
                let mut ring: Vec<Point> = Vec::new();
                for _ in 0..r.varint()? {
                    let index = r.signed()?;
                    let at = if index < 0 { !index } else { index } as usize;
                    let arc = arcs.get(at)?;
                    users[at] = users[at].saturating_add(1);
                    let skip = usize::from(!ring.is_empty());
                    if index < 0 {
                        ring.extend(arc.iter().rev().skip(skip));
                    } else {
                        ring.extend(arc.iter().skip(skip));
                    }
                }
                rings.push(ring);
            }
            polygons.push(Polygon {
                bounds: bounds(rings.first()?),
                rings,
            });
        }
        countries.push(Country { code, polygons });
    }
    let mut land = Land {
        countries,
        coasts: Vec::new(),
        borders: Vec::new(),
    };
    for (points, users) in arcs.into_iter().zip(users) {
        let line = Line {
            bounds: bounds(&points),
            points,
        };
        match users {
            0 => {}
            1 => land.coasts.push(line),
            _ => land.borders.push(line),
        }
    }
    Some(land)
}

pub fn land() -> &'static Land {
    static LAND: OnceLock<Land> = OnceLock::new();
    LAND.get_or_init(|| parse(DATA).expect("the bundled borders are readable"))
}

pub fn km(a: (f64, f64), b: (f64, f64)) -> f64 {
    smriti::services::album_suggestions::haversine_km(a.0, a.1, b.0, b.1)
}

/// How far a spot (latitude, longitude) is from the sea, up to `most` km.
pub fn km_to_coast(lat: f64, lon: f64, most: f64) -> Option<f64> {
    let squeeze = lat.to_radians().cos().max(0.05);
    let (dy, dx) = (most / 110.57, most / (111.32 * squeeze));
    let near = Bounds {
        west: lon - dx,
        south: lat - dy,
        east: lon + dx,
        north: lat + dy,
    };
    let flat = |p: &Point| {
        (
            (p.0 as f64 - lon) * 111.32 * squeeze,
            (p.1 as f64 - lat) * 110.57,
        )
    };
    let mut best = f64::INFINITY;
    for line in land().coasts.iter().filter(|l| l.bounds.touches(&near)) {
        for edge in line.points.windows(2) {
            best = best.min(from_origin(flat(&edge[0]), flat(&edge[1])));
        }
    }
    (best <= most).then_some(best)
}

/// The distance from (0, 0) to a line piece.
fn from_origin(a: (f64, f64), b: (f64, f64)) -> f64 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len = dx * dx + dy * dy;
    let t = if len > 0.0 {
        (-(a.0 * dx + a.1 * dy) / len).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (a.0 + t * dx).hypot(a.1 + t * dy)
}

/// Fewer points with the same shape: none left out is farther than
/// `tolerance` from the line that replaces it.
pub fn simplify(points: &[(f64, f64)], tolerance: f64) -> Vec<usize> {
    if points.len() < 3 {
        return (0..points.len()).collect();
    }
    let mut keep = vec![false; points.len()];
    keep[0] = true;
    keep[points.len() - 1] = true;
    let mut todo = vec![(0, points.len() - 1)];
    while let Some((a, b)) = todo.pop() {
        let mut far = (tolerance, 0);
        for i in a + 1..b {
            let p = points[i];
            let shift = |q: (f64, f64)| (q.0 - p.0, q.1 - p.1);
            let d = from_origin(shift(points[a]), shift(points[b]));
            if d > far.0 {
                far = (d, i);
            }
        }
        if far.1 > 0 {
            keep[far.1] = true;
            todo.push((a, far.1));
            todo.push((far.1, b));
        }
    }
    (0..points.len()).filter(|&i| keep[i]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_land_and_sea() {
        assert!(land().countries.iter().any(|c| c.code == "GR"));
        assert!(!land().coasts.is_empty() && !land().borders.is_empty());
        // Tel Aviv's beach, and Jerusalem, 50 km inland.
        assert!(km_to_coast(32.080, 34.765, 5.0).is_some_and(|km| km < 2.0));
        assert_eq!(km_to_coast(31.778, 35.235, 20.0), None);
    }

    #[test]
    fn a_straight_line_needs_two_points() {
        let line: Vec<(f64, f64)> = (0..100).map(|i| (i as f64, 0.0)).collect();
        assert_eq!(simplify(&line, 0.01), [0, 99]);
        let bent = [(0.0, 0.0), (5.0, 5.0), (10.0, 0.0)];
        assert_eq!(simplify(&bent, 0.5), [0, 1, 2]);
    }
}
