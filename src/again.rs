//! Reading the photos again: which version of each step went over them last,
//! what was stopped halfway, and starting again from nothing.
//!
//! Start fresh never deletes the index it replaces. It is put aside whole,
//! beside the new one, and "Go back" changes the two places.

use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{bail, Context, Result};
use chrono::NaiveDateTime;
use rusqlite::Connection;
use serde::Serialize;
use smriti::db::db_path_for;
use smriti::services::semantic::SEMANTIC_MODEL_KEY;

use crate::engine::Library;

/// Reading dates and places. Goes up when Wayleaf reads them better than
/// before: "Your photos" then says so, beside the button that does it anew.
pub const DETAILS_VERSION: &str = "1";
/// Looking at the photos with the visual model. A new model counts as better
/// by itself, see [`look_version`].
const LOOK_VERSION: &str = "1";

/// A step that can go over every photo again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Details,
    Look,
}

impl Step {
    pub const ALL: [Step; 2] = [Step::Details, Step::Look];

    pub fn id(self) -> &'static str {
        match self {
            Step::Details => "details",
            Step::Look => "look",
        }
    }

    /// The version that reads photos now.
    pub fn version(self) -> String {
        match self {
            Step::Details => DETAILS_VERSION.into(),
            Step::Look => format!("{LOOK_VERSION} {SEMANTIC_MODEL_KEY}"),
        }
    }

    /// What read the photos of a library that says nothing: these were in use
    /// before versions were kept.
    fn first(self) -> &'static str {
        match self {
            Step::Details => "1",
            Step::Look => "1 immich-app/ViT-B-32-SigLIP2-256__webli",
        }
    }

    /// Note in an index that this version read all of it.
    pub(crate) fn note_done(self, index: &Connection) -> rusqlite::Result<()> {
        index.execute(
            "INSERT INTO library_meta (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            [self.done_key(), self.version()],
        )?;
        Ok(())
    }

    fn done_key(self) -> String {
        format!("wayleaf.done.{}", self.id())
    }

    fn again_key(self) -> String {
        format!("wayleaf.again.{}", self.id())
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct StepState {
    pub id: &'static str,
    /// Wayleaf does this better now than when these photos were read.
    pub outdated: bool,
    /// Stopped before the end: the next time carries on from there.
    pub unfinished: bool,
}

impl Library {
    pub fn steps(&self) -> Vec<StepState> {
        Step::ALL
            .into_iter()
            .map(|step| StepState {
                id: step.id(),
                outdated: self.step_outdated(step),
                unfinished: self.under_way(step).is_some(),
            })
            .collect()
    }

    pub fn step_outdated(&self, step: Step) -> bool {
        let by = self.get_meta(&step.done_key());
        by.as_deref().unwrap_or(step.first()) != step.version()
    }

    /// Every photo has been read by the version in use now.
    pub(crate) fn step_done(&self, step: Step) -> Result<()> {
        self.set_meta(&step.done_key(), &step.version())?;
        self.remove_meta(&step.again_key())
    }

    /// When the going over that isn't finished yet began. One begun by an
    /// older version doesn't count: it starts over.
    pub(crate) fn under_way(&self, step: Step) -> Option<String> {
        let kept = self.get_meta(&step.again_key())?;
        let (since, version) = kept.split_once('|')?;
        (version == step.version()).then(|| since.to_string())
    }

    pub(crate) fn begin(&self, step: Step) -> Result<String> {
        // As SQLite writes CURRENT_TIMESTAMP, to compare with.
        let now = chrono::Utc::now().format("%Y-%m-%d %H:%M:%S").to_string();
        self.set_meta(&step.again_key(), &format!("{now}|{}", step.version()))?;
        Ok(now)
    }
}

/// An index put aside by Start fresh or Go back.
#[derive(Debug, Clone)]
pub struct Kept {
    pub folder: PathBuf,
    /// When it was put aside, local time.
    pub at: Option<NaiveDateTime>,
}

const KEPT: &str = ".photovault-old-";
const KEPT_AT: &str = "%Y-%m-%d-%H%M%S";

/// The indexes put aside in a photo folder, newest first.
pub fn kept(root: &Path) -> Vec<Kept> {
    let Ok(entries) = std::fs::read_dir(root) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .flatten()
        // Not through a link: what it points at isn't ours.
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|name| name.starts_with(KEPT))
        .collect();
    names.sort_by(|a, b| b.cmp(a));
    names
        .into_iter()
        .map(|name| Kept {
            at: name[KEPT.len()..]
                .get(..17)
                .and_then(|at| NaiveDateTime::parse_from_str(at, KEPT_AT).ok()),
            folder: root.join(name),
        })
        .collect()
}

impl Kept {
    /// Smriti moves an original in here while it deletes it for good. If it
    /// was cut off in the middle, this is the only copy.
    pub fn holds_an_original(&self) -> bool {
        let Ok(entries) = std::fs::read_dir(&self.folder) else {
            return true;
        };
        for entry in entries {
            let Ok(entry) = entry else { return true };
            if entry.file_name().to_string_lossy().starts_with("delete-")
                // An error counts as there: this decides what is deleted.
                && entry.path().join("original").try_exists().unwrap_or(true)
            {
                return true;
            }
        }
        false
    }

    /// Delete it, unless it holds a photo.
    pub fn forget(&self) -> Result<()> {
        if self.holds_an_original() {
            tracing::info!("{} is kept: it holds a photo", self.folder.display());
            return Ok(());
        }
        std::fs::remove_dir_all(&self.folder)
            .with_context(|| format!("{} couldn't be removed", self.folder.display()))
    }
}

const IN_USE: &str = "Another program is using what is known about these photos. \
    Close the Smriti app if it is open, then try again. Nothing was changed.";

/// Whether nobody else has the index open. Leaves it as one whole file.
fn only_ours(root: &Path) -> Result<()> {
    let file = db_path_for(root);
    if !file.is_file() {
        return Ok(());
    }
    let check = || -> rusqlite::Result<String> {
        let conn = Connection::open(&file)?;
        conn.busy_timeout(Duration::from_secs(2))?;
        // Only the last one connected can leave the write-ahead log.
        conn.query_row("PRAGMA journal_mode = DELETE", [], |r| r.get(0))
    };
    match check() {
        Ok(mode) if mode.eq_ignore_ascii_case("wal") => bail!(IN_USE),
        Ok(_) => Ok(()),
        Err(rusqlite::Error::SqliteFailure(e, _))
            if matches!(
                e.code,
                rusqlite::ErrorCode::DatabaseBusy | rusqlite::ErrorCode::DatabaseLocked
            ) =>
        {
            bail!(IN_USE)
        }
        Err(e) => Err(e).context("What is known about these photos couldn't be read"),
    }
}

/// Windows holds on to a file for a moment after it was closed, and a virus
/// scanner a little longer.
fn rename(from: &Path, to: &Path) -> Result<()> {
    let mut tries = 0;
    loop {
        match std::fs::rename(from, to) {
            Ok(()) => return Ok(()),
            Err(_) if tries < 8 => {
                tries += 1;
                std::thread::sleep(Duration::from_millis(250));
            }
            Err(e) => {
                tracing::warn!("{} to {}: {e}", from.display(), to.display());
                bail!(IN_USE)
            }
        }
    }
}

/// `.photovault`, with everything known about the photos.
fn index_of(root: &Path) -> PathBuf {
    db_path_for(root).with_file_name("")
}

fn free_name(root: &Path) -> PathBuf {
    let now = chrono::Local::now().format(KEPT_AT);
    let plain = root.join(format!("{KEPT}{now}"));
    if !plain.exists() {
        return plain;
    }
    (2..)
        .map(|n| root.join(format!("{KEPT}{now}-{n}")))
        .find(|p| !p.exists())
        .expect("a free name")
}

/// Put the index aside whole. The library must be closed. The next open
/// makes an empty one.
pub(crate) fn put_aside(root: &Path) -> Result<()> {
    only_ours(root)?;
    rename(&index_of(root), &free_name(root))
}

/// Bring back the index put aside last, and put the one in use aside.
pub(crate) fn change_places(root: &Path) -> Result<()> {
    let Some(old) = kept(root).into_iter().next() else {
        bail!("There is nothing to go back to");
    };
    let index = index_of(root);
    only_ours(root)?;
    let aside = free_name(root);
    rename(&index, &aside)?;
    rename(&old.folder, &index).inspect_err(|_| {
        if let Err(e) = std::fs::rename(&aside, &index) {
            tracing::error!("{} couldn't be put back: {e}", aside.display());
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_kept_index_with_a_photo_in_it_is_never_removed() {
        let root = tempfile::tempdir().unwrap();
        for name in ["2026-12-01-080000", "2026-12-28-093000"] {
            std::fs::create_dir(root.path().join(format!("{KEPT}{name}"))).unwrap();
        }
        let old = kept(root.path());
        assert_eq!(old.len(), 2);
        assert_eq!(
            old[0].at.unwrap().to_string(),
            "2026-12-28 09:30:00",
            "newest first"
        );
        let staged = old[1].folder.join("delete-x1");
        std::fs::create_dir(&staged).unwrap();
        std::fs::write(staged.join("original"), "a photo").unwrap();
        old[0].forget().unwrap();
        old[1].forget().unwrap();
        assert!(!old[0].folder.exists());
        assert!(staged.join("original").is_file());
    }

    #[cfg(unix)]
    #[test]
    fn a_link_is_not_a_kept_index() {
        let root = tempfile::tempdir().unwrap();
        let elsewhere = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink(
            elsewhere.path(),
            root.path().join(format!("{KEPT}2026-12-28-093000")),
        )
        .unwrap();
        assert!(kept(root.path()).is_empty());
    }
}
