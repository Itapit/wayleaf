//! The graphics card: whether this computer has one that helps, and
//! llama.cpp's server that uses it. The processor does the work whenever
//! anything about the card is in doubt.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use serde::Serialize;

use super::files::{self, CARD_SERVER};
use super::local::PROGRAM;
use crate::jobs::Handle;
use crate::paths::Paths;

/// The least memory a card must have, a little under 6 GB. With less, most of
/// a model stays with the processor and little is won.
const LEAST: u64 = 5_500_000_000;

/// Set when the card failed at its work. Until Wayleaf is started again, the
/// processor does it.
static FAILED: AtomicBool = AtomicBool::new(false);

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Card {
    pub name: String,
    pub memory: u64,
    /// What llama.cpp calls it. Not known before its server is here.
    #[serde(skip)]
    pub device: Option<String>,
}

/// Put aside for this run of the app.
pub fn failed() {
    FAILED.store(true, Ordering::Relaxed);
}

/// It stopped in the middle of the work, which the processor can do again.
static STOPPED: AtomicBool = AtomicBool::new(false);

pub fn stopped() {
    failed();
    STOPPED.store(true, Ordering::Relaxed);
}

/// Whether it stopped since this was last asked.
pub fn has_stopped() -> bool {
    STOPPED.swap(false, Ordering::Relaxed)
}

pub fn has_failed() -> bool {
    FAILED.load(Ordering::Relaxed)
}

fn folder(paths: &Paths) -> PathBuf {
    paths.ai().join("assistant-card")
}

/// The server that uses the card, when it is here.
pub fn program(paths: &Paths) -> Option<PathBuf> {
    Some(folder(paths).join(PROGRAM)).filter(|p| p.is_file())
}

/// Bytes to download before this card can be used.
pub fn missing(paths: &Paths, card: Option<&Card>) -> u64 {
    match (&CARD_SERVER, card) {
        (Some(server), Some(_)) if program(paths).is_none() => server.bytes,
        _ => 0,
    }
}

pub async fn install(paths: &Paths, job: &Handle) -> Result<()> {
    let Some(server) = &CARD_SERVER else {
        return Ok(());
    };
    if program(paths).is_some() {
        return Ok(());
    }
    // Under its own name only once it is whole.
    let part = paths.ai().join("assistant-card.part");
    files::unpack(server, &part, job).await?;
    let to = folder(paths);
    if to.exists() {
        tokio::fs::remove_dir_all(&to).await?;
    }
    tokio::fs::rename(&part, &to)
        .await
        .context("What uses the graphics card couldn't be put in its place")
}

/// The card to use here, or none.
pub fn here(paths: &Paths) -> Option<Card> {
    if has_failed() {
        return None;
    }
    let card = match program(paths) {
        Some(program) => listed(&program),
        // No way to use one yet.
        None if CARD_SERVER.is_none() => None,
        None => in_the_computer(),
    };
    card.filter(|c| c.memory >= LEAST)
}

/// The card that llama.cpp can use. Asked once: it takes a moment, and a
/// computer's card doesn't change while Wayleaf runs.
fn listed(program: &Path) -> Option<Card> {
    static KNOWN: Mutex<Option<(PathBuf, Option<Card>)>> = Mutex::new(None);
    let mut known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, card)) = known.as_ref().filter(|(p, _)| p == program) {
        return card.clone();
    }
    // Processors with graphics of their own are listed too, with the
    // computer's memory as theirs. Windows tells them apart.
    let real = in_the_computer();
    let card = if cfg!(windows) && real.is_none() {
        None
    } else {
        ask(program, Duration::from_secs(20)).and_then(|said| choose(&said, real.as_ref()))
    };
    *known = Some((program.to_path_buf(), card.clone()));
    card
}

/// What `--list-devices` says. A driver that hangs is as good as none.
fn ask(program: &Path, patience: Duration) -> Option<String> {
    let mut command = std::process::Command::new(program);
    command
        .arg("--list-devices")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    if let Some(dir) = program.parent() {
        command.current_dir(dir);
        #[cfg(target_os = "linux")]
        command.env("LD_LIBRARY_PATH", dir);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000); // no console window
    }
    let mut child = command.spawn().ok()?;
    let began = Instant::now();
    while child.try_wait().ok()?.is_none() {
        if began.elapsed() > patience {
            tracing::warn!("the graphics card didn't answer");
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let out = child.wait_with_output().ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// "  Vulkan0: NVIDIA GeForce RTX 3060 (12288 MiB, 11500 MiB free)"
fn line(line: &str) -> Option<Card> {
    let (device, rest) = line.trim().split_once(": ")?;
    let (name, memory) = rest.rsplit_once(" (")?;
    let total = memory.split_once(" MiB")?.0.parse::<u64>().ok()?;
    device.starts_with("Vulkan").then(|| Card {
        name: name.to_string(),
        memory: total * 1024 * 1024,
        device: Some(device.to_string()),
    })
}

/// The one Windows knows as a real card, or else the one with the most memory.
fn choose(said: &str, real: Option<&Card>) -> Option<Card> {
    let cards: Vec<Card> = said.lines().filter_map(line).collect();
    let same = real.and_then(|r| cards.iter().find(|c| c.name == r.name));
    same.or_else(|| cards.iter().max_by_key(|c| c.memory))
        .cloned()
}

/// The card with the most memory of its own.
#[cfg(windows)]
fn in_the_computer() -> Option<Card> {
    use windows::Win32::Graphics::Dxgi::{
        CreateDXGIFactory1, IDXGIFactory1, DXGI_ADAPTER_FLAG, DXGI_ADAPTER_FLAG_SOFTWARE,
    };
    let mut best: Option<Card> = None;
    unsafe {
        let factory: IDXGIFactory1 = CreateDXGIFactory1().ok()?;
        for i in 0.. {
            let Ok(adapter) = factory.EnumAdapters1(i) else {
                break;
            };
            let Ok(about) = adapter.GetDesc1() else {
                continue;
            };
            if DXGI_ADAPTER_FLAG(about.Flags as i32) == DXGI_ADAPTER_FLAG_SOFTWARE {
                continue;
            }
            let end = about.Description.iter().position(|c| *c == 0);
            let name = &about.Description[..end.unwrap_or(about.Description.len())];
            let card = Card {
                name: String::from_utf16_lossy(name),
                memory: about.DedicatedVideoMemory as u64,
                device: None,
            };
            if best.as_ref().is_none_or(|b| card.memory > b.memory) {
                best = Some(card);
            }
        }
    }
    best.filter(|c| c.memory >= LEAST)
}

#[cfg(not(windows))]
fn in_the_computer() -> Option<Card> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAID: &str = "Available devices:
  Vulkan0: Intel(R) UHD Graphics 770 (16200 MiB, 15000 MiB free)
  Vulkan1: NVIDIA GeForce RTX 3060 (12288 MiB, 11500 MiB free)
  BLAS: MKL (0 MiB, 0 MiB free)
";

    #[test]
    fn the_real_card_is_chosen() {
        let real = Card {
            name: "NVIDIA GeForce RTX 3060".into(),
            memory: 12_000_000_000,
            device: None,
        };
        let card = choose(SAID, Some(&real)).unwrap();
        assert_eq!(card.device.as_deref(), Some("Vulkan1"));
        assert_eq!(card.memory, 12288 * 1024 * 1024);
        // A name with brackets of its own.
        let card = choose(
            "  Vulkan0: AMD Radeon RX 7600 (RADV NAVI33) (8176 MiB, 8000 MiB free)",
            None,
        );
        assert_eq!(card.unwrap().name, "AMD Radeon RX 7600 (RADV NAVI33)");
        assert_eq!(choose("Available devices:\n", Some(&real)), None);
        assert_eq!(choose("  BLAS: MKL (0 MiB, 0 MiB free)", None), None);
    }

    #[cfg(unix)]
    #[test]
    fn a_driver_that_hangs_or_breaks_is_no_card() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        for (script, answer) in [
            ("exec sleep 30", None),
            ("exit 3", None),
            ("echo hello", Some("hello\n")),
        ] {
            let program = dir.path().join("server");
            std::fs::write(&program, format!("#!/bin/sh\n{script}\n")).unwrap();
            std::fs::set_permissions(&program, PermissionsExt::from_mode(0o755)).unwrap();
            let got = ask(&program, Duration::from_millis(500));
            assert_eq!(got.as_deref(), answer);
        }
    }
}
