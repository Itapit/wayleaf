//! Where Wayleaf keeps things.
//!
//! The portable version keeps everything beside `Wayleaf.exe`, so the drive
//! can go from computer to computer: `Trips` holds one folder per trip (what
//! was chosen, its GPX files and tickets, its website), `WayleafData` the
//! settings. Smriti's engine finds out it is portable by the `portable.txt`
//! beside the program, and keeps its own downloads in `SmritiData`.

use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct Paths {
    /// Settings, local AI models, the log.
    pub data: PathBuf,
    /// One folder per trip, plus `home` for the index site.
    pub trips: PathBuf,
}

impl Paths {
    pub fn under(home: &Path) -> Self {
        Self {
            data: home.join("WayleafData"),
            trips: home.join("Trips"),
        }
    }

    /// `WAYLEAF_HOME` wins (tests, development), then the portable folder,
    /// then this computer's own data folder.
    pub fn detect() -> Self {
        if let Some(home) = std::env::var_os("WAYLEAF_HOME") {
            return Self::under(Path::new(&home));
        }
        if let Some(dir) = smriti::portable::app_dir() {
            return Self::under(dir);
        }
        let base = dirs::data_dir().unwrap_or_else(|| PathBuf::from("."));
        Self::under(&base.join("Wayleaf"))
    }

    pub fn create(&self) -> std::io::Result<()> {
        std::fs::create_dir_all(&self.data)?;
        std::fs::create_dir_all(&self.trips)
    }

    /// The sample trips, when someone asked for them.
    pub fn samples(&self) -> PathBuf {
        self.data.with_file_name("Wayleaf samples")
    }

    pub fn settings(&self) -> PathBuf {
        self.data.join("settings.json")
    }

    /// What the person said about the trips found.
    pub fn answers(&self) -> PathBuf {
        self.data.join("found.json")
    }

    pub fn ai(&self) -> PathBuf {
        self.data.join("ai")
    }
}

/// Write a file so that a pulled cable leaves the old one or the new one,
/// never half of either.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let dir = path.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(dir)?;
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let tmp = dir.join(format!(".{name}.{:08x}.tmp", rand::random::<u32>()));
    let result = (|| {
        let mut file = std::fs::File::create(&tmp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

/// Write a regenerable or ephemeral file via a temporary file and rename,
/// without `sync_all`.
pub fn write_replace(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let dir = path.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(dir)?;
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let tmp = dir.join(format!(".{name}.{:08x}.tmp", rand::random::<u32>()));
    let result = std::fs::write(&tmp, bytes).and_then(|()| std::fs::rename(&tmp, path));
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

/// The drive a path is on, for telling whether it's still plugged in.
pub fn same_drive_relative(path: &Path) -> Option<PathBuf> {
    let drive = smriti::portable::drive()?;
    path.strip_prefix(drive).ok().map(Path::to_path_buf)
}
