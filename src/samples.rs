//! Two made-up trips to try Wayleaf with, and to test it on: a trek across
//! the Galilee with a GPX file, and a beach week in Crete. Every photo is
//! drawn here, so nobody's own pictures are needed.

use std::f32::consts::TAU;
use std::path::{Path, PathBuf};

use anyhow::Result;
use chrono::{Duration, NaiveDate, NaiveDateTime, NaiveTime};
use image::{Rgb, RgbImage};
use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};
use rayon::prelude::*;

#[derive(Debug, Clone)]
pub struct Made {
    pub photos: PathBuf,
    pub gpx: PathBuf,
    /// How many photos. The clips beside them aren't counted.
    pub count: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Scene {
    Ridges,
    Forest,
    Stream,
    Trail,
    Tent,
    Summit,
    Lake,
    Sea,
    Beach,
    Harbour,
    Village,
    Sunset,
    /// A sunset over the sea.
    Dusk,
    Table,
    Street,
}

struct Shot {
    at: NaiveDateTime,
    lat: f64,
    lon: f64,
    alt: f64,
    scene: Scene,
    seed: u64,
    portrait: bool,
    small: bool,
}

/// Three small clips, made with ffmpeg by moving over photos drawn here: one
/// as an Android phone writes it, with the clock's time in its name, one an
/// iPhone held upright wrote, and one of an old camera, which browsers don't
/// play.
pub const CLIPS: [(&str, &[u8]); 3] = [
    (
        "2026/07/VID_20260714_100500.mp4",
        include_bytes!("clips/sea.mp4"),
    ),
    ("2026/04/IMG_0731.MOV", include_bytes!("clips/view.mov")),
    (
        "2026/07/20260716_131500.avi",
        include_bytes!("clips/harbour.avi"),
    ),
];

/// Achziv beach to the Sea of Galilee, with heights: the "Sea to Sea" walk.
const TRAIL: &[(f64, f64, f64, usize)] = &[
    (33.0480, 35.1020, 3.0, 0),
    (33.0510, 35.1450, 40.0, 0),
    (33.0440, 35.1850, 130.0, 0),
    (33.0450, 35.2260, 230.0, 0),
    (33.0440, 35.2262, 180.0, 1),
    (33.0390, 35.2600, 260.0, 1),
    (33.0360, 35.2950, 420.0, 1),
    (33.0230, 35.3400, 600.0, 1),
    (33.0140, 35.3850, 850.0, 1),
    (33.0142, 35.3852, 850.0, 2),
    (32.9970, 35.4130, 1190.0, 2),
    (32.9750, 35.4300, 900.0, 2),
    (32.9480, 35.4420, 620.0, 2),
    (32.9330, 35.4590, 480.0, 2),
    (32.9328, 35.4592, 480.0, 3),
    (32.9130, 35.4760, 250.0, 3),
    (32.8860, 35.4860, 60.0, 3),
    (32.8600, 35.5050, -120.0, 3),
    (32.8450, 35.5260, -208.0, 3),
];

/// Make the photo folder (by year, then month) and the GPX file.
/// `quick` draws small photos, for tests.
pub fn make(into: &Path, quick: bool) -> Result<Made> {
    let photos = into.join("Photos");
    let gpx = into.join("sea-to-sea.gpx");
    std::fs::create_dir_all(&photos)?;

    let mut rng = StdRng::seed_from_u64(7);
    let mut shots = home_life(&mut rng);
    let track = trek_track();
    std::fs::write(&gpx, gpx_text(&track))?;
    shots.extend(trek(&track, &mut rng));
    shots.extend(beach_week(&mut rng));

    let count = shots.len();
    shots
        .par_iter()
        .enumerate()
        .try_for_each(|(i, shot)| -> Result<()> {
            let dir = photos.join(shot.at.format("%Y/%m").to_string());
            std::fs::create_dir_all(&dir)?;
            let path = dir.join(format!(
                "IMG_{}_{i:03}.jpg",
                shot.at.format("%Y%m%d_%H%M%S")
            ));
            std::fs::write(path, photo(shot, quick)?)?;
            Ok(())
        })?;
    for (at, clip) in CLIPS {
        std::fs::write(photos.join(at), clip)?;
    }
    Ok(Made { photos, gpx, count })
}

fn day(y: i32, m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, d).expect("a real date")
}

fn at(date: NaiveDate, hour: f64) -> NaiveDateTime {
    date.and_time(NaiveTime::MIN) + Duration::seconds((hour * 3600.0) as i64)
}

/// Ordinary weeks in Tel Aviv, so the engine knows where home is.
fn home_life(rng: &mut StdRng) -> Vec<Shot> {
    let mut out = Vec::new();
    for (from, weeks) in [(day(2026, 2, 1), 26), (day(2026, 9, 20), 8)] {
        for week in 0..weeks {
            for offset in [0, 3, 5] {
                let date = from + Duration::days(week * 7 + offset);
                // Away on the trek or at the beach.
                let trek = day(2026, 4, 1)..=day(2026, 4, 8);
                let beach = day(2026, 7, 9)..=day(2026, 7, 20);
                if trek.contains(&date) || beach.contains(&date) {
                    continue;
                }
                out.push(Shot {
                    at: at(date, rng.random_range(9.0..20.0)),
                    lat: 32.0809 + rng.random_range(-0.01..0.01),
                    lon: 34.7806 + rng.random_range(-0.008..0.008),
                    alt: 20.0,
                    scene: Scene::Street,
                    seed: rng.random(),
                    portrait: rng.random_bool(0.3),
                    small: true,
                });
            }
        }
    }
    out
}

struct Point {
    lat: f64,
    lon: f64,
    ele: f64,
    at: NaiveDateTime,
}

/// The trail walked point by point: bends between the known places, and a
/// pace that slows uphill.
fn trek_track() -> Vec<Vec<Point>> {
    let mut rng = StdRng::seed_from_u64(33);
    let mut days: Vec<Vec<Point>> = Vec::new();
    for d in 0..4usize {
        let places: Vec<_> = TRAIL.iter().filter(|p| p.3 == d).collect();
        let mut clock = at(day(2026, 4, 3) + Duration::days(d as i64), 7.4);
        let mut points: Vec<Point> = Vec::new();
        for pair in places.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let km = smriti::services::album_suggestions::haversine_km(a.0, a.1, b.0, b.1);
            let steps = (km / 0.045).ceil().max(2.0) as usize;
            let bends: Vec<(f64, f64, f64)> = (1..=5)
                .map(|k| {
                    let size = 0.0042 / k as f64;
                    (
                        rng.random_range(-size..size),
                        k as f64 * std::f64::consts::PI,
                        rng.random_range(-14.0..14.0) * 2.0 / k as f64,
                    )
                })
                .collect();
            for s in 0..steps {
                let t = s as f64 / steps as f64;
                let ease = t * t * (3.0 - 2.0 * t);
                let off: f64 = bends.iter().map(|(a, f, _)| a * (f * t).sin()).sum();
                let hump: f64 = bends.iter().map(|(_, f, h)| h * (f * t).sin()).sum();
                let (dy, dx) = (b.0 - a.0, b.1 - a.1);
                let len = (dx * dx + dy * dy).sqrt().max(1e-9);
                let point = Point {
                    lat: a.0 + dy * t - dx / len * off,
                    lon: a.1 + dx * t + dy / len * off,
                    ele: a.2 + (b.2 - a.2) * ease + hump,
                    at: clock,
                };
                if let Some(last) = points.last() {
                    let m = 1000.0
                        * smriti::services::album_suggestions::haversine_km(
                            last.lat, last.lon, point.lat, point.lon,
                        );
                    let climb = (point.ele - last.ele).max(0.0);
                    clock += Duration::seconds((m / 1.05 + climb * 6.0) as i64);
                }
                points.push(Point { at: clock, ..point });
            }
        }
        days.push(points);
    }
    days
}

fn gpx_text(days: &[Vec<Point>]) -> String {
    let mut out = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<gpx version=\"1.1\" creator=\"Wayleaf samples\" xmlns=\"http://www.topografix.com/GPX/1/1\">\n",
    );
    for (i, points) in days.iter().enumerate() {
        out += &format!("<trk><name>Sea to Sea, day {}</name><trkseg>\n", i + 1);
        for p in points {
            // GPX keeps UTC; Israel is three hours ahead in April.
            let utc = p.at - Duration::hours(3);
            out += &format!(
                "<trkpt lat=\"{:.6}\" lon=\"{:.6}\"><ele>{:.1}</ele><time>{}Z</time></trkpt>\n",
                p.lat,
                p.lon,
                p.ele,
                utc.format("%Y-%m-%dT%H:%M:%S")
            );
        }
        out += "</trkseg></trk>\n";
    }
    out + "</gpx>\n"
}

fn trek(track: &[Vec<Point>], rng: &mut StdRng) -> Vec<Shot> {
    use Scene::*;
    let scenes: [&[Scene]; 4] = [
        &[
            Sea, Beach, Trail, Trail, Forest, Stream, Forest, Trail, Ridges, Ridges, Forest,
            Sunset, Tent,
        ],
        &[
            Tent, Forest, Stream, Stream, Forest, Trail, Ridges, Trail, Village, Forest, Ridges,
            Ridges, Sunset, Tent,
        ],
        &[
            Ridges, Trail, Forest, Trail, Ridges, Summit, Summit, Ridges, Trail, Forest, Stream,
            Village, Table, Sunset, Tent,
        ],
        &[
            Trail, Stream, Stream, Forest, Ridges, Trail, Stream, Village, Trail, Lake, Lake,
            Table, Sunset,
        ],
    ];
    let mut out = Vec::new();
    for (points, scenes) in track.iter().zip(scenes) {
        for (i, &scene) in scenes.iter().enumerate() {
            let t = (i as f64 + rng.random_range(0.1..0.7)) / scenes.len() as f64;
            let p = &points[(t * (points.len() - 1) as f64) as usize];
            let when = match scene {
                Sunset => at(p.at.date(), 18.85),
                Tent if i > 0 => at(p.at.date(), 20.1),
                _ => p.at,
            };
            let seed = rng.random();
            let portrait = rng.random_bool(0.28);
            out.push(Shot {
                at: when,
                lat: p.lat,
                lon: p.lon,
                alt: p.ele,
                scene,
                seed,
                portrait,
                small: false,
            });
            // People press twice: the engine should drop these.
            if i % 5 == 2 {
                out.push(Shot {
                    at: when + Duration::seconds(2),
                    lat: p.lat,
                    lon: p.lon,
                    alt: p.ele,
                    scene,
                    seed,
                    portrait,
                    small: false,
                });
            }
        }
    }
    out
}

fn beach_week(rng: &mut StdRng) -> Vec<Shot> {
    use Scene::*;
    // Around Chania and the west coast of Crete.
    let days: [(f64, f64, &[Scene]); 7] = [
        (35.5170, 24.0180, &[Harbour, Street, Harbour, Table, Dusk]),
        (35.5130, 23.9380, &[Beach, Sea, Beach, Table, Beach, Dusk]),
        (
            35.2710,
            23.5410,
            &[Beach, Sea, Beach, Sea, Beach, Beach, Dusk],
        ),
        (35.5145, 23.9400, &[Sea, Beach, Table, Sea, Dusk]),
        (
            35.5830,
            23.5930,
            &[Sea, Beach, Beach, Ridges, Sea, Beach, Dusk],
        ),
        (
            35.5160,
            24.0170,
            &[Street, Harbour, Table, Street, Harbour, Dusk],
        ),
        (35.5135, 23.9385, &[Beach, Sea, Beach, Harbour]),
    ];
    let mut out = Vec::new();
    for (d, (lat, lon, scenes)) in days.into_iter().enumerate() {
        let date = day(2026, 7, 11) + Duration::days(d as i64);
        let first = if d == 0 { 15.0 } else { 9.5 };
        for (i, &scene) in scenes.iter().enumerate() {
            let hour = match scene {
                Dusk => 20.4,
                _ => {
                    first
                        + (19.0 - first) * (i as f64 + rng.random_range(0.0..0.6))
                            / scenes.len() as f64
                }
            };
            out.push(Shot {
                at: at(date, hour),
                lat: lat + rng.random_range(-0.004..0.004),
                lon: lon + rng.random_range(-0.004..0.004),
                alt: 4.0,
                scene,
                seed: rng.random(),
                portrait: rng.random_bool(0.3),
                small: false,
            });
        }
    }
    out
}

// ---- drawing ----

type Colour = [f32; 3];

fn mix(a: Colour, b: Colour, t: f32) -> Colour {
    let t = t.clamp(0.0, 1.0);
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

fn hex(c: u32) -> Colour {
    [
        ((c >> 16) & 255) as f32,
        ((c >> 8) & 255) as f32,
        (c & 255) as f32,
    ]
}

fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn hash(x: i32, y: i32, seed: u32) -> f32 {
    let mut n = (x as u32).wrapping_mul(374_761_393)
        ^ (y as u32).wrapping_mul(668_265_263)
        ^ seed.wrapping_mul(2_246_822_519);
    n = (n ^ (n >> 13)).wrapping_mul(1_274_126_177);
    ((n ^ (n >> 16)) & 0xffff) as f32 / 65535.0
}

fn noise(x: f32, y: f32, seed: u32) -> f32 {
    let (xi, yi) = (x.floor(), y.floor());
    let (fx, fy) = (x - xi, y - yi);
    let (u, v) = (fx * fx * (3.0 - 2.0 * fx), fy * fy * (3.0 - 2.0 * fy));
    let (xi, yi) = (xi as i32, yi as i32);
    let top = hash(xi, yi, seed) * (1.0 - u) + hash(xi + 1, yi, seed) * u;
    let low = hash(xi, yi + 1, seed) * (1.0 - u) + hash(xi + 1, yi + 1, seed) * u;
    top * (1.0 - v) + low * v
}

fn fbm(x: f32, y: f32, seed: u32, octaves: u32) -> f32 {
    let (mut sum, mut size, mut scale) = (0.0, 0.5, 1.0);
    for o in 0..octaves {
        sum += size * noise(x * scale, y * scale, seed.wrapping_add(o * 101));
        size *= 0.5;
        scale *= 2.03;
    }
    sum
}

/// Everything a scene needs to know about its light.
struct Light {
    top: Colour,
    low: Colour,
    sun: (f32, f32),
    glow: Colour,
    dark: f32,
}

fn light(scene: Scene, hour: f32, rng: &mut StdRng) -> Light {
    let sun = (rng.random_range(0.15..0.85), rng.random_range(0.12..0.3));
    if scene == Scene::Tent && !(6.0..19.0).contains(&hour) {
        return Light {
            top: hex(0x0b1430),
            low: hex(0x35406b),
            sun,
            glow: hex(0xcfd8ff),
            dark: 0.72,
        };
    }
    if matches!(scene, Scene::Sunset | Scene::Dusk) {
        let skies = [
            (0x2b3a67, 0xf6a55b),
            (0x5b3a6e, 0xf28a6a),
            (0x35547f, 0xffc27a),
        ];
        let (top, low) = skies[rng.random_range(0..skies.len())];
        return Light {
            top: hex(top),
            low: hex(low),
            sun: (sun.0, 0.5),
            glow: hex(0xfff0c2),
            dark: 0.42,
        };
    }
    let skies = [
        (0x4f93c9, 0xd6ebf2),
        (0x3f86c2, 0xc3e0ee),
        (0x6fa6c9, 0xeae9da),
        (0x5a9ecf, 0xe3eef0),
    ];
    let (top, low) = skies[rng.random_range(0..skies.len())];
    Light {
        top: hex(top),
        low: hex(low),
        sun,
        glow: hex(0xfffbe8),
        dark: 0.0,
    }
}

fn draw(shot: &Shot, w: u32, h: u32) -> RgbImage {
    let mut rng = StdRng::seed_from_u64(shot.seed);
    use chrono::Timelike;
    let hour = shot.at.hour() as f32 + shot.at.minute() as f32 / 60.0;
    let sky = light(shot.scene, hour, &mut rng);
    let s: u32 = rng.random();
    let horizon: f32 = rng.random_range(0.42..0.6);
    let shift: f32 = rng.random_range(0.0..40.0);
    let aspect = w as f32 / h as f32;
    let blobs: Vec<(f32, f32, f32, Colour)> = things(shot.scene, horizon, &mut rng);

    let ridge = |x: f32, k: f32, base: f32, size: f32| {
        base - size * fbm(x * (1.2 + k * 0.9) + shift + k * 17.0, k, s, 6)
    };
    let ridges: Vec<[f32; 4]> = match shot.scene {
        Scene::Ridges
        | Scene::Summit
        | Scene::Trail
        | Scene::Village
        | Scene::Lake
        | Scene::Tent
        | Scene::Sunset
        | Scene::Forest
        | Scene::Stream => (0..w)
            .map(|px| {
                let x = px as f32 / w as f32 * aspect;
                std::array::from_fn(|k| {
                    let kf = k as f32;
                    ridge(x, kf, horizon + 0.02 + kf * 0.105, 0.34 - kf * 0.05)
                })
            })
            .collect(),
        Scene::Sea | Scene::Dusk => (0..w)
            .map(|px| {
                let u = px as f32 / w as f32;
                let x = u * aspect;
                let head = ridge(x, 1.0, horizon + 0.13, 0.36) + 0.35 * smooth(0.2, 0.9, u);
                [head, 0.0, 0.0, 0.0]
            })
            .collect(),
        _ => Vec::new(),
    };

    let mut img = RgbImage::new(w, h);
    for (px, py, pixel) in img.enumerate_pixels_mut() {
        let (u, v) = (px as f32 / w as f32, py as f32 / h as f32);
        let x = u * aspect;
        let col_ridges = ridges.get(px as usize);
        let mut c = background(
            shot.scene, &sky, x, v, aspect, horizon, shift, s, col_ridges,
        );
        for &(bx, by, r, colour) in &blobs {
            c = blob(shot.scene, c, x, v, bx * aspect, by, r, colour, s);
        }
        if sky.dark > 0.0 && shot.scene != Scene::Dusk {
            c = mix(
                c,
                hex(0x101426),
                sky.dark * 0.75 * smooth(horizon - 0.2, horizon + 0.25, v),
            );
        }
        // A little grain and falling light at the corners, like a lens.
        let grain = (hash(px as i32, py as i32, s) - 0.5) * 11.0;
        let edge = 1.0 - 0.22 * ((u - 0.5).powi(2) + (v - 0.5).powi(2)) * 2.0;
        *pixel = Rgb([0, 1, 2].map(|i| ((c[i] + grain) * edge).clamp(0.0, 255.0) as u8));
    }
    img
}

#[allow(clippy::too_many_arguments)]
fn background(
    scene: Scene,
    sky: &Light,
    x: f32,
    v: f32,
    aspect: f32,
    horizon: f32,
    shift: f32,
    s: u32,
    col_ridges: Option<&[f32; 4]>,
) -> Colour {
    use Scene::*;
    if scene == Table {
        let plank = (v * 7.0 + 0.15 * fbm(x * 2.0, v * 40.0, s, 3)).fract();
        let wood = mix(
            hex(0x9a6b45),
            hex(0xc4966a),
            fbm(x * 3.0 + shift, v * 60.0, s, 4),
        );
        return mix(wood, hex(0x5a3b26), 1.0 - smooth(0.0, 0.05, plank));
    }
    let mut c = mix(sky.top, sky.low, (v / horizon).powf(1.3));
    let d = ((x - sky.sun.0 * aspect).powi(2) + (v - sky.sun.1).powi(2)).sqrt();
    c = mix(c, sky.glow, 0.75 * (-d * 5.0).exp());
    if d < 0.032 && scene != Tent {
        c = sky.glow;
    }
    let cloud = fbm(x * 2.2 + shift, v * 6.0, s ^ 9, 5);
    c = mix(
        c,
        sky.glow,
        0.7 * smooth(0.52, 0.78, cloud) * (1.0 - v / horizon).max(0.0),
    );
    if scene == Tent && hash((x * 420.0) as i32, (v * 420.0) as i32, s) > 0.9965 {
        c = hex(0xffffff);
    }

    match scene {
        Ridges | Summit | Trail | Village | Lake | Tent | Sunset | Forest | Stream => {
            let greens = if scene == Sunset {
                [0x6f5a78, 0x54466a, 0x3c3355, 0x282641]
            } else if matches!(scene, Summit) {
                [0x9db1bd, 0x7f9197, 0x6f7a68, 0x5d6146]
            } else {
                [0x8fb0b8, 0x6d9689, 0x4f7a56, 0x3c6240]
            };
            let tops = col_ridges.expect("precomputed ridges");
            for (k, green) in greens.into_iter().enumerate() {
                let kf = k as f32;
                let top = tops[k];
                if v > top {
                    let depth = smooth(0.0, 0.25, v - top);
                    let tex = fbm(x * (14.0 + kf * 16.0), v * (18.0 + kf * 20.0), s ^ 3, 4);
                    c = mix(
                        hex(green),
                        mix(hex(green), hex(0x20331f), 0.55),
                        tex * 0.9 + depth * 0.25,
                    );
                    let lit = fbm(
                        (x + 0.012) * (14.0 + kf * 16.0),
                        (v - 0.01) * (18.0 + kf * 20.0),
                        s ^ 3,
                        4,
                    );
                    c = mix(c, sky.glow, ((tex - lit) * 0.8).clamp(0.0, 0.16));
                }
            }
            if scene == Lake && v > horizon + 0.16 {
                c = water(sky, x, v, horizon + 0.16, s, hex(0x2f6f8f));
            }
            if matches!(scene, Trail | Summit) && v > horizon + 0.2 {
                let t = (v - horizon - 0.2) / (0.8 - horizon);
                let mid = 0.5 * aspect + 0.16 * (t * 5.0 + shift).sin() * (1.0 - t);
                let half = 0.012 + 0.16 * t * t;
                let edge = (x - mid).abs() + 0.02 * fbm(x * 30.0, v * 30.0, s, 3);
                let path = mix(hex(0xd9c39a), hex(0xa98a5f), fbm(x * 40.0, v * 60.0, s, 3));
                c = mix(path, c, smooth(half, half + 0.02, edge));
            }
            if scene == Stream && v > horizon + 0.12 {
                let t = (v - horizon - 0.12) / (0.88 - horizon);
                let mid = 0.5 * aspect + 0.2 * (t * 4.0 + shift).sin() * (1.0 - t * 0.6);
                let half = 0.03 + 0.24 * t;
                let edge = (x - mid).abs() + 0.05 * fbm(x * 12.0, v * 12.0, s, 3);
                let mut wet = water(sky, x, v, horizon, s, hex(0x3d8a86));
                wet = mix(
                    wet,
                    hex(0xffffff),
                    0.8 * smooth(0.62, 0.75, fbm(x * 16.0, v * 50.0, s ^ 77, 4)),
                );
                c = mix(wet, c, smooth(half, half + 0.025, edge));
            }
            c
        }
        Sea | Dusk => {
            if v > horizon {
                let deep = if scene == Dusk {
                    hex(0x3b4a7a)
                } else {
                    hex(0x1682a3)
                };
                water(sky, x, v, horizon, s, deep)
            } else {
                let head = col_ridges.expect("precomputed headland")[0];
                if v > head {
                    mix(hex(0x8c9a83), hex(0x6a7663), fbm(x * 20.0, v * 20.0, s, 4))
                } else {
                    c
                }
            }
        }
        Beach => {
            let shore = 0.72 + 0.04 * (x * 2.6 + shift).sin() + 0.02 * (x * 9.0).sin();
            if v > shore {
                let sand = mix(hex(0xf0dcb4), hex(0xd9bd8c), fbm(x * 26.0, v * 70.0, s, 4));
                mix(hex(0xc9ab7c), sand, smooth(shore + 0.012, shore + 0.05, v))
            } else if v > shore - 0.012 {
                hex(0xffffff)
            } else if v > horizon {
                let t = (v - horizon) / (shore - horizon);
                water(sky, x, v, horizon, s, mix(hex(0x1482a6), hex(0x7fd8cf), t))
            } else {
                c
            }
        }
        Harbour | Street => {
            let ground = if scene == Harbour { 0.66 } else { 0.8 };
            let width = 0.13;
            let i = ((x + shift) / width).floor();
            let roof = 0.22 + 0.24 * hash(i as i32, 5, s);
            if v > ground {
                if scene == Harbour {
                    let mut wet = water(sky, x, v, ground, s, hex(0x276d86));
                    let j = ((x + shift + 0.01 * (v * 90.0).sin()) / width).floor() as i32;
                    wet = mix(wet, wall(j, s), 0.35 * (1.0 - (v - ground) * 2.6).max(0.0));
                    wet
                } else {
                    mix(hex(0xa9a196), hex(0x857d74), fbm(x * 40.0, v * 60.0, s, 3))
                }
            } else if v > roof {
                let fx = ((x + shift) / width).fract();
                let mut c = mix(
                    wall(i as i32, s),
                    hex(0xffffff),
                    0.12 * fbm(x * 40.0, v * 40.0, s, 3),
                );
                let (wx, wy) = ((fx * 3.0).fract(), ((v - roof) * 9.0).fract());
                if (0.3..0.7).contains(&wx) && (0.3..0.75).contains(&wy) && v < ground - 0.07 {
                    c = mix(
                        hex(0x33475a),
                        sky.low,
                        0.4 * hash(i as i32 * 9 + (fx * 3.0) as i32, (v * 9.0) as i32, s),
                    );
                }
                if v < roof + 0.014 {
                    c = hex(0xb4593c);
                }
                mix(c, hex(0x20202a), 0.3 * smooth(0.9, 1.0, fx))
            } else {
                c
            }
        }
        Table => c,
    }
}

fn wall(i: i32, s: u32) -> Colour {
    const WALLS: [u32; 6] = [0xf1e3c8, 0xe9b98a, 0xe8d6d0, 0xf4efe4, 0xd98f6c, 0xbfd3d1];
    hex(WALLS[(hash(i, 1, s) * 5.99) as usize])
}

fn water(sky: &Light, x: f32, v: f32, top: f32, s: u32, deep: Colour) -> Colour {
    let far = (v - top).max(0.001);
    let wave = fbm(
        x * (4.0 / (far + 0.12)).min(26.0),
        v * 90.0 / (0.3 + far * 2.0),
        s ^ 21,
        4,
    );
    let mut c = mix(mix(sky.low, deep, smooth(0.0, 0.16, far)), deep, 0.35);
    c = mix(c, sky.glow, 0.55 * smooth(0.56, 0.74, wave));
    mix(c, hex(0x0b3448), 0.35 * smooth(0.55, 0.3, wave))
}

/// What stands in the scene: (x, y, size, colour), 0 to 1.
fn things(scene: Scene, horizon: f32, rng: &mut StdRng) -> Vec<(f32, f32, f32, Colour)> {
    use Scene::*;
    let pick = |rng: &mut StdRng, from: &[u32]| hex(from[rng.random_range(0..from.len())]);
    let brights = [0xe4572e, 0xf2b33d, 0x2a9d8f, 0xd6246e, 0xffffff, 0x3a6ea5];
    match scene {
        Forest | Stream | Lake => (0..rng.random_range(7..14))
            .map(|_| {
                let y: f32 = rng.random_range(horizon + 0.12..0.98);
                (
                    rng.random_range(0.0..1.0),
                    y,
                    0.08 + 0.3 * (y - horizon),
                    pick(rng, &[0x2f5a37, 0x3f7044, 0x54803f, 0x2a4c3a]),
                )
            })
            .collect(),
        Beach => (0..rng.random_range(2..6))
            .map(|_| {
                (
                    rng.random_range(0.05..0.95),
                    rng.random_range(0.74..0.9),
                    rng.random_range(0.06..0.12),
                    pick(rng, &brights),
                )
            })
            .collect(),
        Sea | Dusk | Harbour => (0..rng.random_range(2..5))
            .map(|_| {
                (
                    rng.random_range(0.05..0.95),
                    rng.random_range(0.72..0.92),
                    rng.random_range(0.04..0.1),
                    pick(rng, &brights),
                )
            })
            .collect(),
        Tent => vec![(
            rng.random_range(0.3..0.7),
            0.86,
            rng.random_range(0.13..0.2),
            pick(rng, &[0xf2b33d, 0xe4572e, 0x2a9d8f]),
        )],
        Table => (0..rng.random_range(3..6))
            .map(|i| {
                let col = i as f32 / 5.0;
                (
                    0.12 + col,
                    rng.random_range(0.2..0.8),
                    rng.random_range(0.14..0.24),
                    pick(rng, &[0xc8462c, 0x7fa650, 0xf0c04a, 0x8a4f7d, 0xe88f3a]),
                )
            })
            .collect(),
        Village => (0..9)
            .map(|_| {
                (
                    rng.random_range(0.1..0.9),
                    rng.random_range(horizon + 0.12..horizon + 0.3),
                    rng.random_range(0.03..0.06),
                    pick(rng, &[0xf1e9da, 0xe6d3b8, 0xf6f1e7]),
                )
            })
            .collect(),
        Summit => vec![(
            rng.random_range(0.3..0.7),
            horizon + 0.2,
            0.07,
            hex(0xd6246e),
        )],
        _ => Vec::new(),
    }
}

#[allow(clippy::too_many_arguments)]
fn blob(
    scene: Scene,
    c: Colour,
    x: f32,
    y: f32,
    bx: f32,
    by: f32,
    r: f32,
    colour: Colour,
    s: u32,
) -> Colour {
    use Scene::*;
    let (dx, dy) = (x - bx, y - by);
    match scene {
        Forest | Stream | Lake => {
            // A tree: an uneven crown over a thin trunk.
            if dx.abs() < r * 0.05 && (-r * 0.6..0.0).contains(&dy) {
                return hex(0x4b3a2a);
            }
            let ragged = 0.35 * fbm(x * 30.0, y * 30.0, s ^ 5, 3);
            let crown = (dx / (r * 0.42)).powi(2) + ((dy + r * 0.95) / (r * 0.62)).powi(2);
            if crown + ragged < 1.1 {
                let shade = fbm(x * 45.0, y * 45.0, s ^ 6, 3);
                return mix(
                    mix(
                        colour,
                        hex(0xd9e08a),
                        0.3 * smooth(0.0, -r * 0.5, dx + dy + r),
                    ),
                    hex(0x14251a),
                    shade * 0.8,
                );
            }
            c
        }
        Beach => {
            // A parasol and its shadow.
            let shadow = (dx - r * 0.5).powi(2) / (r * r) + (dy - 0.004).powi(2) / (r * r * 0.04);
            let mut c = if shadow < 1.0 {
                mix(c, hex(0x7a6448), 0.4)
            } else {
                c
            };
            if dx.abs() < 0.0022 && (-r * 1.1..0.0).contains(&dy) {
                c = hex(0xf3f3f3);
            }
            let top = dy + r * 1.05;
            if top < 0.0 && dx * dx + top * top * 3.4 < r * r {
                let stripe = ((dx / r + 1.0) * 4.0) as i32 % 2 == 0;
                c = if stripe { colour } else { hex(0xfdfaf2) };
                c = mix(c, hex(0x30303a), 0.25 * smooth(0.0, r, dx));
            }
            c
        }
        Sea | Dusk | Harbour => {
            // A small boat with a sail.
            let hull = dy / (r * 0.22);
            if (0.0..1.0).contains(&hull) && dx.abs() < r * (0.8 - 0.3 * hull) {
                return mix(colour, hex(0x20303a), hull * 0.4);
            }
            if (-r * 1.7..-0.004).contains(&dy) && (0.0..(r * 1.7 + dy) * 0.42).contains(&dx) {
                return mix(hex(0xfcfaf4), hex(0xc9d3d8), dx / r);
            }
            c
        }
        Tent => {
            let t = (dy + r) / r;
            if (0.0..1.0).contains(&t) && dx.abs() < r * 1.1 * t {
                let glow = (-((dx * dx + (dy + r * 0.3).powi(2)) / (r * r * 0.4))).exp();
                let side = if dx > 0.0 { 0.25 } else { 0.0 };
                return mix(mix(colour, hex(0x40302a), side), hex(0xfff0b8), glow * 0.8);
            }
            c
        }
        Table => {
            let d = (dx * dx + dy * dy).sqrt();
            if d < r * 0.66 {
                return mix(
                    colour,
                    mix(colour, hex(0xfff3c8), 0.6),
                    smooth(0.45, 0.65, fbm(x * 34.0, y * 34.0, s ^ 8, 4)),
                );
            }
            if d < r {
                return mix(
                    hex(0xfbfaf6),
                    hex(0xd4d6d6),
                    smooth(r * 0.9, r * 0.66, d) * 0.5,
                );
            }
            if ((dx - 0.012).powi(2) + (dy - 0.016).powi(2)).sqrt() < r * 1.03 {
                return mix(c, hex(0x1c120a), 0.45);
            }
            c
        }
        Village => {
            if dx.abs() < r && (0.0..r * 1.1).contains(&dy) {
                let window =
                    (dx.abs() - r * 0.5).abs() < r * 0.14 && (r * 0.3..r * 0.65).contains(&dy);
                return if window {
                    hex(0x3e5363)
                } else {
                    mix(colour, hex(0x9a8f80), if dx > 0.0 { 0.22 } else { 0.0 })
                };
            }
            if (-r * 0.6..0.0).contains(&dy) && dx.abs() < r * 1.1 * (1.0 + dy / (r * 0.6)) {
                return hex(0xb8583a);
            }
            c
        }
        Summit => {
            // A cairn with a flag on it.
            let angle = (dy.atan2(dx) / TAU * 9.0).sin();
            if dy > -r && dy < 0.0 && dx.abs() < r * 0.55 * (1.0 + dy / r).max(0.12) + 0.004 * angle
            {
                return mix(hex(0x8d8a80), hex(0x55534b), fbm(x * 60.0, y * 60.0, s, 3));
            }
            if dx.abs() < 0.002 && (-r * 2.4..-r * 0.8).contains(&dy) {
                return hex(0x3a3a3a);
            }
            if (-r * 2.4..-r * 1.8).contains(&dy) && (0.0..r * 0.9).contains(&dx) {
                return colour;
            }
            c
        }
        _ => c,
    }
}

// ---- the file ----

fn photo(shot: &Shot, quick: bool) -> Result<Vec<u8>> {
    let long: u32 = match (quick, shot.small) {
        // collage_picks skips photos under 300,000 pixels; 640x480 is 307,200.
        (true, _) => 640,
        (_, true) => 800,
        _ => 1440,
    };
    let short = long * 3 / 4;
    let (w, h) = if shot.portrait {
        (short, long)
    } else {
        (long, short)
    };
    let img = draw(shot, w, h);
    let mut jpeg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 88).encode_image(&img)?;
    Ok(with_exif(
        &jpeg,
        shot.at,
        Some((shot.lat, shot.lon, shot.alt)),
        1,
    ))
}

/// Put when and where a photo was taken into a JPEG.
pub fn with_exif(
    jpeg: &[u8],
    taken: NaiveDateTime,
    place: Option<(f64, f64, f64)>,
    orientation: u16,
) -> Vec<u8> {
    with_camera(jpeg, taken, place, orientation, "Sample camera")
}

/// The same, taken with a camera of this name.
pub fn with_camera(
    jpeg: &[u8],
    taken: NaiveDateTime,
    place: Option<(f64, f64, f64)>,
    orientation: u16,
    camera: &str,
) -> Vec<u8> {
    // A TIFF block: the main directory, the EXIF one, the GPS one, then the
    // values too long to sit in a directory.
    enum Value {
        Short(u16),
        Long(u32),
        Byte(u8),
        Text(Vec<u8>),
        Ratios(Vec<(u32, u32)>),
    }
    fn directory(entries: &[(u16, Value)], at: u32) -> Vec<u8> {
        let mut head = (entries.len() as u16).to_le_bytes().to_vec();
        let mut tail: Vec<u8> = Vec::new();
        let tail_at = at + 2 + entries.len() as u32 * 12 + 4;
        for (tag, value) in entries {
            head.extend(tag.to_le_bytes());
            let (kind, count, bytes): (u16, u32, Vec<u8>) = match value {
                Value::Byte(b) => (1, 1, vec![*b]),
                Value::Text(t) => (2, t.len() as u32, t.clone()),
                Value::Short(n) => (3, 1, n.to_le_bytes().to_vec()),
                Value::Long(n) => (4, 1, n.to_le_bytes().to_vec()),
                Value::Ratios(r) => (
                    5,
                    r.len() as u32,
                    r.iter()
                        .flat_map(|(a, b)| [a.to_le_bytes(), b.to_le_bytes()].concat())
                        .collect(),
                ),
            };
            head.extend(kind.to_le_bytes());
            head.extend(count.to_le_bytes());
            if bytes.len() <= 4 {
                let mut four = bytes;
                four.resize(4, 0);
                head.extend(four);
            } else {
                head.extend((tail_at + tail.len() as u32).to_le_bytes());
                tail.extend(bytes);
                if tail.len() % 2 == 1 {
                    tail.push(0);
                }
            }
        }
        head.extend(0u32.to_le_bytes());
        head.extend(tail);
        head
    }
    let text = |s: &str| Value::Text([s.as_bytes(), &[0]].concat());
    let degrees = |v: f64| {
        let v = v.abs();
        let (d, m) = (v.floor(), (v.fract() * 60.0).floor());
        let sec = (v.fract() * 60.0).fract() * 60.0;
        Value::Ratios(vec![
            (d as u32, 1),
            (m as u32, 1),
            ((sec * 1000.0).round() as u32, 1000),
        ])
    };
    let stamp = taken.format("%Y:%m:%d %H:%M:%S").to_string();

    let main = |exif: u32, gps: u32| {
        let mut entries = vec![
            (0x010f, text("Wayleaf")),
            (0x0110, text(camera)),
            (0x0112, Value::Short(orientation)),
            (0x0132, text(&stamp)),
            (0x8769, Value::Long(exif)),
        ];
        if place.is_some() {
            entries.push((0x8825, Value::Long(gps)));
        }
        directory(&entries, 8)
    };
    let exif_at = 8 + main(0, 0).len() as u32;
    let exif = directory(&[(0x9003, text(&stamp)), (0x9004, text(&stamp))], exif_at);
    let gps_at = exif_at + exif.len() as u32;
    let mut tiff = b"II*\0\x08\0\0\0".to_vec();
    tiff.extend(main(exif_at, gps_at));
    tiff.extend(exif);
    if let Some((lat, lon, alt)) = place {
        tiff.extend(directory(
            &[
                (1, text(if lat < 0.0 { "S" } else { "N" })),
                (2, degrees(lat)),
                (3, text(if lon < 0.0 { "W" } else { "E" })),
                (4, degrees(lon)),
                (5, Value::Byte(u8::from(alt < 0.0))),
                (6, Value::Ratios(vec![((alt.abs() * 10.0) as u32, 10)])),
            ],
            gps_at,
        ));
    }

    let mut out = jpeg[..2].to_vec();
    out.extend([0xff, 0xe1]);
    out.extend(((tiff.len() + 8) as u16).to_be_bytes());
    out.extend(b"Exif\0\0");
    out.extend(tiff);
    out.extend(&jpeg[2..]);
    out
}
