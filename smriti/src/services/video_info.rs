//! How long a video is and its shape, read from the file without playing it.
//!
//! Phones write MP4 and QuickTime files, which are boxes inside boxes: `moov`
//! holds all there is to know, and the pictures are skipped. Old cameras wrote
//! AVI, which says the same at its start. Anything else answers nothing.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

/// A long 4K video has a few MB of it. More than this is a broken file.
const LARGEST_MOOV: u64 = 64 * 1024 * 1024;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct VideoInfo {
    pub duration_ms: Option<i64>,
    /// As shown: a video held upright is higher than it is wide.
    pub size: Option<(u32, u32)>,
    /// Everything an MP4 or QuickTime file says about itself.
    pub moov: Option<Vec<u8>>,
}

pub fn read(path: &Path) -> std::io::Result<VideoInfo> {
    let mut file = File::open(path)?;
    let mut start = Vec::new();
    file.by_ref().take(4096).read_to_end(&mut start)?;
    if start.starts_with(b"RIFF") && start.get(8..12) == Some(b"AVI ") {
        return Ok(avi(&start));
    }
    let Some(moov) = find_moov(&mut file)? else {
        return Ok(VideoInfo::default());
    };
    let duration_ms = child(&moov, b"mvhd").and_then(length);
    let size = boxes(&moov)
        .filter(|(kind, _)| kind == b"trak")
        .find_map(|(_, trak)| shape(trak));
    Ok(VideoInfo {
        duration_ms,
        size,
        moov: Some(moov),
    })
}

fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(
        bytes.get(at..at.checked_add(4)?)?.try_into().ok()?,
    ))
}

fn u64_at(bytes: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_be_bytes(
        bytes.get(at..at.checked_add(8)?)?.try_into().ok()?,
    ))
}

/// Go from box to box in the file, reading only their sizes, up to `moov`.
fn find_moov(file: &mut File) -> std::io::Result<Option<Vec<u8>>> {
    let end = file.metadata()?.len();
    let mut at = 0u64;
    while at + 8 <= end {
        file.seek(SeekFrom::Start(at))?;
        let mut head = Vec::with_capacity(16);
        file.by_ref().take(16).read_to_end(&mut head)?;
        let (Some(short), Some(kind)) = (u32_at(&head, 0), head.get(4..8)) else {
            break;
        };
        let (header, size) = match short {
            0 => (8, end - at),
            1 => match u64_at(&head, 8) {
                Some(long) => (16, long),
                None => break,
            },
            short => (8, u64::from(short)),
        };
        // Not such a file at all, or one that was cut off.
        if size < header || !kind.iter().all(|b| b.is_ascii_graphic() || *b == b' ') {
            break;
        }
        if kind == b"moov" {
            let inside = size - header;
            if inside > LARGEST_MOOV {
                break;
            }
            file.seek(SeekFrom::Start(at + header))?;
            let mut moov = Vec::new();
            file.by_ref().take(inside).read_to_end(&mut moov)?;
            return Ok(Some(moov));
        }
        let Some(next) = at.checked_add(size) else {
            break;
        };
        at = next;
    }
    Ok(None)
}

/// The boxes directly inside this one.
fn boxes(inside: &[u8]) -> impl Iterator<Item = ([u8; 4], &[u8])> {
    let mut rest = inside;
    std::iter::from_fn(move || {
        let size = u32_at(rest, 0)? as usize;
        let kind: [u8; 4] = rest.get(4..8)?.try_into().ok()?;
        let content = rest.get(8..size)?;
        rest = &rest[size..];
        Some((kind, content))
    })
}

fn child<'a>(inside: &'a [u8], kind: &[u8; 4]) -> Option<&'a [u8]> {
    boxes(inside).find(|(k, _)| k == kind).map(|(_, c)| c)
}

fn length(mvhd: &[u8]) -> Option<i64> {
    let (scale, units) = match mvhd.first()? {
        0 => (u32_at(mvhd, 12)?, u64::from(u32_at(mvhd, 16)?)),
        1 => (u32_at(mvhd, 20)?, u64_at(mvhd, 24)?),
        _ => return None,
    };
    // All ones is how such a file says that it doesn't know.
    if scale == 0 || units == 0 || units == u64::from(u32::MAX) || units == u64::MAX {
        return None;
    }
    i64::try_from(u128::from(units) * 1000 / u128::from(scale)).ok()
}

/// Width and height of a track with pictures, turned as it is shown.
fn shape(trak: &[u8]) -> Option<(u32, u32)> {
    let hdlr = child(child(trak, b"mdia")?, b"hdlr")?;
    if hdlr.get(8..12)? != b"vide" {
        return None;
    }
    let tkhd = child(trak, b"tkhd")?;
    let matrix = match tkhd.first()? {
        0 => 40,
        1 => 52,
        _ => return None,
    };
    let (a, b) = (
        u32_at(tkhd, matrix)? as i32,
        u32_at(tkhd, matrix + 4)? as i32,
    );
    // In 65536ths, and now and then just under the whole number.
    let whole = |at| u32_at(tkhd, at).map(|fixed| (fixed >> 16) + ((fixed >> 15) & 1));
    let (w, h) = (whole(matrix + 36)?, whole(matrix + 40)?);
    if w == 0 || h == 0 {
        return None;
    }
    Some(if a.unsigned_abs() < b.unsigned_abs() {
        (h, w)
    } else {
        (w, h)
    })
}

fn avi(start: &[u8]) -> VideoInfo {
    let read = || {
        let at = start.windows(4).position(|four| four == b"avih")? + 8;
        let number = |field: usize| {
            let at = at + field * 4;
            Some(u32::from_le_bytes(start.get(at..at + 4)?.try_into().ok()?))
        };
        Some((number(0)?, number(4)?, number(8)?, number(9)?))
    };
    let Some((frame_us, frames, w, h)) = read() else {
        return VideoInfo::default();
    };
    let ms = i64::from(frame_us) * i64::from(frames) / 1000;
    VideoInfo {
        duration_ms: (ms > 0).then_some(ms),
        size: (w > 0 && h > 0).then_some((w, h)),
        moov: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn boxed(kind: &[u8; 4], content: &[u8]) -> Vec<u8> {
        let mut out = (content.len() as u32 + 8).to_be_bytes().to_vec();
        out.extend_from_slice(kind);
        out.extend_from_slice(content);
        out
    }

    fn track(kind: &[u8; 4], matrix: [i32; 2], w: u32, h: u32) -> Vec<u8> {
        let mut tkhd = vec![0u8; 84];
        tkhd[40..44].copy_from_slice(&matrix[0].to_be_bytes());
        tkhd[44..48].copy_from_slice(&matrix[1].to_be_bytes());
        tkhd[76..80].copy_from_slice(&(w << 16).to_be_bytes());
        tkhd[80..84].copy_from_slice(&(h << 16).to_be_bytes());
        let mut hdlr = vec![0u8; 8];
        hdlr.extend_from_slice(kind);
        let mdia = boxed(b"mdia", &boxed(b"hdlr", &hdlr));
        boxed(b"trak", &[boxed(b"tkhd", &tkhd), mdia].concat())
    }

    fn read_bytes(bytes: &[u8]) -> VideoInfo {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("clip.mov");
        std::fs::write(&path, bytes).unwrap();
        read(&path).unwrap()
    }

    #[test]
    fn a_phone_video_held_upright() {
        let mut mvhd = vec![0u8; 100];
        mvhd[12..16].copy_from_slice(&600u32.to_be_bytes());
        mvhd[16..20].copy_from_slice(&7500u32.to_be_bytes());
        let moov = [
            boxed(b"mvhd", &mvhd),
            track(b"soun", [1 << 16, 0], 0, 0),
            track(b"vide", [0, 1 << 16], 1920, 1080),
        ]
        .concat();
        // The pictures come first, with their size in the long form.
        let mut file = boxed(b"ftyp", b"qt  ");
        file.extend_from_slice(&1u32.to_be_bytes());
        file.extend_from_slice(b"mdat");
        file.extend_from_slice(&(16 + 5000u64).to_be_bytes());
        file.extend_from_slice(&[7; 5000]);
        file.extend_from_slice(&boxed(b"moov", &moov));
        let info = read_bytes(&file);
        assert_eq!(info.duration_ms, Some(12_500));
        assert_eq!(info.size, Some((1080, 1920)));
        assert_eq!(info.moov, Some(moov));
    }

    #[test]
    fn what_is_broken_or_unknown_says_nothing() {
        assert_eq!(read_bytes(b""), VideoInfo::default());
        assert_eq!(read_bytes(&[0; 3000]), VideoInfo::default());
        assert_eq!(read_bytes(&[255; 3000]), VideoInfo::default());
        let cut = boxed(b"moov", &[0, 0, 0, 200, b'm', b'v', b'h', b'd', 0]);
        assert_eq!(read_bytes(&cut).duration_ms, None);
        assert_eq!(read_bytes(b"RIFF\0\0\0\0AVI avih"), VideoInfo::default());
    }
}
