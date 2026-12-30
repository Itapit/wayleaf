//! Format-aware image opening.
//!
//! Wraps `image::open` so:
//!   - HEIC/HEIF (every modern iPhone photo) decodes through libheif
//!     when the `heic` Cargo feature is enabled, fails clearly
//!     otherwise.
//!   - RAW (NEF / CR2 / ARW / DNG / ORF / RW2 / PEF / RWL / SRW via the
//!     TIFF walker; CR3 and RAF via their own containers) decodes via the
//!     camera's embedded full-res JPEG preview when the `raw` feature is
//!     on (default).
//!   - Everything else falls through to the `image` crate.
//!
//! Call this from any code path that previously did `image::open(...)`
//! — thumbnail generation, face detection, brightness sampling.

use std::path::Path;

use image::DynamicImage;

use crate::services::photo_format::Inside;

/// Formats that need conversion before display in the system WebView.
pub fn needs_display_rendition(path: &Path) -> bool {
    let ext = path
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    is_raw_extension(&ext) || matches!(ext.as_str(), "raf" | "heic" | "heif" | "tif" | "tiff")
}

/// Open and decode an image. Returns a fully-decoded `DynamicImage`
/// regardless of the on-disk format. HEIC/HEIF route through libheif
/// when compiled in; RAW files route through `raw_preview` to extract
/// the embedded full-res JPEG preview (the camera's intended
/// rendering, much better than software-debayered output without
/// proprietary colour profiles); everything else uses the `image`
/// crate's native decoders.
pub fn open_image(path: &Path) -> Result<DynamicImage, String> {
    catch_decode(path, || open_image_unguarded(path))
}

/// Run a decoder, turning a panic inside it into an ordinary error.
///
/// Image, HEIC and RAW decoders are fed arbitrary files from users'
/// drives; one malformed file must fail that file, not the job or the
/// app. The panic hook still records the panic in the crash log.
pub fn catch_decode<T>(
    path: &Path,
    decode: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(decode))
        .unwrap_or_else(|_| Err(format!("decoder crashed on {}", path.display())))
}

fn open_image_unguarded(path: &Path) -> Result<DynamicImage, String> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase());

    // The name decides only for RAW, which looks like TIFF inside, and for a
    // HEIC that nothing recognises, so that libheif can say what is wrong.
    match (ext.as_deref(), Inside::of(path)) {
        (Some(e), _) if is_raw_extension(e) => decode_raw_via_preview(path),
        (_, Ok(Inside::Heif)) => decode_heic(path),
        (_, Ok(Inside::Image(_))) => image::ImageReader::open(path)
            .and_then(|reader| reader.with_guessed_format())
            .map_err(|e| e.to_string())?
            .decode()
            .map_err(|e| e.to_string()),
        (Some("heic") | Some("heif"), _) => decode_heic(path),
        _ => image::open(path).map_err(|e| e.to_string()),
    }
}

/// Recognises every TIFF-based RAW we route through the embedded-JPEG
/// path. Kept in sync with `scanner::SUPPORTED_EXTENSIONS` and
/// `reindexer`'s extension allowlist — adding a new RAW extension
/// means touching this list too.
pub fn is_raw_extension(e: &str) -> bool {
    matches!(
        e,
        "nef" | "cr2" | "cr3" | "arw" | "dng" | "orf" | "rw2" | "pef" | "rwl" | "srw" | "raf"
    )
}

/// Bytes of the embedded JPEG preview for any supported RAW: CR3 and RAF
/// have their own containers, everything else is TIFF-based.
#[cfg(feature = "raw")]
pub fn raw_preview_jpeg(path: &Path) -> Result<Option<Vec<u8>>, String> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase());
    match ext.as_deref() {
        Some("cr3") => crate::services::raw_containers::cr3_preview(path),
        Some("raf") => crate::services::raw_containers::raf_preview(path),
        _ => crate::services::raw_preview::extract_largest_preview(path),
    }
}

#[cfg(feature = "raw")]
fn decode_raw_via_preview(path: &Path) -> Result<DynamicImage, String> {
    let jpeg_bytes = raw_preview_jpeg(path)
        .map_err(|e| format!("RAW preview lookup failed for {}: {}", path.display(), e))?
        .ok_or_else(|| {
            format!(
                "RAW has no embedded JPEG preview: {}. Full-RAW Bayer decode is not supported in this build.",
                path.display()
            )
        })?;
    image::load_from_memory(&jpeg_bytes).map_err(|e| {
        format!(
            "embedded JPEG preview in {} is invalid: {}",
            path.display(),
            e
        )
    })
}

#[cfg(not(feature = "raw"))]
fn decode_raw_via_preview(path: &Path) -> Result<DynamicImage, String> {
    Err(format!(
        "RAW support not compiled in (rebuild with --features raw to decode {})",
        path.display()
    ))
}

#[cfg(feature = "heic")]
fn lib_heif() -> &'static libheif_rs::LibHeif {
    // Keep libheif initialized for the life of the process. Calling
    // `heif_deinit()` on every decode unregisters decoder plugins and clears
    // color-conversion caches without a mutex while other threads decode.
    static LIB_HEIF: std::sync::OnceLock<libheif_rs::LibHeif> = std::sync::OnceLock::new();
    LIB_HEIF.get_or_init(libheif_rs::LibHeif::new)
}

#[cfg(feature = "heic")]
const HEIC_MEMORY_LIMIT: u64 = 64 * 1024 * 1024;

#[cfg(feature = "heic")]
fn heic_decode_threads() -> u32 {
    std::thread::available_parallelism()
        .map(|n| (n.get() / 2).clamp(1, 2) as u32)
        .unwrap_or(2)
}

/// Version of the linked libheif library, when compiled with `heic`.
#[cfg(feature = "heic")]
pub fn heic_version() -> Option<String> {
    let [a, b, c] = lib_heif().version();
    Some(format!("{a}.{b}.{c}"))
}

/// Version of the linked libheif library, when compiled with `heic`.
#[cfg(not(feature = "heic"))]
pub fn heic_version() -> Option<String> {
    None
}

#[cfg(feature = "heic")]
fn with_heic_context<T>(
    path: &Path,
    f: impl FnOnce(&mut libheif_rs::HeifContext<'_>) -> Result<T, String>,
) -> Result<T, String> {
    use std::io::BufReader;

    use libheif_rs::{HeifContext, StreamReader};

    let _ = lib_heif();
    let len = std::fs::metadata(path)
        .map_err(|e| format!("HEIC open failed ({:?}): {e}", e.kind()))?
        .len();
    if len <= HEIC_MEMORY_LIMIT {
        let bytes =
            std::fs::read(path).map_err(|e| format!("HEIC read failed ({:?}): {e}", e.kind()))?;
        let mut ctx =
            HeifContext::read_from_bytes(&bytes).map_err(|e| format!("HEIC container: {e}"))?;
        f(&mut ctx)
    } else {
        let file = std::fs::File::open(path)
            .map_err(|e| format!("HEIC open failed ({:?}): {e}", e.kind()))?;
        let reader = StreamReader::new(BufReader::new(file), len);
        let mut ctx = HeifContext::read_from_reader(Box::new(reader))
            .map_err(|e| format!("HEIC container: {e}"))?;
        f(&mut ctx)
    }
}

/// Read a HEIC/HEIF photo's raw pixel dimensions from its container header
/// without decoding any tiles.
#[cfg(feature = "heic")]
pub fn heic_dimensions(path: &Path) -> Option<(u32, u32)> {
    catch_decode(path, || {
        with_heic_context(path, |ctx| {
            let handle = ctx
                .primary_image_handle()
                .map_err(|e| format!("HEIC primary_image_handle: {e}"))?;
            let (ispe_w, ispe_h) = (handle.ispe_width(), handle.ispe_height());
            if ispe_w > 0 && ispe_h > 0 {
                return Ok((ispe_w as u32, ispe_h as u32));
            }
            let (w, h) = (handle.width(), handle.height());
            if w > 0 && h > 0 {
                return Ok((w, h));
            }
            Err("HEIC: missing dimensions".to_string())
        })
    })
    .ok()
}

/// Read a HEIC/HEIF photo's raw pixel dimensions from its container header
/// without decoding any tiles.
#[cfg(not(feature = "heic"))]
pub fn heic_dimensions(_path: &Path) -> Option<(u32, u32)> {
    None
}

#[cfg(feature = "heic")]
fn decode_heic(path: &Path) -> Result<DynamicImage, String> {
    use libheif_rs::{ColorSpace, DecodingOptions, RgbChroma};

    // Phones record a turned photo in EXIF as well as in the container, and
    // callers apply the EXIF orientation themselves, as for every format.
    // Leave the container's out then, or the photo is turned twice.
    let turned_by_exif = crate::services::exif_extractor::ExifExtractor::extract(path)
        .orientation
        .is_some_and(|o| (2..=8).contains(&o));

    with_heic_context(path, |ctx| {
        ctx.set_max_decoding_threads(heic_decode_threads());
        let handle = ctx
            .primary_image_handle()
            .map_err(|e| format!("HEIC primary_image_handle: {e}"))?;
        let mut options = DecodingOptions::new();
        if let Some(options) = options.as_mut() {
            options.set_ignore_transformations(turned_by_exif);
            options.set_convert_hdr_to_8bit(true);
        }
        let img = lib_heif()
            .decode(&handle, ColorSpace::Rgb(RgbChroma::Rgb), options)
            .map_err(|e| format!("HEIC decode: {e}"))?;

        let planes = img.planes();
        let plane = planes
            .interleaved
            .ok_or_else(|| "HEIC: missing interleaved RGB plane".to_string())?;
        let (w, h) = (plane.width, plane.height);
        let stride = plane.stride;
        let mut buf = Vec::with_capacity((w as usize) * (h as usize) * 3);
        for y in 0..(h as usize) {
            let row_start = y * stride;
            let row_end = row_start + (w as usize) * 3;
            if row_end > plane.data.len() {
                return Err(format!(
                    "HEIC: RGB plane too short at row {} (need {}, have {})",
                    y,
                    row_end,
                    plane.data.len()
                ));
            }
            buf.extend_from_slice(&plane.data[row_start..row_end]);
        }
        image::RgbImage::from_raw(w, h, buf)
            .map(DynamicImage::ImageRgb8)
            .ok_or_else(|| "HEIC: RGB buffer size mismatch".to_string())
    })
}

#[cfg(not(feature = "heic"))]
fn decode_heic(path: &Path) -> Result<DynamicImage, String> {
    Err(format!(
        "HEIC support not compiled in (rebuild with --features heic to decode {})",
        path.display()
    ))
}

#[cfg(all(test, feature = "heic"))]
mod heic_tests {
    use super::*;
    use crate::services::{exif_extractor::ExifExtractor, image_utils::apply_exif_orientation};

    fn iphone_fixture() -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/data/iphone.heic")
    }

    fn is_red(rgb: &image::RgbImage, x: u32, y: u32) -> bool {
        let p = rgb.get_pixel(x, y).0;
        p[0] > 170 && p[1] < 90 && p[2] < 90
    }

    fn is_green(rgb: &image::RgbImage, x: u32, y: u32) -> bool {
        let p = rgb.get_pixel(x, y).0;
        p[1] > 140 && p[0] < 100
    }

    /// Phones say a photo is rotated twice: in EXIF, and in the HEIC
    /// container. The fixture is 400x200 with a red top-left square, to be
    /// turned a quarter clockwise.
    #[test]
    fn a_portrait_heic_is_turned_once() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/portrait-orientation-6.heic");
        let orientation = ExifExtractor::extract(&path).orientation.unwrap_or(1);
        assert_eq!(orientation, 6);
        let shown =
            apply_exif_orientation(open_image(&path).unwrap(), orientation.into()).to_rgb8();
        assert_eq!(shown.dimensions(), (200, 400));
        let is_red = |x, y| shown.get_pixel(x, y)[1] < 100;
        assert!(is_red(150, 50) && !is_red(50, 50) && !is_red(50, 350));
    }

    #[test]
    fn full_size_tiled_hdr_iphone_heic_decodes_right_way_up() {
        let path = iphone_fixture();
        let exif = ExifExtractor::extract(&path);
        let orientation = exif.orientation.unwrap_or(1);
        assert_eq!(orientation, 6);
        let raw = open_image(&path).expect("full-size tiled HEIC decode");
        assert_eq!((raw.width(), raw.height()), (5712, 4284));
        let shown = apply_exif_orientation(raw, orientation.into()).to_rgb8();
        assert_eq!(shown.dimensions(), (4284, 5712));
        assert!(is_red(&shown, 3600, 800), "top-right should be red");
        assert!(is_green(&shown, 3600, 4900), "bottom-right should be green");
        assert!(
            !is_red(&shown, 800, 800) && !is_green(&shown, 800, 800),
            "top-left should be neither red nor green"
        );
    }

    #[test]
    fn heic_in_hebrew_path_decodes() {
        let dir = tempfile::tempdir().unwrap();
        let nested = dir.path().join("טיול ביפן");
        std::fs::create_dir_all(&nested).unwrap();
        let path = nested.join("תמונה_1.HEIC");
        std::fs::copy(iphone_fixture(), &path).unwrap();
        let img = open_image(&path).expect("HEIC in Hebrew path should decode");
        assert_eq!((img.width(), img.height()), (5712, 4284));
    }

    #[test]
    fn concurrent_heic_decodes_do_not_race() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/portrait-orientation-6.heic");
        std::thread::scope(|scope| {
            let handles: Vec<_> = (0..6)
                .map(|_| {
                    let p = path.clone();
                    scope.spawn(move || {
                        for _ in 0..10 {
                            let img = open_image(&p).expect("concurrent HEIC decode");
                            assert_eq!((img.width(), img.height()), (400, 200));
                        }
                    })
                })
                .collect();
            for handle in handles {
                handle.join().unwrap();
            }
        });
    }

    #[test]
    fn heic_dimensions_reads_header_without_exif_dims() {
        let small = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/portrait-orientation-6.heic");
        assert_eq!(heic_dimensions(&small), Some((400, 200)));
        assert_eq!(heic_dimensions(&iphone_fixture()), Some((5712, 4284)));
    }
}
