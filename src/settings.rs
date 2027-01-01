//! What the person chose.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::ai::local::Size;
use crate::paths::{same_drive_relative, write_atomic, Paths};

/// Goes up when a default changes that `catch_up` has to bring over.
const DEFAULTS: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Settings {
    /// The photo folder. Relative to the app's drive when it is on it, since
    /// the drive gets another letter on another computer.
    pub library: Option<PathBuf>,
    pub library_on_app_drive: bool,
    /// The name on the home site.
    pub home_title: String,
    /// Which defaults the file was saved with, for `catch_up`. Files from
    /// before this was noted have none.
    #[serde(default)]
    defaults: u32,
    /// How big a trip's site may get, in megabytes.
    pub site_budget_mb: u32,
    /// What captions are written in.
    pub language: String,
    /// Which size of caption model. None: whatever fits the computer.
    pub caption_model: Option<Size>,
    /// Offer the caption model beside a trip, until someone said not now.
    pub offer_captions: bool,
    /// The same for what puts videos on sites.
    pub offer_videos: bool,
    /// Other devices on the home network may look.
    pub share: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            library: None,
            library_on_app_drive: false,
            home_title: "Our trips".into(),
            defaults: DEFAULTS,
            site_budget_mb: 100,
            language: "English".into(),
            caption_model: None,
            offer_captions: true,
            offer_videos: true,
            share: false,
        }
    }
}

impl Settings {
    pub fn load(paths: &Paths) -> Self {
        match std::fs::read(paths.settings()) {
            Ok(bytes) => serde_json::from_slice(&bytes)
                .map(Self::catch_up)
                .unwrap_or_else(|e| {
                    // Kept, not overwritten: it may be worth repairing by hand.
                    tracing::warn!("settings could not be read, starting with the defaults: {e}");
                    let _ =
                        std::fs::rename(paths.settings(), paths.data.join("settings.broken.json"));
                    Self::default()
                }),
            Err(_) => Self::default(),
        }
    }

    /// The file holds every setting, so an old default looks like a choice.
    fn catch_up(mut self) -> Self {
        if self.defaults < 1 && self.site_budget_mb == 20 {
            self.site_budget_mb = 100;
        }
        self.defaults = DEFAULTS;
        self
    }

    pub fn save(&self, paths: &Paths) -> std::io::Result<()> {
        write_atomic(&paths.settings(), &serde_json::to_vec_pretty(self)?)
    }

    pub fn set_library(&mut self, root: &Path) {
        match same_drive_relative(root) {
            Some(rest) => {
                self.library = Some(rest);
                self.library_on_app_drive = true;
            }
            None => {
                self.library = Some(root.to_path_buf());
                self.library_on_app_drive = false;
            }
        }
    }

    pub fn library_root(&self) -> Option<PathBuf> {
        let saved = self.library.as_ref()?;
        if self.library_on_app_drive {
            Some(smriti::portable::drive()?.join(saved))
        } else {
            Some(saved.clone())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_and_loads_and_survives_a_broken_file() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::under(dir.path());
        paths.create().unwrap();
        let mut s = Settings::default();
        s.set_library(Path::new("/photos"));
        s.home_title = "הטיולים שלנו".into();
        s.save(&paths).unwrap();
        assert_eq!(Settings::load(&paths), s);
        assert_eq!(s.library_root().unwrap(), Path::new("/photos"));

        std::fs::write(paths.settings(), b"{ nope").unwrap();
        assert_eq!(Settings::load(&paths), Settings::default());
        assert!(paths.data.join("settings.broken.json").exists());
    }

    #[test]
    fn loads_older_settings_with_removed_connection_fields() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::under(dir.path());
        paths.create().unwrap();
        let old = serde_json::json!({
            "home_title": "Summer",
            "site_budget_mb": 30,
            "vercel_team": "team_old",
            "home_project": "prj_old",
            "home_url": "https://old.vercel.app",
            "external_model": "claude-opus-5-6",
            "language": "Hebrew"
        });
        std::fs::write(paths.settings(), serde_json::to_vec(&old).unwrap()).unwrap();
        let loaded = Settings::load(&paths);
        assert_eq!(loaded.home_title, "Summer");
        assert_eq!(loaded.site_budget_mb, 30);
        assert_eq!(loaded.language, "Hebrew");
        assert!(!paths.data.join("settings.broken.json").exists());
    }

    #[test]
    fn the_old_size_limit_becomes_the_new_one_once() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::under(dir.path());
        paths.create().unwrap();
        std::fs::write(paths.settings(), br#"{ "site_budget_mb": 20 }"#).unwrap();
        let mut loaded = Settings::load(&paths);
        assert_eq!(loaded.site_budget_mb, 100);
        // Chosen after that, it stays.
        loaded.site_budget_mb = 20;
        loaded.save(&paths).unwrap();
        assert_eq!(Settings::load(&paths).site_budget_mb, 20);
    }
}
