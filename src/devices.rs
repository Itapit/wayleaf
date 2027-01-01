//! The other devices that may look at the photos: the list of them, the code
//! that puts one on it, and the server they reach.
//!
//! That server is apart from the app's own, on a port of its own, and only
//! there while the person turned it on. So what a request may do depends on
//! the door it came through, never on what it says about itself. What is
//! behind this door is in `viewing.rs`.

use std::net::{Ipv4Addr, SocketAddr, UdpSocket};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::sync::{oneshot, watch};
use tokio::task::JoinHandle;

use crate::app::{new_key, App};
use crate::jobs::Event;
use crate::paths::{write_atomic, Paths};

/// Beside the app's own, which is 9295.
const PORT: u16 = 9296;
/// A code is there to be typed now, not to be found later.
const CODE_LASTS: Duration = Duration::from_secs(10 * 60);
/// Wrong codes before the person has to ask for a new one. With a million
/// codes, someone on the Wi-Fi who guesses gets nowhere.
const TRIES: u32 = 10;

/// A device that typed the code.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Device {
    pub id: u32,
    pub name: String,
    pub added: NaiveDate,
    /// Of its key, which only the device has.
    hash: String,
}

/// As the Settings page shows it.
#[derive(Debug, Serialize)]
pub struct Shown {
    id: u32,
    name: String,
    added: NaiveDate,
}

struct Code {
    digits: String,
    until: Instant,
    tries: u32,
}

struct Door {
    port: u16,
    close: oneshot::Sender<()>,
    closed: JoinHandle<()>,
}

pub struct Devices {
    file: PathBuf,
    list: Mutex<Vec<Device>>,
    code: Mutex<Option<Code>>,
    door: tokio::sync::Mutex<Option<Door>>,
    /// The port of the open door, or nothing.
    port: watch::Sender<Option<u16>>,
    /// Told when a device may have lost its place.
    changed: watch::Sender<()>,
}

/// Why a code didn't work.
#[derive(Debug, PartialEq)]
pub enum Refused {
    Wrong,
    /// There is none, it is too old, or there were too many wrong ones.
    NoCode,
}

fn hash(key: &str) -> String {
    format!("{:x}", Sha256::digest(key))
}

impl Devices {
    pub fn load(paths: &Paths) -> Self {
        let file = paths.data.join("devices.json");
        let list = match std::fs::read(&file) {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|e| {
                // They type a code again.
                tracing::warn!("the list of devices could not be read: {e}");
                Vec::new()
            }),
            Err(_) => Vec::new(),
        };
        Self {
            file,
            list: Mutex::new(list),
            code: Mutex::default(),
            door: tokio::sync::Mutex::default(),
            port: watch::Sender::new(None),
            changed: watch::Sender::new(()),
        }
    }

    pub fn shown(&self) -> Vec<Shown> {
        let list = self.list.lock().unwrap_or_else(|e| e.into_inner());
        list.iter()
            .map(|d| Shown {
                id: d.id,
                name: d.name.clone(),
                added: d.added,
            })
            .collect()
    }

    /// Where other devices reach this computer now.
    pub fn port(&self) -> Option<u16> {
        *self.port.borrow()
    }

    /// A new code, in place of any before it.
    pub fn new_code(&self) -> String {
        let digits = format!("{:06}", rand::random_range(0..1_000_000));
        *self.code.lock().unwrap_or_else(|e| e.into_inner()) = Some(Code {
            digits: digits.clone(),
            until: Instant::now() + CODE_LASTS,
            tries: 0,
        });
        digits
    }

    /// The code that works now, if there is one.
    pub fn code(&self) -> Option<String> {
        let code = self.code.lock().unwrap_or_else(|e| e.into_inner());
        let now = code.as_ref().filter(|c| Instant::now() < c.until)?;
        Some(now.digits.clone())
    }

    pub fn forget_code(&self) {
        *self.code.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }

    /// Put a device on the list, for the right code: its key. A code is for
    /// one device.
    pub fn add(&self, digits: &str, name: &str) -> Result<Result<String, Refused>> {
        let mut code = self.code.lock().unwrap_or_else(|e| e.into_inner());
        let Some(now) = code.as_mut().filter(|c| Instant::now() < c.until) else {
            *code = None;
            return Ok(Err(Refused::NoCode));
        };
        if now.digits != digits {
            now.tries += 1;
            if now.tries < TRIES {
                return Ok(Err(Refused::Wrong));
            }
            *code = None;
            return Ok(Err(Refused::NoCode));
        }
        let key = new_key();
        self.change(|list| {
            list.push(Device {
                id: list.iter().map(|d| d.id).max().unwrap_or(0) + 1,
                name: name.into(),
                added: chrono::Local::now().date_naive(),
                hash: hash(&key),
            })
        })?;
        *code = None;
        Ok(Ok(key))
    }

    pub fn remove(&self, id: u32) -> Result<()> {
        self.change(|list| list.retain(|d| d.id != id))?;
        self.changed.send_replace(());
        Ok(())
    }

    /// Kept first, so what the list says is also true after a restart.
    fn change(&self, change: impl FnOnce(&mut Vec<Device>)) -> Result<()> {
        let mut list = self.list.lock().unwrap_or_else(|e| e.into_inner());
        let mut next = list.clone();
        change(&mut next);
        write_atomic(&self.file, &serde_json::to_vec_pretty(&next)?)
            .context("The list of devices couldn't be saved")?;
        *list = next;
        Ok(())
    }

    /// Whether a device with this key may look now.
    pub fn may_look(&self, key: &str) -> bool {
        let hash = hash(key);
        let list = self.list.lock().unwrap_or_else(|e| e.into_inner());
        self.port().is_some() && list.iter().any(|d| d.hash == hash)
    }
}

/// Ends when the device with this key may no longer look: what it is being
/// sent then stops halfway.
pub async fn shut_out(app: App, key: String) {
    let mut port = app.devices.port.subscribe();
    let mut changed = app.devices.changed.subscribe();
    while app.devices.may_look(&key) {
        let _ = tokio::select! {
            it = port.changed() => it,
            it = changed.changed() => it,
        };
    }
}

impl App {
    /// Let other devices in, or close the door. Kept for the next start.
    pub async fn share(&self, on: bool) -> Result<()> {
        if on {
            self.open_door().await?;
        }
        let kept = self.change_settings(|s| s.share = on);
        // Closed also when that couldn't be written down.
        if !on {
            self.close_door().await;
        }
        kept.map(|_| ())
    }

    pub async fn open_door(&self) -> Result<()> {
        let mut door = self.devices.door.lock().await;
        if door.is_some() {
            return Ok(());
        }
        let listener = listen()
            .await
            .context("Other devices can't reach this computer")?;
        let port = listener.local_addr()?.port();
        let (close, asked) = oneshot::channel::<()>();
        let pages = crate::viewing::router(self.clone())
            .into_make_service_with_connect_info::<SocketAddr>();
        let closed = tokio::spawn(async move {
            let serving = axum::serve(listener, pages).with_graceful_shutdown(async {
                let _ = asked.await;
            });
            if let Err(e) = serving.await {
                tracing::warn!("the server for other devices ended: {e}");
            }
        });
        self.devices.port.send_replace(Some(port));
        *door = Some(Door {
            port,
            close,
            closed,
        });
        Ok(())
    }

    async fn close_door(&self) {
        let mut door = self.devices.door.lock().await;
        self.devices.forget_code();
        // Nobody may look from here on, whatever is still open.
        self.devices.port.send_replace(None);
        if let Some(Door {
            port,
            close,
            closed,
        }) = door.take()
        {
            let _ = close.send(());
            let end = closed.abort_handle();
            if tokio::time::timeout(Duration::from_secs(2), closed)
                .await
                .is_err()
            {
                end.abort();
            }
            tracing::info!("other devices can't reach port {port} any more");
        }
    }

    /// Put a device on the list and tell the Settings page.
    pub fn add_device(&self, digits: &str, name: &str) -> Result<Result<String, Refused>> {
        let added = self.devices.add(digits, name)?;
        self.jobs.send(Event::Devices);
        Ok(added)
    }
}

/// On every network this computer is on. The same port each time, or the
/// address people kept would stop working; it may just have been closed.
async fn listen() -> std::io::Result<tokio::net::TcpListener> {
    let at = |port| SocketAddr::from((Ipv4Addr::UNSPECIFIED, port));
    for _ in 0..5 {
        if let Ok(listener) = tokio::net::TcpListener::bind(at(PORT)).await {
            return Ok(listener);
        }
        tokio::time::sleep(Duration::from_millis(150)).await;
    }
    tokio::net::TcpListener::bind(at(0)).await
}

/// Inside a home: never an address on the internet.
pub fn at_home(ip: Ipv4Addr) -> bool {
    ip.is_private() || ip.is_loopback() || ip.is_link_local()
}

/// This computer's own addresses at home, the likeliest first. There are
/// several with both a cable and Wi-Fi, or with virtual machines.
pub fn addresses() -> Vec<Ipv4Addr> {
    let mut all: Vec<Ipv4Addr> = sysinfo::Networks::new_with_refreshed_list()
        .values()
        .flat_map(|network| network.ip_networks())
        .filter_map(|ip| match ip.addr {
            std::net::IpAddr::V4(ip) => Some(ip),
            std::net::IpAddr::V6(_) => None,
        })
        .filter(|ip| ip.is_private())
        .collect();
    all.sort();
    all.dedup();
    // The one used to get out. This sends nothing: it only picks a way.
    let out = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))
        .and_then(|s| s.connect((Ipv4Addr::new(192, 0, 2, 1), 9)).map(|()| s))
        .and_then(|s| s.local_addr());
    if let Ok(SocketAddr::V4(out)) = out {
        all.sort_by_key(|ip| ip != out.ip());
    }
    all
}

/// What to call a device, by what its browser says it is.
pub fn called(browser: &str) -> &'static str {
    let has = |word: &str| browser.contains(word);
    if has("iPhone") {
        "iPhone"
    } else if has("iPad") {
        "iPad"
    } else if has("TV") || has("Tizen") || has("Web0S") {
        "TV"
    } else if has("Android") && has("Mobile") {
        "Android phone"
    } else if has("Android") {
        "Android tablet"
    } else if has("Windows") {
        "Windows computer"
    } else if has("CrOS") {
        "Chromebook"
    } else if has("Macintosh") {
        "Mac"
    } else if has("Linux") {
        "Linux computer"
    } else {
        "Another device"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn devices() -> (Devices, tempfile::TempDir) {
        let home = tempfile::tempdir().unwrap();
        let paths = Paths::under(home.path());
        paths.create().unwrap();
        (Devices::load(&paths), home)
    }

    #[test]
    fn a_code_is_for_one_device_and_a_few_tries() {
        let (devices, _home) = devices();
        assert_eq!(devices.add("123456", "TV").unwrap(), Err(Refused::NoCode));
        let code = devices.new_code();
        let wrong = if code == "000000" { "000001" } else { "000000" };
        assert_eq!(devices.add(wrong, "TV").unwrap(), Err(Refused::Wrong));
        assert!(devices.add(&code, "TV").unwrap().is_ok());
        assert_eq!(devices.add(&code, "TV").unwrap(), Err(Refused::NoCode));

        let code = devices.new_code();
        let wrong = if code == "000000" { "000001" } else { "000000" };
        for _ in 0..TRIES {
            assert!(devices.add(wrong, "TV").unwrap().is_err());
        }
        assert_eq!(devices.add(&code, "TV").unwrap(), Err(Refused::NoCode));
        assert_eq!(devices.shown().len(), 1);
    }

    #[test]
    fn an_old_code_is_over() {
        let (devices, _home) = devices();
        let code = devices.new_code();
        devices.code.lock().unwrap().as_mut().unwrap().until = Instant::now();
        assert_eq!(devices.add(&code, "TV").unwrap(), Err(Refused::NoCode));
    }

    #[test]
    fn devices_are_remembered_without_their_keys() {
        let (devices, home) = devices();
        let code = devices.new_code();
        let key = devices.add(&code, "iPhone").unwrap().unwrap();
        let file = std::fs::read_to_string(&devices.file).unwrap();
        assert!(!file.contains(&key));

        let later = Devices::load(&Paths::under(home.path()));
        assert!(!later.may_look(&key), "the door is closed");
        later.port.send_replace(Some(1));
        assert!(later.may_look(&key));
        assert!(!later.may_look("another"));
        later.remove(1).unwrap();
        assert!(!later.may_look(&key));
    }

    #[test]
    fn devices_have_plain_names() {
        for (browser, name) in [
            ("Mozilla/5.0 (Linux; Android 16; Pixel 9) AppleWebKit/537.36 Chrome/143.0 Mobile Safari/537.36", "Android phone"),
            ("Mozilla/5.0 (Windows NT 10.0; Win64; x64) Chrome/143.0", "Windows computer"),
            ("Mozilla/5.0 (iPhone; CPU iPhone OS 19_0 like Mac OS X) Mobile/15E148", "iPhone"),
            ("Mozilla/5.0 (SMART-TV; Linux; Tizen 8.0)", "TV"),
            ("", "Another device"),
        ] {
            assert_eq!(called(browser), name);
        }
    }
}
