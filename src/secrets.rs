//! Keys and tokens. They live in the computer's own store (Windows
//! Credential Manager, the macOS keychain, Secret Service), never in a file:
//! the drive with the photos gets lent, lost and plugged into other
//! computers.

use std::collections::HashMap;
use std::sync::Mutex;

use anyhow::{anyhow, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Secret {
    Claude,
    Vercel,
}

impl Secret {
    fn name(self) -> &'static str {
        match self {
            Self::Claude => "claude-key",
            Self::Vercel => "vercel-token",
        }
    }
}

/// Where a secret ended up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kept {
    /// In the computer's store.
    Stored,
    /// Only until Wayleaf closes: this computer has no store.
    ForNow,
}

pub struct Secrets {
    /// `None` keeps everything in memory, for tests.
    service: Option<&'static str>,
    now: Mutex<HashMap<Secret, String>>,
}

impl Secrets {
    pub fn new() -> Self {
        Self {
            service: Some("app.wayleaf"),
            now: Mutex::default(),
        }
    }

    pub fn in_memory() -> Self {
        Self {
            service: None,
            now: Mutex::default(),
        }
    }

    fn entry(&self, secret: Secret) -> Option<keyring::Entry> {
        keyring::Entry::new(self.service?, secret.name()).ok()
    }

    fn now(&self) -> std::sync::MutexGuard<'_, HashMap<Secret, String>> {
        self.now.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn get(&self, secret: Secret) -> Option<String> {
        if let Some(value) = self.now().get(&secret) {
            return Some(value.clone());
        }
        let value = self.entry(secret)?.get_password().ok()?;
        self.now().insert(secret, value.clone());
        Some(value)
    }

    pub fn set(&self, secret: Secret, value: &str) -> Result<Kept> {
        let value = value.trim();
        if value.is_empty()
            || value.len() > 1000
            || value.chars().any(|c| c.is_whitespace() || c.is_control())
        {
            return Err(anyhow!(
                "That doesn't look like a key. Copy it again, without spaces"
            ));
        }
        self.now().insert(secret, value.to_string());
        match self.entry(secret).map(|e| e.set_password(value)) {
            Some(Ok(())) => Ok(Kept::Stored),
            Some(Err(e)) => {
                tracing::warn!("no key store here: {e}");
                Ok(Kept::ForNow)
            }
            None => Ok(Kept::ForNow),
        }
    }

    pub fn forget(&self, secret: Secret) -> Result<()> {
        self.now().remove(&secret);
        match self.entry(secret).map(|e| e.delete_credential()) {
            None | Some(Ok(()) | Err(keyring::Error::NoEntry)) => Ok(()),
            Some(Err(e)) => Err(anyhow!(
                "The key couldn't be removed from this computer's store: {e}"
            )),
        }
    }
}

impl Default for Secrets {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Debug for Secrets {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("Secrets")
    }
}
