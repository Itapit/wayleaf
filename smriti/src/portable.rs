//! Portable mode: Smriti runs from a folder on an external drive and keeps
//! everything of its own there, so the drive can go from computer to
//! computer.
//!
//! It is on when `portable.txt` or the `SmritiData` folder sits beside the
//! program. Settings, feature downloads, the window's own storage and the
//! crash log then live in `SmritiData` instead of the user's profile.
//!
//! The drive gets another letter on another computer, so folders on the
//! app's own drive are saved relative to it (see [`to_saved`]).

use std::path::{Path, PathBuf};
use std::sync::LazyLock;

/// Smriti's own folder beside the program. Never scanned for photos.
pub const DATA_FOLDER: &str = "SmritiData";
const MARKER_FILE: &str = "portable.txt";

/// Stands for the app's own drive in a saved path. `<` can't be in a
/// Windows file name, so no real folder looks like this.
const APP_DRIVE: &str = "<app-drive>";

/// The folder the program is in, when it is portable.
static APP_DIR: LazyLock<Option<PathBuf>> = LazyLock::new(|| {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    is_portable_dir(dir).then(|| dir.to_path_buf())
});

static DATA_DIR: LazyLock<Option<PathBuf>> = LazyLock::new(|| Some(app_dir()?.join(DATA_FOLDER)));

static DRIVE: LazyLock<Option<PathBuf>> = LazyLock::new(|| drive_of(app_dir()?));

fn is_portable_dir(dir: &Path) -> bool {
    dir.join(MARKER_FILE).is_file() || dir.join(DATA_FOLDER).is_dir()
}

/// Whether this is the portable version.
pub fn is_portable() -> bool {
    APP_DIR.is_some()
}

/// The folder the portable program is in.
pub fn app_dir() -> Option<&'static Path> {
    APP_DIR.as_deref()
}

/// Where the portable version keeps its own files.
pub fn data_dir() -> Option<&'static Path> {
    DATA_DIR.as_deref()
}

/// The root of the drive the portable program is on.
pub fn drive() -> Option<&'static Path> {
    DRIVE.as_deref()
}

#[cfg(windows)]
fn drive_of(dir: &Path) -> Option<PathBuf> {
    use std::path::Component;
    let mut parts = dir.components();
    match (parts.next(), parts.next()) {
        (Some(prefix @ Component::Prefix(_)), Some(root @ Component::RootDir)) => {
            Some([prefix, root].iter().collect())
        }
        _ => None,
    }
}

/// The topmost folder on the same file system: its mount point.
#[cfg(unix)]
fn drive_of(dir: &Path) -> Option<PathBuf> {
    use std::os::unix::fs::MetadataExt;
    let device = |p: &Path| std::fs::metadata(p).ok().map(|m| m.dev());
    let own = device(dir)?;
    dir.ancestors()
        .take_while(|p| device(p) == Some(own))
        .last()
        .map(Path::to_path_buf)
}

/// `path` as it is saved: relative to `drive` when it is on it.
pub(crate) fn to_saved(path: &Path, drive: &Path) -> PathBuf {
    match path.strip_prefix(drive) {
        Ok(rest) => Path::new(APP_DRIVE).join(rest),
        Err(_) => path.to_path_buf(),
    }
}

/// The path that was saved, on `drive` as it is mounted now.
pub(crate) fn from_saved(path: &Path, drive: &Path) -> PathBuf {
    match path.strip_prefix(APP_DRIVE) {
        Ok(rest) if rest.as_os_str().is_empty() => drive.to_path_buf(),
        Ok(rest) => drive.join(rest),
        Err(_) => path.to_path_buf(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_marker_or_the_data_folder_makes_it_portable() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!is_portable_dir(dir.path()));
        std::fs::write(dir.path().join(MARKER_FILE), b"").unwrap();
        assert!(is_portable_dir(dir.path()));
        std::fs::remove_file(dir.path().join(MARKER_FILE)).unwrap();
        std::fs::create_dir(dir.path().join(DATA_FOLDER)).unwrap();
        assert!(is_portable_dir(dir.path()));
    }

    #[test]
    fn saved_folders_follow_the_drive() {
        let (old, new, other) = if cfg!(windows) {
            (r"E:\", r"G:\", r"C:\Users\me\Pictures")
        } else {
            ("/media/a/SSD", "/media/b/SSD", "/home/me/Pictures")
        };
        let (old, new) = (Path::new(old), Path::new(new));
        for folder in ["Photos", "Family/2019"] {
            let saved = to_saved(&old.join(folder), old);
            assert_eq!(from_saved(&saved, new), new.join(folder));
        }
        // The whole drive as the library.
        assert_eq!(from_saved(&to_saved(old, old), new), new);
        // A folder on the computer itself stays as it is.
        let other = Path::new(other);
        assert_eq!(to_saved(other, old), other);
        assert_eq!(from_saved(other, new), other);
    }

    #[test]
    fn the_drive_holds_the_program() {
        let dir = tempfile::tempdir().unwrap();
        let drive = drive_of(dir.path()).unwrap();
        assert!(dir.path().starts_with(&drive));
        assert!(drive.is_dir());
    }

    #[cfg(windows)]
    #[test]
    fn the_drive_is_its_letter() {
        assert_eq!(
            drive_of(Path::new(r"F:\Apps\Smriti")).unwrap(),
            Path::new(r"F:\")
        );
    }
}
