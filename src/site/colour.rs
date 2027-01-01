//! Colours read from the photos themselves. The same photos always give the
//! same colours, and words on them can always be read.

/// Hue, saturation and lightness, each from 0 to 1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hsl(pub f64, pub f64, pub f64);

/// A ground and the words on it, as the page writes them.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Field {
    pub ground: String,
    pub ink: String,
}

/// What a photo looks like from afar.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Look {
    /// The colour that gives it its mood.
    pub main: Hsl,
    /// From 0 for black to 1.
    pub light: f64,
    /// Its top is smooth enough to write on.
    pub calm: bool,
    /// How light that top is.
    pub top: f64,
}

/// Words need this much contrast at least (WCAG asks for 4.5).
const LEAST: f64 = 6.0;

fn hsl(rgb: [f64; 3]) -> Hsl {
    let [r, g, b] = rgb;
    let (most, least) = (r.max(g).max(b), r.min(g).min(b));
    let (light, wide) = ((most + least) / 2.0, most - least);
    if wide < 1e-6 {
        return Hsl(0.0, 0.0, light);
    }
    let s = wide / (1.0 - (2.0 * light - 1.0).abs()).max(1e-6);
    let h = if most == r {
        ((g - b) / wide).rem_euclid(6.0)
    } else if most == g {
        (b - r) / wide + 2.0
    } else {
        (r - g) / wide + 4.0
    };
    Hsl(h / 6.0, s.min(1.0), light)
}

fn rgb(Hsl(h, s, l): Hsl) -> [f64; 3] {
    let wide = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let part = |n: f64| {
        let k = (n + h * 12.0).rem_euclid(12.0);
        l - wide / 2.0 * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0)
    };
    [part(0.0), part(8.0), part(4.0)]
}

fn shine(c: Hsl) -> f64 {
    let line = |v: f64| {
        if v <= 0.03928 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    let [r, g, b] = rgb(c).map(line);
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

pub fn contrast(a: Hsl, b: Hsl) -> f64 {
    let (a, b) = (shine(a), shine(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

pub fn hex(c: Hsl) -> String {
    let [r, g, b] = rgb(c).map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8);
    format!("#{r:02x}{g:02x}{b:02x}")
}

/// See a photo from afar: which colour it is about, and how light it is.
pub fn look(image: &image::RgbImage) -> Look {
    const SIDE: u32 = 40;
    let small = image::imageops::thumbnail(image, SIDE, SIDE);
    let all: Vec<[f64; 3]> = small
        .pixels()
        .map(|p| p.0.map(|v| f64::from(v) / 255.0))
        .collect();
    let n = all.len() as f64;
    let grey = |p: &[f64; 3]| 0.299 * p[0] + 0.587 * p[1] + 0.114 * p[2];
    let light = all.iter().map(grey).sum::<f64>() / n;

    // Each hue by how much of it there is and how strong. A small bright
    // thing counts, but the sky behind it does too.
    let mut bins = [(0.0f64, [0.0f64; 3]); 18];
    for p in &all {
        let Hsl(h, s, l) = hsl(*p);
        let vivid = s * (1.0 - (2.0 * l - 1.0).abs());
        let bin = &mut bins[((h * 18.0) as usize).min(17)];
        let weight = vivid * vivid + 0.02 * vivid;
        bin.0 += weight;
        for (sum, v) in bin.1.iter_mut().zip(p) {
            *sum += v * weight;
        }
    }
    let (weight, sum) = bins
        .into_iter()
        .max_by(|a, b| a.0.total_cmp(&b.0))
        .unwrap_or_default();
    let main = if weight / n < 0.002 {
        // Grey all over, as in snow or fog: a breath of blue.
        Hsl(0.58, 0.12, light)
    } else {
        hsl(sum.map(|v| v / weight))
    };

    let top: Vec<f64> = all[..(SIDE * SIDE / 3) as usize].iter().map(grey).collect();
    let mean = top.iter().sum::<f64>() / top.len() as f64;
    // Steps between neighbours, so that an even change from dark to light is
    // still calm.
    let rows: Vec<f64> = top
        .chunks(SIDE as usize)
        .map(|row| {
            let steps = row.windows(2).map(|w| (w[0] - w[1]).abs());
            steps.sum::<f64>() / row.len() as f64
        })
        .collect();
    let rough = rows.iter().sum::<f64>() / rows.len() as f64;
    // Roofs that reach into the sky are in the way of the last line.
    let roughest = rows.iter().copied().fold(0.0, f64::max);
    Look {
        main,
        light,
        calm: rough < 0.022 && roughest < 0.032,
        top: mean,
    }
}

/// The ground in this hue, as light as asked, with words that can be read.
pub fn field(of: Hsl, lightness: f64) -> Field {
    let Hsl(h, s, _) = of;
    let pale = lightness > 0.5;
    // Strong colours look dirty when dark and loud when light.
    let s = if pale {
        s.clamp(0.16, 0.62)
    } else {
        s.clamp(0.22, 0.66)
    };
    let s = if of.1 < 0.14 { of.1.max(0.1) } else { s };
    let ink = if pale {
        Hsl(h, s.max(0.35), 0.1)
    } else {
        Hsl(h, s.min(0.5), 0.96)
    };
    let mut ground = Hsl(h, s, lightness);
    while contrast(ground, ink) < LEAST && (0.03..0.97).contains(&ground.2) {
        ground.2 += if pale { 0.01 } else { -0.01 };
    }
    Field {
        ground: hex(ground),
        ink: hex(ink),
    }
}

/// How light the page is at an hour: pale at noon, deep at night.
pub fn daylight(hour: f64) -> f64 {
    match hour {
        h if h < 5.0 => 0.12,
        h if h < 7.5 => 0.74,
        h if h < 17.0 => 0.84,
        h if h < 19.0 => 0.72,
        h if h < 20.5 => 0.32,
        _ => 0.13,
    }
}

/// How far apart two hues are, from 0 to 0.5.
pub fn apart(a: Hsl, b: Hsl) -> f64 {
    let d = (a.0 - b.0).abs();
    d.min(1.0 - d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn there_and_back() {
        for c in [
            [0.2, 0.5, 0.9],
            [0.9, 0.1, 0.1],
            [0.3, 0.3, 0.3],
            [0.1, 0.8, 0.4],
        ] {
            for (a, b) in rgb(hsl(c)).iter().zip(c) {
                assert!((a - b).abs() < 1e-9, "{c:?}");
            }
        }
    }

    #[test]
    fn words_can_be_read_on_every_colour() {
        for h in 0..36 {
            for s in [0.0, 0.1, 0.4, 0.8, 1.0] {
                for light in [0.1, 0.3, 0.4, 0.45, 0.6, 0.75, 0.9] {
                    let f = field(Hsl(h as f64 / 36.0, s, 0.5), light);
                    let read = |t: &str| {
                        let part =
                            |i| f64::from(u8::from_str_radix(&t[i..i + 2], 16).unwrap()) / 255.0;
                        hsl([part(1), part(3), part(5)])
                    };
                    let c = contrast(read(&f.ground), read(&f.ink));
                    assert!(c >= 5.5, "{h} {s} {light}: {c:.1}");
                }
            }
        }
    }

    #[test]
    fn a_photo_gives_its_own_colour() {
        let paint = |at: &dyn Fn(u32, u32) -> [u8; 3]| {
            look(&image::RgbImage::from_fn(90, 60, |x, y| {
                image::Rgb(at(x, y))
            }))
        };
        // Sand under a grey sky.
        let desert = paint(&|_, y| {
            if y < 20 {
                [200, 202, 205]
            } else {
                [196, 110, 60]
            }
        });
        assert!(apart(desert.main, Hsl(0.06, 0.5, 0.5)) < 0.05, "{desert:?}");
        assert!(desert.calm && desert.top > 0.7);
        let snow = paint(&|x, _| [225 + (x % 7) as u8; 3]);
        assert!(snow.main.1 < 0.2);
        // A busy top is nothing to write on.
        let busy = paint(&|x, y| {
            if (x / 5 + y / 5) % 2 == 0 {
                [0; 3]
            } else {
                [255; 3]
            }
        });
        assert!(!busy.calm);
    }
}
