//! The caption model on this computer: llama.cpp's server, started for a
//! job and ended with it, listening to this program only.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

use anyhow::{bail, Context, Result};
use base64::Engine;
use serde_json::{json, Value};

use super::files::{self, EYES, SERVER, WEIGHTS};
use crate::jobs::Handle;
use crate::paths::Paths;

#[cfg(windows)]
const PROGRAM: &str = "llama-server.exe";
#[cfg(not(windows))]
const PROGRAM: &str = "llama-server";

/// The server, from the build itself or downloaded.
fn program(paths: &Paths) -> Option<PathBuf> {
    let beside = std::env::current_exe().ok()?.parent()?.join("assistant");
    [beside, paths.ai().join("assistant")]
        .into_iter()
        .map(|dir| dir.join(PROGRAM))
        .find(|p| p.is_file())
}

pub fn ready(paths: &Paths) -> bool {
    missing(paths) == 0
}

pub fn missing(paths: &Paths) -> u64 {
    let server = if program(paths).is_some() {
        0
    } else {
        SERVER.bytes
    };
    let models = [&WEIGHTS, &EYES]
        .into_iter()
        .filter(|f| !paths.ai().join(f.name).is_file())
        .map(|f| f.bytes)
        .sum::<u64>();
    server + models
}

pub async fn install(paths: &Paths, job: &Handle) -> Result<()> {
    if program(paths).is_none() {
        files::unpack(&SERVER, &paths.ai(), job).await?;
    }
    files::get(&EYES, &paths.ai(), job).await?;
    files::get(&WEIGHTS, &paths.ai(), job).await?;
    Ok(())
}

pub struct Local {
    client: reqwest::Client,
    url: String,
    key: String,
    /// Killed when dropped.
    _server: Option<tokio::process::Child>,
}

impl Local {
    /// Start the server and wait until the model is loaded.
    pub async fn start(paths: &Paths, job: &Handle) -> Result<Self> {
        let program = program(paths).context("The caption model isn't installed")?;
        job.step("Waking the model on this computer", 0, 0);
        // The port is free now and taken a moment later; if something gets in
        // between, the server says so by ending.
        let port = std::net::TcpListener::bind("127.0.0.1:0")?
            .local_addr()?
            .port();
        let key = crate::app::new_key();
        let threads = std::thread::available_parallelism().map_or(4, |n| (n.get() / 2).clamp(2, 8));
        let dir = program.parent().unwrap_or(Path::new(".")).to_path_buf();
        let mut command = tokio::process::Command::new(&program);
        command
            .arg("--model")
            .arg(paths.ai().join(WEIGHTS.name))
            .arg("--mmproj")
            .arg(paths.ai().join(EYES.name))
            .args(["--host", "127.0.0.1", "--port", &port.to_string()])
            .args([
                "--ctx-size",
                "4096",
                "--parallel",
                "1",
                "--threads",
                &threads.to_string(),
            ])
            // Enough to see what's going on; more only takes longer.
            .args(["--image-max-tokens", "640"])
            .args([
                "--jinja",
                "--reasoning-budget",
                "0",
                "--no-webui",
                "--offline",
            ])
            .env("LLAMA_API_KEY", &key)
            .current_dir(&dir)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(
                std::fs::File::create(paths.data.join("model.log"))
                    .map_or(Stdio::null(), Stdio::from),
            )
            .kill_on_drop(true);
        #[cfg(target_os = "linux")]
        command.env("LD_LIBRARY_PATH", &dir);
        #[cfg(windows)]
        command.creation_flags(0x0800_0000); // no console window
        let mut server = command.spawn().context("The caption model didn't start")?;
        #[cfg(windows)]
        end_with_us(&server);

        let client = reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(300))
            .build()?;
        let url = format!("http://127.0.0.1:{port}");
        let began = Instant::now();
        loop {
            job.check()?;
            if let Some(status) = server.try_wait()? {
                bail!("The caption model stopped while starting ({status}). WayleafData/model.log says why");
            }
            let up = client.get(format!("{url}/health")).send().await;
            if up.is_ok_and(|r| r.status().is_success()) {
                break;
            }
            // From a slow drive, 1.5 GB can take minutes.
            if began.elapsed() > Duration::from_secs(300) {
                bail!("The caption model took too long to start");
            }
            tokio::time::sleep(Duration::from_millis(300)).await;
        }
        Ok(Self {
            client,
            url,
            key,
            _server: Some(server),
        })
    }

    /// A server that is already there, for tests.
    pub fn at(url: &str, key: &str) -> Self {
        Self {
            client: reqwest::Client::builder()
                .no_proxy()
                .build()
                .unwrap_or_default(),
            url: url.to_string(),
            key: key.to_string(),
            _server: None,
        }
    }

    /// Ask for one text, in answer to words and maybe a picture (JPEG).
    pub async fn ask(
        &self,
        rules: &str,
        words: &str,
        picture: Option<&[u8]>,
        most: u32,
    ) -> Result<String> {
        let mut content = Vec::new();
        if let Some(jpeg) = picture {
            let data = base64::engine::general_purpose::STANDARD.encode(jpeg);
            content.push(json!({ "type": "image_url", "image_url": { "url": format!("data:image/jpeg;base64,{data}") } }));
        }
        content.push(json!({ "type": "text", "text": words }));
        let body = json!({
            "messages": [
                { "role": "system", "content": rules },
                { "role": "user", "content": content },
            ],
            "max_tokens": most,
            "temperature": 0.3,
            "response_format": { "type": "json_schema", "json_schema": { "name": "text", "schema": {
                "type": "object",
                "properties": { "text": { "type": "string" } },
                "required": ["text"],
                "additionalProperties": false,
            }}},
        });
        let response = self
            .client
            .post(format!("{}/v1/chat/completions", self.url))
            .bearer_auth(&self.key)
            .json(&body)
            .send()
            .await
            .context("The caption model stopped. WayleafData/model.log may say why")?;
        let status = response.status();
        let answer: Value = response
            .json()
            .await
            .context("The caption model gave no answer")?;
        if !status.is_success() {
            bail!(
                "The caption model couldn't do that: {}",
                answer["error"]["message"]
                    .as_str()
                    .unwrap_or("no reason given")
            );
        }
        let text = answer["choices"][0]["message"]["content"]
            .as_str()
            .unwrap_or("");
        // Cut off at the limit, the JSON isn't whole: better no text than half.
        Ok(serde_json::from_str::<Value>(text)
            .ok()
            .and_then(|v| v["text"].as_str().map(str::to_string))
            .unwrap_or_default())
    }
}

/// Tie the server to this program, so that it ends even after a crash.
#[cfg(windows)]
fn end_with_us(server: &tokio::process::Child) {
    use std::sync::OnceLock;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
        SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };
    // Closed by Windows when this program ends, however it ends.
    static JOB: OnceLock<Option<usize>> = OnceLock::new();
    let job = JOB.get_or_init(|| unsafe {
        let job = CreateJobObjectW(None, windows::core::PCWSTR::null()).ok()?;
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            &limits as *const _ as *const std::ffi::c_void,
            std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        )
        .ok()?;
        Some(job.0 as usize)
    });
    if let (Some(job), Some(process)) = (job, server.raw_handle()) {
        if let Err(e) = unsafe { AssignProcessToJobObject(HANDLE(*job as *mut _), HANDLE(process)) }
        {
            tracing::warn!("the caption model isn't tied to Wayleaf: {e}");
        }
    }
}
