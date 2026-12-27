//! Putting a finished site on Vercel, with the person's own token.
//!
//! Only the files of one site folder are ever sent. A trip gets a project of
//! its own; one the person already has under that name is left alone.

use std::path::Path;
use std::time::Duration;

use anyhow::{anyhow, bail, Context, Result};
use futures::{FutureExt, StreamExt};
use reqwest::{Client, Method, StatusCode};
use serde_json::{json, Value};
use sha1::{Digest, Sha1};

use crate::jobs::Handle;

pub const API: &str = "https://api.vercel.com";

pub struct Vercel {
    api: String,
    token: String,
    team: String,
    http: Client,
}

struct File {
    name: String,
    sha: String,
    bytes: Vec<u8>,
}

/// Where a site went.
#[derive(Debug, Clone, PartialEq)]
pub struct Placed {
    pub project: String,
    pub url: String,
}

/// What Vercel said, in words for the person.
#[derive(Debug)]
struct Refused {
    status: StatusCode,
    code: String,
    body: Value,
}

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self.status.as_u16() {
            401 | 403 => write!(
                f,
                "Vercel didn't accept the token. Make a new one and add it in Settings."
            ),
            402 => write!(f, "Vercel's free plan is used up for now. Try again later."),
            429 => write!(
                f,
                "Vercel asks to wait before publishing again. Try in an hour."
            ),
            500.. => write!(f, "Vercel has a problem right now. Try again later."),
            _ => write!(
                f,
                "Vercel said: {}",
                self.body["error"]["message"].as_str().unwrap_or("no")
            ),
        }
    }
}

impl std::error::Error for Refused {}

fn refused(e: &anyhow::Error) -> Option<&Refused> {
    e.downcast_ref()
}

fn read(dir: &Path) -> Result<Vec<File>> {
    let mut out = Vec::new();
    for entry in walkdir::WalkDir::new(dir) {
        let entry = entry?;
        if !entry.file_type().is_file() {
            continue;
        }
        let name = entry
            .path()
            .strip_prefix(dir)?
            .components()
            .map(|c| c.as_os_str().to_string_lossy())
            .collect::<Vec<_>>()
            .join("/");
        // Half-written leftovers, never part of a site.
        if name.ends_with(".part") || name.ends_with(".tmp") {
            continue;
        }
        let bytes = std::fs::read(entry.path())?;
        let sha = Sha1::digest(&bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        out.push(File { name, sha, bytes });
    }
    if !out.iter().any(|f| f.name == "index.html") {
        bail!("The site isn't made yet");
    }
    Ok(out)
}

impl Vercel {
    pub fn new(api: &str, token: &str, team: &str) -> Result<Self> {
        Ok(Self {
            api: api.trim_end_matches('/').to_string(),
            token: token.to_string(),
            team: team.trim().to_string(),
            http: Client::builder()
                .connect_timeout(Duration::from_secs(15))
                .timeout(Duration::from_secs(180))
                .build()?,
        })
    }

    fn ask(&self, method: Method, path: &str) -> reqwest::RequestBuilder {
        let request = self
            .http
            .request(method, format!("{}{path}", self.api))
            .bearer_auth(&self.token);
        // A team is given by its id or by its name in addresses.
        match self.team.as_str() {
            "" => request,
            id if id.starts_with("team_") => request.query(&[("teamId", id)]),
            slug => request.query(&[("slug", slug)]),
        }
    }

    async fn answer(request: reqwest::RequestBuilder) -> Result<Value> {
        let response = request
            .send()
            .await
            .map_err(|e| anyhow!(e.without_url()))
            .context("Vercel can't be reached. Is this computer online?")?;
        let status = response.status();
        let body: Value = response.json().await.unwrap_or_default();
        if status.is_success() {
            return Ok(body);
        }
        let code = body["error"]["code"].as_str().unwrap_or("").to_string();
        tracing::warn!("Vercel: {status} {code}");
        Err(Refused { status, code, body }.into())
    }

    /// Whether the project from last time is still there.
    async fn has(&self, project: &str) -> Result<bool> {
        match Self::answer(self.ask(Method::GET, &format!("/v9/projects/{project}"))).await {
            Ok(_) => Ok(true),
            Err(e) if refused(&e).is_some_and(|r| r.status == StatusCode::NOT_FOUND) => Ok(false),
            Err(e) => Err(e),
        }
    }

    /// A new project under a free name.
    async fn create(&self, name: &str) -> Result<String> {
        for n in 1..=20 {
            let name = if n == 1 {
                name.to_string()
            } else {
                format!("{name}-{n}")
            };
            let made = Self::answer(self.ask(Method::POST, "/v11/projects").json(&json!({
                "name": name,
                "framework": null,
                // The site's own address is open to anyone who has it. The
                // address of each single upload is not.
                "ssoProtection": { "deploymentType": "prod_deployment_urls_and_all_previews" },
            })))
            .await;
            match made {
                Ok(made) => {
                    let id = made["id"]
                        .as_str()
                        .context("Vercel's answer made no sense")?;
                    return Ok(id.to_string());
                }
                Err(e) if refused(&e).is_some_and(|r| r.status == StatusCode::CONFLICT) => continue,
                Err(e) => return Err(e),
            }
        }
        bail!("Every name like {name} is taken on Vercel. Change the trip's title.")
    }

    async fn send(&self, file: &File, job: &Handle) -> Result<()> {
        let mut tries = 0;
        loop {
            job.check()?;
            let sent = Self::answer(
                self.ask(Method::POST, "/v2/files")
                    .header("x-vercel-digest", &file.sha)
                    .header("content-type", "application/octet-stream")
                    .body(file.bytes.clone()),
            )
            .await;
            match sent {
                Ok(_) => return Ok(()),
                // A dropped line or a busy moment; not a wrong token.
                Err(e) if tries < 3 && refused(&e).is_none_or(|r| r.status.is_server_error()) => {
                    tries += 1;
                    tokio::time::sleep(Duration::from_millis(400 << tries)).await;
                }
                Err(e) => return Err(e),
            }
        }
    }

    async fn upload(&self, files: &[&File], job: &Handle) -> Result<()> {
        let total = files.len() as u64;
        let mut work = Vec::new();
        for file in files {
            work.push(self.send(file, job).boxed());
        }
        let mut sending = futures::stream::iter(work).buffer_unordered(6);
        let mut done = 0;
        while let Some(sent) = sending.next().await {
            sent?;
            done += 1;
            job.step("Sending the site to Vercel", done, total);
        }
        Ok(())
    }

    /// Put a site folder online, in the project it had or a new one.
    pub async fn publish(
        &self,
        dir: &Path,
        name: &str,
        project: Option<&str>,
        job: &Handle,
    ) -> Result<Placed> {
        job.step("Getting ready", 0, 0);
        let folder = dir.to_path_buf();
        let files = tokio::task::spawn_blocking(move || read(&folder)).await??;
        let project = match project {
            Some(id) if self.has(id).await? => id.to_string(),
            _ => self.create(name).await?,
        };
        let list: Vec<Value> = files
            .iter()
            .map(|f| json!({ "file": f.name, "sha": f.sha, "size": f.bytes.len() }))
            .collect();
        let deploy = || {
            Self::answer(
                self.ask(Method::POST, "/v13/deployments")
                    .query(&[("skipAutoDetectionConfirmation", "1")])
                    .json(&json!({
                        "name": name,
                        "project": project,
                        "target": "production",
                        "files": list,
                        "projectSettings": {
                            "framework": null,
                            "buildCommand": null,
                            "installCommand": null,
                            "outputDirectory": null,
                        },
                    })),
            )
        };
        // Vercel says which files it doesn't have from an earlier time.
        let made = match deploy().await {
            Ok(made) => made,
            Err(e) if refused(&e).is_some_and(|r| r.code == "missing_files") => {
                let missing: Vec<String> = refused(&e)
                    .and_then(|r| serde_json::from_value(r.body["error"]["missing"].clone()).ok())
                    .unwrap_or_default();
                let mut seen = std::collections::HashSet::new();
                let send: Vec<&File> = files
                    .iter()
                    .filter(|f| missing.is_empty() || missing.contains(&f.sha))
                    .filter(|f| seen.insert(&f.sha))
                    .collect();
                self.upload(&send, job).await?;
                job.check()?;
                deploy().await?
            }
            Err(e) => return Err(e),
        };

        let id = made["id"]
            .as_str()
            .context("Vercel's answer made no sense")?
            .to_string();
        job.step("Waiting for Vercel", 0, 0);
        let mut now = made;
        for n in 0..150u64 {
            match now["readyState"].as_str().unwrap_or("") {
                "READY" => {
                    if let Some(host) = address(&now) {
                        return Ok(Placed {
                            project,
                            url: format!("https://{host}"),
                        });
                    }
                }
                "ERROR" | "CANCELED" | "BLOCKED" => bail!(
                    "Vercel couldn't put the site up: {}",
                    now["errorMessage"].as_str().unwrap_or("it gave no reason")
                ),
                _ => {}
            }
            job.check()?;
            tokio::time::sleep(Duration::from_millis(if n < 5 { 400 } else { 2000 })).await;
            now = Self::answer(self.ask(Method::GET, &format!("/v13/deployments/{id}"))).await?;
        }
        bail!("Vercel is taking very long. Look at vercel.com whether the site is there.")
    }

    /// Take a site off the web, project and all.
    pub async fn remove(&self, project: &str) -> Result<()> {
        match Self::answer(self.ask(Method::DELETE, &format!("/v9/projects/{project}"))).await {
            Ok(_) => Ok(()),
            Err(e) if refused(&e).is_some_and(|r| r.status == StatusCode::NOT_FOUND) => Ok(()),
            Err(e) => Err(e),
        }
    }

    /// Whether someone without an account sees the site. `None` when that
    /// can't be told from here.
    pub async fn is_open(&self, url: &str) -> Option<bool> {
        if self.api != API {
            return None;
        }
        // No token along: this is a stranger's visit.
        let answer = self
            .http
            .get(url)
            .timeout(Duration::from_secs(20))
            .send()
            .await
            .ok()?;
        let here = answer.url().host_str().is_some_and(|h| url.contains(h));
        Some(answer.status().is_success() && here)
    }
}

/// The address that stays: the person's own domain, else the shortest.
fn address(deployment: &Value) -> Option<String> {
    let all: Vec<&str> = deployment["alias"]
        .as_array()?
        .iter()
        .filter_map(Value::as_str)
        .collect();
    all.iter()
        .min_by_key(|a| (a.ends_with(".vercel.app"), a.len()))
        .map(|a| a.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_address_that_stays() {
        let d = json!({ "alias": ["crete-git-main-x.vercel.app", "crete.vercel.app"] });
        assert_eq!(address(&d).unwrap(), "crete.vercel.app");
        let d = json!({ "alias": ["crete.vercel.app", "trips.example.com"] });
        assert_eq!(address(&d).unwrap(), "trips.example.com");
        assert_eq!(address(&json!({ "alias": [] })), None);
    }
}
