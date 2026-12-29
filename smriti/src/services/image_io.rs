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

    match ext.as_deref() {
        Some("heic") | Some("heif") => decode_heic(path),
        Some(e) if is_raw_extension(e) => decode_raw_via_preview(path),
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
fn decode_heic(path: &Path) -> Result<DynamicImage, String> {
    use libheif_rs::{ColorSpace, DecodingOptions, HeifContext, LibHeif, RgbChroma};

    let lib = LibHeif::new();
    let ctx = HeifContext::read_from_file(
        path.to_str()
            .ok_or_else(|| format!("non-UTF8 HEIC path: {}", path.display()))?,
    )
    .map_err(|e| format!("HeifContext::read_from_file failed: {}", e))?;
    let handle = ctx
        .primary_image_handle()
        .map_err(|e| format!("HEIC primary_image_handle: {}", e))?;
    // Phones record a turned photo in EXIF as well as in the container, and
    // callers apply the EXIF orientation themselves, as for every format.
    // Leave the container's out then, or the photo is turned twice.
    let turned_by_exif = crate::services::exif_extractor::ExifExtractor::extract(path)
        .orientation
        .is_some_and(|o| (2..=8).contains(&o));
    let mut options = DecodingOptions::new();
    if let Some(options) = options.as_mut() {
        options.set_ignore_transformations(turned_by_exif);
    }
    let img = lib
        .decode(&handle, ColorSpace::Rgb(RgbChroma::Rgb), options)
        .map_err(|e| format!("HEIC decode: {}", e))?;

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
}
