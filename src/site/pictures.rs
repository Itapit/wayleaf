//! The site's photos: small copies made for the web.
//!
//! Each is drawn anew from the original, so place, camera and everything
//! else hidden in the file stays home. The originals are only read.

use std::collections::{HashMap, HashSet};
use std::io::{Cursor, Read};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use anyhow::{anyhow, Context, Result};
use image::imageops::FilterType;
use image::{DynamicImage, ImageDecoder, ImageReader, RgbImage};
use moxcms::{ColorProfile, Layout, TransformOptions};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use smriti::services::photo_format::Inside;
use smriti::services::{image_io, image_utils};

use super::films::{Film, MARK};
use crate::engine::Library;
use crate::jobs::Handle;
use crate::trips::{Trip, TripPhoto};

/// Longest side of the big copy, and WebP quality. Smaller steps are for
/// trips whose site would grow past its limit.
const STEPS: [(u32, f32); 8] = [
    (2560, 82.0),
    (2200, 80.0),
    (1800, 80.0),
    (1600, 76.0),
    (1500, 70.0),
    (1350, 62.0),
    (1200, 54.0),
    (1000, 45.0),
];
/// Longest side of the copy for phones and collages.
const SMALL: u32 = 800;
/// Longest side and quality of the copy in between: for wide photos on a
/// page, so only opening a photo loads the big one. A big copy that isn't
/// much larger does this itself.
const MIDDLE: (u32, f32) = (1600, 76.0);
/// The cover fills whole screens, so it is at least this.
const COVER: u32 = 2200;

/// A photo on the site.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Picture {
    /// Its files are `img/<name>.webp`, `img/<name>-s.webp` and, with a
    /// `middle_w`, `img/<name>-m.webp`.
    pub name: String,
    pub w: u32,
    pub h: u32,
    pub small_w: u32,
    #[serde(default)]
    pub middle_w: Option<u32>,
    /// The average colour, shown until it has loaded.
    pub colour: String,
    pub cover: bool,
    pub bytes: u64,
}

/// The longest side and quality of a big copy at this step.
fn sized(step: usize, cover: bool) -> (u32, f32) {
    let (most, quality) = STEPS[step];
    (if cover { most.max(COVER) } else { most }, quality)
}

fn name(p: &TripPhoto, step: usize, cover: bool) -> String {
    let (most, quality) = sized(step, cover);
    let mut hash = Sha256::new();
    // Goes up when copies are made in another way, or old ones would be kept.
    hash.update(b"2");
    hash.update(&p.photo.hash);
    hash.update(p.photo.orientation.to_le_bytes());
    hash.update(most.to_le_bytes());
    hash.update(quality.to_le_bytes());
    hash.update([cover as u8]);
    if let Some(c) = p.crop {
        for v in [c.x, c.y, c.w, c.h] {
            hash.update(v.to_le_bytes());
        }
    }
    hash.finalize()[..6]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// The colour profile in a file, when it has one.
fn profile(path: &Path) -> Option<Vec<u8>> {
    let kind = path.extension()?.to_str()?.to_ascii_lowercase();
    if Inside::of(path).ok()? == Inside::Heif {
        // In the header, as a `colr` box holding a `prof`ile.
        let mut head = Vec::new();
        std::fs::File::open(path)
            .ok()?
            .take(1 << 20)
            .read_to_end(&mut head)
            .ok()?;
        let at = head
            .windows(8)
            .position(|w| w == b"colrprof" || w == b"colrrICC")?;
        let size = u32::from_be_bytes(head.get(at.checked_sub(4)?..at)?.try_into().ok()?) as usize;
        return Some(head.get(at + 8..at - 4 + size)?.to_vec());
    }
    if image_io::is_raw_extension(&kind) {
        let preview = image_io::raw_preview_jpeg(path).ok()??;
        let reader = ImageReader::new(Cursor::new(preview))
            .with_guessed_format()
            .ok()?;
        return reader.into_decoder().ok()?.icc_profile().ok()?;
    }
    let reader = ImageReader::open(path).ok()?.with_guessed_format().ok()?;
    reader.into_decoder().ok()?.icc_profile().ok()?
}

/// Phones take photos in wider colours than sRGB. Without this they'd look
/// dull on the site.
fn to_srgb(image: RgbImage, icc: &[u8]) -> RgbImage {
    let turned = || -> Option<RgbImage> {
        let from = ColorProfile::new_from_slice(icc).ok()?;
        let way = from
            .create_transform_8bit(
                Layout::Rgb,
                &ColorProfile::new_srgb(),
                Layout::Rgb,
                TransformOptions::default(),
            )
            .ok()?;
        let mut out = vec![0u8; image.as_raw().len()];
        way.transform(image.as_raw(), &mut out).ok()?;
        RgbImage::from_raw(image.width(), image.height(), out)
    }();
    turned.unwrap_or(image)
}

fn shrink(image: &DynamicImage, most: u32) -> DynamicImage {
    let longest = image.width().max(image.height());
    if longest <= most {
        return image.clone();
    }
    // Averaging down to twice the size first is as sharp and far quicker.
    if longest > most * 3 {
        return image
            .thumbnail(most * 2, most * 2)
            .resize(most, most, FilterType::Lanczos3);
    }
    image.resize(most, most, FilterType::Lanczos3)
}

/// The photo as shown in the trip, no longer than `most`, in web colours.
fn open(library: &Library, p: &TripPhoto, most: u32) -> Result<DynamicImage> {
    let path = library.original(&p.photo)?;
    let image = image_io::open_image(&path).map_err(|e| anyhow!(e))?;
    let mut image = image_utils::apply_exif_orientation(image, p.photo.orientation);
    if let Some(c) = p.crop {
        let (w, h) = (image.width() as f64, image.height() as f64);
        image = image.crop_imm(
            (c.x * w).round() as u32,
            (c.y * h).round() as u32,
            ((c.w * w).round() as u32).max(1),
            ((c.h * h).round() as u32).max(1),
        );
    }
    let small = shrink(&image, most).to_rgb8();
    Ok(DynamicImage::ImageRgb8(match profile(&path) {
        Some(icc) => to_srgb(small, &icc),
        None => small,
    }))
}

fn webp(image: &DynamicImage, quality: f32) -> Result<Vec<u8>> {
    let owned;
    let rgb = match image.as_rgb8() {
        Some(rgb) => rgb,
        None => {
            owned = image.to_rgb8();
            &owned
        }
    };
    let encoded = webp::Encoder::from_rgb(rgb.as_raw(), rgb.width(), rgb.height())
        .encode_simple(false, quality)
        .map_err(|e| anyhow!("The photo couldn't be made smaller: {e:?}"))?;
    Ok(encoded.to_vec())
}

/// Whole or not there: a pulled cable can't leave half a photo behind.
fn put(path: &Path, bytes: &[u8]) -> Result<u64> {
    let part = path.with_extension("part");
    std::fs::write(&part, bytes)?;
    std::fs::rename(&part, path)?;
    Ok(bytes.len() as u64)
}

fn picture_pool() -> &'static rayon::ThreadPool {
    // Big phone photos take 150 MB each while open.
    static POOL: std::sync::OnceLock<rayon::ThreadPool> = std::sync::OnceLock::new();
    POOL.get_or_init(|| {
        rayon::ThreadPoolBuilder::new()
            .num_threads(
                std::thread::available_parallelism()
                    .map_or(2, |n| n.get())
                    .min(4),
            )
            .build()
            .expect("picture thread pool")
    })
}

fn make(library: &Library, p: &TripPhoto, dir: &Path, step: usize, cover: bool) -> Result<Picture> {
    let name = name(p, step, cover);
    let (most, quality) = sized(step, cover);
    let big = open(library, p, most)?;
    put_all(&big, name, quality, cover, dir)
}

/// The first picture of a video on the site, which is shown until it plays.
pub(super) fn of_video(first: &DynamicImage, name: &str, dir: &Path) -> Result<Picture> {
    let first = DynamicImage::ImageRgb8(first.to_rgb8());
    put_all(&first, name.to_string(), MIDDLE.1, false, dir)
}

/// The copies of one picture, by size.
fn put_all(
    big: &DynamicImage,
    name: String,
    quality: f32,
    cover: bool,
    dir: &Path,
) -> Result<Picture> {
    let small = shrink(big, SMALL);
    let dot = small.thumbnail_exact(1, 1).to_rgb8();
    let [r, g, b] = dot.get_pixel(0, 0).0;
    let mut bytes = put(
        &dir.join(format!("{name}-s.webp")),
        &webp(&small, quality.min(74.0))?,
    )? + put(&dir.join(format!("{name}.webp")), &webp(big, quality)?)?;
    let mut middle_w = None;
    if big.width().max(big.height()) > MIDDLE.0 * 5 / 4 {
        let middle = shrink(big, MIDDLE.0);
        bytes += put(
            &dir.join(format!("{name}-m.webp")),
            &webp(&middle, MIDDLE.1)?,
        )?;
        middle_w = Some(middle.width());
    }
    Ok(Picture {
        name,
        w: big.width(),
        h: big.height(),
        small_w: small.width(),
        middle_w,
        colour: format!("#{r:02x}{g:02x}{b:02x}"),
        cover,
        bytes,
    })
}

/// What was made before, so an unchanged photo isn't made again.
type Kept = HashMap<String, Picture>;

pub struct Pictures {
    pub by_id: HashMap<i64, Picture>,
    pub cover: Option<Picture>,
    /// Photos that couldn't be opened, by name.
    pub skipped: Vec<String>,
}

impl Pictures {
    /// What the photos take.
    pub fn bytes(&self) -> u64 {
        self.by_id
            .values()
            .chain(&self.cover)
            .map(|p| p.bytes)
            .sum()
    }
}

/// Make the trip's photos in `site/img`, within `budget` bytes.
pub fn make_all(
    library: &Library,
    trip: &Trip,
    site: &Path,
    notes: &Path,
    budget: u64,
    job: &Handle,
) -> Result<Pictures> {
    let dir = site.join("img");
    std::fs::create_dir_all(&dir)?;
    let kept: Kept = std::fs::read(notes)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    let kept = std::sync::Mutex::new(kept);
    let photos: Vec<&TripPhoto> = trip.stills().filter(|p| !p.missing).collect();
    let again = |p: &TripPhoto, step: usize, cover: bool| -> Result<Picture> {
        let name = name(p, step, cover);
        let had = kept.lock().unwrap().get(&name).cloned();
        if let Some(had) = had {
            let there = |end: &str| dir.join(format!("{name}{end}.webp")).is_file();
            if there("") && there("-s") && (had.middle_w.is_none() || there("-m")) {
                return Ok(had);
            }
        }
        let made = make(library, p, &dir, step, cover)?;
        kept.lock().unwrap().insert(name, made.clone());
        Ok(made)
    };

    let pool = picture_pool();

    // A few photos show how small the rest have to be.
    let few: Vec<&&TripPhoto> = photos
        .iter()
        .step_by((photos.len() / 6).max(1))
        .take(6)
        .collect();
    let fits_at = |candidate: usize| -> Result<bool> {
        job.check()?;
        job.step("Finding the right size", candidate as u64, 0);
        let sizes: Vec<u64> = pool.install(|| {
            few.par_iter()
                .filter_map(|p| again(p, candidate, false).ok())
                .map(|p| p.bytes)
                .collect()
        });
        let mean = sizes.iter().sum::<u64>() / sizes.len().max(1) as u64;
        Ok(mean * photos.len() as u64 <= budget * 9 / 10)
    };
    let mut step = 0;
    if !few.is_empty() && STEPS.len() > 1 && !fits_at(0)? {
        let (mut lo, mut hi) = (1usize, STEPS.len() - 1);
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            if fits_at(mid)? {
                hi = mid;
            } else {
                lo = mid + 1;
            }
        }
        step = lo;
    }

    loop {
        let done = AtomicU64::new(0);
        let total = photos.len() as u64;
        let skipped = std::sync::Mutex::new(Vec::new());
        let made: Vec<(i64, Picture)> = pool.install(|| {
            photos
                .par_iter()
                .filter_map(|p| {
                    if job.stopped() {
                        return None;
                    }
                    let made = again(p, step, false);
                    job.step(
                        "Making the photos small",
                        done.fetch_add(1, Ordering::Relaxed) + 1,
                        total,
                    );
                    match made {
                        Ok(made) => Some((p.photo.id, made)),
                        Err(e) => {
                            tracing::warn!("{}: {e:#}", p.photo.path);
                            skipped.lock().unwrap().push(p.photo.path.clone());
                            None
                        }
                    }
                })
                .collect()
        });
        job.check()?;
        let skipped = skipped.into_inner().unwrap();
        if made.is_empty() && total > 0 {
            anyhow::bail!("None of the trip's photos could be opened. Is the drive plugged in?");
        }
        let cover = trip
            .cover_photo()
            .filter(|p| !p.missing && !p.is_video())
            .and_then(|p| again(p, step, true).ok());
        let bytes: u64 =
            made.iter().map(|(_, p)| p.bytes).sum::<u64>() + cover.as_ref().map_or(0, |c| c.bytes);
        if bytes > budget && step + 1 < STEPS.len() {
            step += 1;
            continue;
        }

        // Only what the site shows stays.
        let used: HashSet<String> = made
            .iter()
            .map(|(_, p)| p.name.clone())
            .chain(cover.iter().map(|p| p.name.clone()))
            .collect();
        for file in std::fs::read_dir(&dir)?.flatten() {
            let file_name = file.file_name().to_string_lossy().to_string();
            let stem = file_name.split(['.', '-']).next().unwrap_or("");
            if stem.starts_with(MARK) {
                continue;
            }
            if !used.contains(stem) || file_name.ends_with(".part") {
                std::fs::remove_file(file.path())?;
            }
        }
        let mut kept = kept.into_inner().unwrap();
        kept.retain(|name, _| used.contains(name));
        crate::paths::write_replace(notes, &serde_json::to_vec(&kept)?)?;
        return Ok(Pictures {
            by_id: made.into_iter().collect(),
            cover,
            skipped,
        });
    }
}

/// A trip's cover for the home site, taken from the trip's own site.
pub fn card(site: &Path, trip: &str, trips: &Path, dir: &Path, name: &str) -> Result<Picture> {
    let read = |notes: &str| std::fs::read(trips.join(trip).join(notes));
    let kept: Kept = serde_json::from_slice(&read("pictures.json")?)?;
    // A trip with only videos begins with the first picture of one.
    let of_video = || -> Option<Picture> {
        let films: HashMap<String, Film> =
            serde_json::from_slice(&read("clips.json").ok()?).ok()?;
        let cover = films.into_values().find(|f| f.picture.cover)?;
        Some(cover.picture)
    };
    let cover = kept
        .into_values()
        .find(|p| p.cover)
        .or_else(of_video)
        .context("The trip has no cover")?;
    let image = image::open(site.join("img").join(format!("{}.webp", cover.name)))?;
    let big = shrink(&image, 1400);
    let small = shrink(&big, 700);
    let mut bytes = 0;
    for (end, image, quality) in [("", &big, 76.0), ("-s", &small, 72.0)] {
        let path = dir.join(format!("{name}{end}.webp"));
        bytes += match path.metadata() {
            Ok(there) => there.len(),
            Err(_) => put(&path, &webp(image, quality)?)?,
        };
    }
    Ok(Picture {
        name: name.to_string(),
        w: big.width(),
        h: big.height(),
        small_w: small.width(),
        middle_w: None,
        colour: cover.colour.clone(),
        cover: true,
        bytes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wide_colours_come_over_and_broken_profiles_are_left_alone() {
        let red = RgbImage::from_pixel(4, 4, image::Rgb([200, 60, 40]));
        let p3 = ColorProfile::new_display_p3().encode().unwrap();
        let out = to_srgb(red.clone(), &p3);
        // The same red needs more of it in the smaller sRGB.
        assert!(out.get_pixel(0, 0).0[0] > 205, "{:?}", out.get_pixel(0, 0));
        assert_eq!(to_srgb(red.clone(), b"not a profile"), red);
    }

    #[test]
    fn small_photos_are_not_blown_up() {
        let image = DynamicImage::new_rgb8(300, 200);
        assert_eq!(shrink(&image, 800).width(), 300);
        assert_eq!(
            shrink(&DynamicImage::new_rgb8(4000, 3000), 800).height(),
            600
        );
    }
}
