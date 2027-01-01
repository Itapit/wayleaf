//! The caption models on this computer: llama.cpp's server, started for a
//! job and ended with it, listening to this program only.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

use anyhow::{bail, Context, Result};
use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::card::{self, Card};
use super::files::{self, File, Kit, LARGE, MEDIUM, SERVER, SMALL};
use crate::jobs::Handle;
use crate::paths::Paths;

#[cfg(windows)]
pub(super) const PROGRAM: &str = "llama-server.exe";
#[cfg(not(windows))]
pub(super) const PROGRAM: &str = "llama-server";

/// The server, from the build itself or downloaded.
fn program(paths: &Paths) -> Option<PathBuf> {
    let beside = std::env::current_exe().ok()?.parent()?.join("assistant");
    [beside, paths.ai().join("assistant")]
        .into_iter()
        .map(|dir| dir.join(PROGRAM))
        .find(|p| p.is_file())
}

/// How big a caption model to use.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Size {
    Small,
    Medium,
    Large,
}

/// Memory a model needs beside its file, to think in.
const ROOM: u64 = 1_000_000_000;
/// Memory for Windows, a browser and Wayleaf itself.
const OTHERS: u64 = 4_000_000_000;
/// What stays free on a graphics card, for the screen. llama.cpp leaves 1 GiB
/// by itself.
const SCREEN: u64 = 1_500_000_000;

impl Size {
    pub const ALL: [Self; 3] = [Self::Small, Self::Medium, Self::Large];

    fn kit(self) -> &'static Kit {
        match self {
            Self::Small => &SMALL,
            Self::Medium => &MEDIUM,
            Self::Large => &LARGE,
        }
    }

    /// The files captions in this language need.
    fn files(self, language: &str) -> Vec<&'static File> {
        let kit = self.kit();
        let mut files = vec![&kit.eyes, &kit.pen];
        if translated(language) {
            files.push(&kit.tongue);
        }
        files
    }

    /// Memory it takes. The translator runs after the pen, not beside it.
    fn memory(self, language: &str) -> u64 {
        let kit = self.kit();
        let pen = kit.pen.bytes + kit.eyes.bytes;
        let most = if translated(language) {
            pen.max(kit.tongue.bytes)
        } else {
            pen
        };
        most + ROOM
    }
}

/// What the computer at hand has to run models with. Asked anew each time,
/// because the drive goes from one computer to another.
#[derive(Debug, Clone, Serialize)]
pub struct Computer {
    pub memory: u64,
    /// Not used by anything right now.
    pub free: u64,
    pub cores: usize,
    /// A graphics card that can help.
    pub card: Option<Card>,
}

impl Computer {
    pub fn here(paths: &Paths) -> Self {
        let mut system = sysinfo::System::new();
        system.refresh_memory();
        Self {
            memory: system.total_memory(),
            free: system.available_memory(),
            cores: sysinfo::System::physical_core_count().unwrap_or(4),
            card: card::here(paths),
        }
    }

    /// As it runs models right now: with the card only once what uses it is here.
    fn now(&self, paths: &Paths) -> Self {
        let ready = card::program(paths).is_some();
        Self {
            card: self.card.clone().filter(|_| ready),
            ..self.clone()
        }
    }

    /// What a model takes of the computer's own memory. The card holds as much
    /// as it can, and llama.cpp leaves the rest to the processor.
    fn asks(&self, size: Size, language: &str) -> u64 {
        let on_card = self
            .card
            .as_ref()
            .map_or(0, |c| c.memory.saturating_sub(SCREEN));
        size.memory(language).saturating_sub(on_card)
    }

    /// The best size this computer runs well.
    pub fn fits(&self, language: &str) -> Size {
        let holds = |size: Size| self.asks(size, language) + OTHERS <= self.memory;
        // The large one is many small experts, a few at work at a time. So it is
        // as quick as the medium one, once it fits.
        if holds(Size::Large) {
            Size::Large
        } else if holds(Size::Medium) {
            Size::Medium
        } else {
            Size::Small
        }
    }
}

/// The size to use or to download: the one chosen, or the best this computer
/// runs. One that is already here goes before a better one that isn't.
pub fn size(paths: &Paths, computer: &Computer, chosen: Option<Size>, language: &str) -> Size {
    if let Some(size) = chosen {
        return size;
    }
    let now = computer.now(paths).fits(language);
    Size::ALL
        .into_iter()
        .rev()
        .find(|s| *s <= now && ready(paths, *s, language))
        .unwrap_or_else(|| computer.fits(language))
}

/// The sizes to try for a job, best first. When other programs have taken
/// the memory, smaller ones that are here go before it.
fn to_try(paths: &Paths, computer: &Computer, chosen: Option<Size>, language: &str) -> Vec<Size> {
    let best = size(paths, computer, chosen, language);
    let mut sizes: Vec<Size> = Size::ALL
        .into_iter()
        .rev()
        .filter(|s| *s <= best && ready(paths, *s, language))
        .collect();
    // When none fits, the smallest first: slow is better than not at all.
    if !sizes
        .iter()
        .any(|s| computer.asks(*s, language) <= computer.free)
    {
        sizes.reverse();
    }
    sizes.sort_by_key(|s| computer.asks(*s, language) > computer.free);
    sizes
}

/// Start the best caption model that will run here now.
pub async fn wake(
    paths: &Paths,
    chosen: Option<Size>,
    language: &str,
    job: &Handle,
) -> Result<(Local, Size)> {
    let at = paths.clone();
    let computer = tokio::task::spawn_blocking(move || Computer::here(&at).now(&at)).await?;
    if let Some(card) = &computer.card {
        // One try: what goes wrong with a card mostly goes wrong with any model.
        if let Some(size) = to_try(paths, &computer, chosen, language).first() {
            match Local::pen(paths, *size, Some(card), job).await {
                Ok(pen) => return Ok((pen, *size)),
                Err(e) => give_up_card(&e, job)?,
            }
        }
    }
    let computer = Computer {
        card: None,
        ..computer
    };
    let mut trouble = None;
    for size in to_try(paths, &computer, chosen, language) {
        match Local::pen(paths, size, None, job).await {
            Ok(pen) => return Ok((pen, size)),
            Err(e) => {
                job.check()?;
                tracing::warn!("the {size:?} caption model didn't start: {e:#}");
                trouble.get_or_insert(e);
            }
        }
    }
    Err(trouble.unwrap_or_else(|| anyhow::anyhow!("The caption model isn't installed")))
}

/// From here on the processor does the work, unless the person stopped it.
fn give_up_card(e: &anyhow::Error, job: &Handle) -> Result<()> {
    job.check()?;
    tracing::warn!("the graphics card can't be used, so the processor goes on: {e:#}");
    card::failed();
    Ok(())
}

/// Languages captions are written in by way of English.
pub fn translated(language: &str) -> bool {
    language == "Hebrew"
}

pub fn ready(paths: &Paths, size: Size, language: &str) -> bool {
    missing(paths, size, language) == 0
}

pub fn missing(paths: &Paths, size: Size, language: &str) -> u64 {
    let server = if program(paths).is_some() {
        0
    } else {
        SERVER.bytes
    };
    let models = size
        .files(language)
        .into_iter()
        .filter(|f| !paths.ai().join(f.name).is_file())
        .map(|f| f.bytes)
        .sum::<u64>();
    server + models
}

/// Everything a computer still has to download for this size, with what uses its
/// card when it has one. None when the models are here, card or not.
pub fn to_download(paths: &Paths, computer: &Computer, size: Size, language: &str) -> u64 {
    match missing(paths, size, language) {
        0 => 0,
        models => models + card::missing(paths, computer.card.as_ref()),
    }
}

pub async fn install(
    paths: &Paths,
    computer: &Computer,
    size: Size,
    language: &str,
    job: &Handle,
) -> Result<()> {
    if computer.card.is_some() {
        card::install(paths, job).await?;
    }
    if program(paths).is_none() {
        files::unpack(&SERVER, &paths.ai(), job).await?;
    }
    for file in size.files(language) {
        files::get(file, &paths.ai(), job).await?;
    }
    Ok(())
}

/// Model files on the drive that this size doesn't use.
fn others(paths: &Paths, size: Size) -> Vec<(PathBuf, u64)> {
    let kit = size.kit();
    let ours = [kit.pen.name, kit.eyes.name, kit.tongue.name];
    let mut others = Vec::new();
    for file in std::fs::read_dir(paths.ai())
        .into_iter()
        .flatten()
        .flatten()
    {
        let name = file.file_name().to_string_lossy().into_owned();
        let model = name.strip_suffix(".part").unwrap_or(&name);
        if model.ends_with(".gguf") && !ours.contains(&model) {
            others.push((file.path(), file.metadata().map_or(0, |m| m.len())));
        }
    }
    others
}

pub fn unused(paths: &Paths, size: Size) -> u64 {
    others(paths, size).iter().map(|o| o.1).sum()
}

pub fn remove_unused(paths: &Paths, size: Size) -> Result<()> {
    for (file, _) in others(paths, size) {
        std::fs::remove_file(&file)
            .with_context(|| format!("{} couldn't be removed", file.display()))?;
    }
    Ok(())
}

pub struct Local {
    client: reqwest::Client,
    url: String,
    key: String,
    on_card: bool,
    /// Killed when dropped.
    _server: Option<tokio::process::Child>,
}

/// A photo with words about it, as the model takes them.
fn shown(words: &str, jpeg: &[u8]) -> Value {
    let data = base64::engine::general_purpose::STANDARD.encode(jpeg);
    json!([
        { "type": "image_url", "image_url": { "url": format!("data:image/jpeg;base64,{data}") } },
        { "type": "text", "text": words },
    ])
}

impl Local {
    /// The model that looks at photos.
    async fn pen(paths: &Paths, size: Size, card: Option<&Card>, job: &Handle) -> Result<Self> {
        let kit = size.kit();
        let pen = Self::start(paths, &kit.pen, Some(&kit.eyes), card, job).await?;
        if card.is_some() {
            let said = pen.say("What is the capital of France? One word.", 10, 0.0);
            sane(&said.await?, |s| s.contains("Paris"))?;
        }
        Ok(pen)
    }

    /// The model that translates.
    pub async fn tongue(paths: &Paths, size: Size, job: &Handle) -> Result<Self> {
        let weights = &size.kit().tongue;
        let at = paths.clone();
        let computer = tokio::task::spawn_blocking(move || Computer::here(&at).now(&at)).await?;
        if let Some(card) = &computer.card {
            match Self::tongue_on(paths, weights, card, job).await {
                Ok(tongue) => return Ok(tongue),
                Err(e) => give_up_card(&e, job)?,
            }
        }
        Self::start(paths, weights, None, None, job).await
    }

    async fn tongue_on(paths: &Paths, weights: &File, card: &Card, job: &Handle) -> Result<Self> {
        let tongue = Self::start(paths, weights, None, Some(card), job).await?;
        let said = tongue.translate("Good morning", "Hebrew", &[]).await?;
        sane(&said, |s| s.contains("בוקר"))?;
        Ok(tongue)
    }

    /// Start the server and wait until the model is loaded.
    async fn start(
        paths: &Paths,
        weights: &File,
        eyes: Option<&File>,
        card: Option<&Card>,
        job: &Handle,
    ) -> Result<Self> {
        let program = match card {
            Some(_) => card::program(paths),
            None => program(paths),
        }
        .context("The caption model isn't installed")?;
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
            .arg(paths.ai().join(weights.name))
            .args(["--host", "127.0.0.1", "--port", &port.to_string()])
            .args([
                "--ctx-size",
                "4096",
                "--parallel",
                "1",
                "--threads",
                &threads.to_string(),
            ])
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
        if let Some(device) = card.and_then(|c| c.device.as_ref()) {
            // How much of the model goes on it, llama.cpp works out by itself.
            command.args(["--device", device]);
        }
        if let Some(eyes) = eyes {
            command
                .arg("--mmproj")
                .arg(paths.ai().join(eyes.name))
                // Enough to see what's going on; more only takes longer.
                .args(["--image-max-tokens", "384"]);
        }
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
            // From a slow drive, 7 GB can take minutes.
            if began.elapsed() > Duration::from_secs(600) {
                bail!("The caption model took too long to start");
            }
            tokio::time::sleep(Duration::from_millis(300)).await;
        }
        Ok(Self {
            client,
            url,
            key,
            on_card: card.is_some(),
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
            on_card: false,
            _server: None,
        }
    }

    /// Ask for one text, in answer to words and maybe a picture (JPEG).
    pub async fn ask(&self, words: &str, jpeg: &[u8], most: u32, warmth: f32) -> Result<String> {
        self.say(shown(words, jpeg), most, warmth).await
    }

    /// The same, for an answer of more than one line.
    pub(super) async fn look(&self, words: &str, jpeg: &[u8], most: u32) -> Result<String> {
        let (text, _) = self.answer(shown(words, jpeg), &[], most, 0.0).await?;
        Ok(text)
    }

    /// The same without a picture, when `content` is only words.
    pub(super) async fn say(
        &self,
        content: impl Into<Value>,
        most: u32,
        warmth: f32,
    ) -> Result<String> {
        let (text, whole) = self.answer(content.into(), &["\n"], most, warmth).await?;
        // Cut off at the limit: better no text than half.
        Ok(if whole { text } else { String::new() })
    }

    /// Ask for a list, one thing on each line. A last line that was cut off
    /// is left out.
    pub(super) async fn list(&self, words: String, most: u32, warmth: f32) -> Result<String> {
        let (mut text, whole) = self.answer(words.into(), &[], most, warmth).await?;
        if !whole {
            text.truncate(text.rfind('\n').unwrap_or(0));
        }
        Ok(text)
    }

    /// An answer, and whether it came to its end.
    async fn answer(
        &self,
        content: Value,
        stop: &[&str],
        most: u32,
        warmth: f32,
    ) -> Result<(String, bool)> {
        let body = json!({
            "messages": [{ "role": "user", "content": content }],
            "max_tokens": most,
            "temperature": warmth,
            "stop": stop,
            // Without this, a model may think aloud where the caption belongs.
            "chat_template_kwargs": { "enable_thinking": false },
        });
        let answer = self.post("/v1/chat/completions", &body).await?;
        let choice = &answer["choices"][0];
        let text = choice["message"]["content"].as_str().unwrap_or("");
        Ok((text.to_string(), choice["finish_reason"] != "length"))
    }

    /// English words in another language. `names` are how names in it are
    /// written there.
    pub async fn translate(
        &self,
        text: &str,
        language: &str,
        names: &[(String, String)],
    ) -> Result<String> {
        // Word for word what Hy-MT3 was taught to answer.
        let terms = if names.is_empty() {
            String::new()
        } else {
            let each: Vec<String> = names
                .iter()
                .map(|(from, to)| format!("{from} translates to {to}\n"))
                .collect();
            format!("Reference the following translations:\n{}\n", each.concat())
        };
        let words = format!(
            "{terms}Translate the following text into {language}. Note that you should only output the translated \
             result without any additional explanation:\n\n{text}"
        );
        self.say(words, 120, 0.0).await
    }

    async fn post(&self, path: &str, body: &Value) -> Result<Value> {
        let response = self
            .client
            .post(format!("{}{path}", self.url))
            .bearer_auth(&self.key)
            .json(body)
            .send()
            .await
            .inspect_err(|_| {
                if self.on_card {
                    card::stopped();
                }
            })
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
        Ok(answer)
    }
}

/// Some drivers calculate wrong without a word. Then a model says gibberish,
/// so it is asked something with a known answer first.
fn sane(said: &str, right: impl Fn(&str) -> bool) -> Result<()> {
    if !right(said) {
        bail!("The model talks nonsense on this graphics card");
    }
    Ok(())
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

#[cfg(test)]
mod tests {
    use super::*;

    fn computer(memory_gb: u64, free_gb: u64, cores: usize) -> Computer {
        Computer {
            memory: memory_gb * 1_000_000_000,
            free: free_gb * 1_000_000_000,
            cores,
            card: None,
        }
    }

    /// A drive with these sizes downloaded, translators and all.
    fn drive(sizes: &[Size]) -> (tempfile::TempDir, Paths) {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::under(dir.path());
        std::fs::create_dir_all(paths.ai().join("assistant")).unwrap();
        std::fs::write(paths.ai().join("assistant").join(PROGRAM), b"x").unwrap();
        for size in sizes {
            for f in size.files("Hebrew") {
                std::fs::write(paths.ai().join(f.name), b"x").unwrap();
            }
        }
        (dir, paths)
    }

    #[test]
    fn the_size_fits_the_computer() {
        for (memory, cores, english, hebrew) in [
            (8, 4, Size::Small, Size::Small),
            (12, 6, Size::Medium, Size::Medium),
            (16, 4, Size::Medium, Size::Medium),
            (17, 16, Size::Medium, Size::Medium),
            (25, 4, Size::Large, Size::Large),
            (34, 8, Size::Large, Size::Large),
        ] {
            let c = computer(memory, memory, cores);
            assert_eq!(c.fits("English"), english, "{memory} GB");
            assert_eq!(c.fits("Hebrew"), hebrew, "{memory} GB");
        }
    }

    #[test]
    fn what_is_here_goes_before_a_download() {
        let big = computer(34, 30, 8);
        let (_dir, none) = drive(&[]);
        assert_eq!(size(&none, &big, None, "Hebrew"), Size::Large);
        assert_eq!(
            missing(&none, Size::Small, "Hebrew") - missing(&none, Size::Small, "French"),
            SMALL.tongue.bytes
        );
        let (_dir, both) = drive(&[Size::Small, Size::Medium]);
        assert_eq!(size(&both, &big, None, "Hebrew"), Size::Medium);
        // The same drive in a small laptop.
        assert_eq!(size(&both, &computer(8, 4, 4), None, "Hebrew"), Size::Small);
        // One's own choice stands, on any computer.
        let chosen = Some(Size::Large);
        assert_eq!(
            size(&both, &computer(8, 4, 4), chosen, "Hebrew"),
            Size::Large
        );
    }

    #[test]
    fn a_smaller_one_steps_in_when_memory_is_short() {
        let (_dir, both) = drive(&[Size::Small, Size::Medium]);
        let order = |free| to_try(&both, &computer(17, free, 4), None, "Hebrew");
        assert_eq!(order(12), [Size::Medium, Size::Small]);
        assert_eq!(order(6), [Size::Small, Size::Medium]);
        assert_eq!(order(1), [Size::Small, Size::Medium]);
    }

    #[test]
    fn a_card_makes_room_once_it_can_be_used() {
        let with_card = |memory_gb, card_gb: u64| Computer {
            card: Some(Card {
                name: "A card".into(),
                memory: card_gb * 1_000_000_000,
                device: None,
            }),
            ..computer(memory_gb, memory_gb - 4, 4)
        };
        for (memory, card, fits) in [
            (8, 6, Size::Medium),
            (17, 8, Size::Medium),
            (17, 12, Size::Large),
            (8, 24, Size::Large),
        ] {
            let c = with_card(memory, card);
            assert_eq!(c.fits("Hebrew"), fits, "{memory} GB and {card} GB");
        }
        // The large one is here, but what uses the card isn't yet.
        let (_dir, paths) = drive(&[Size::Medium, Size::Large]);
        let c = with_card(17, 12);
        assert_eq!(size(&paths, &c, None, "Hebrew"), Size::Medium);
        let there = paths.ai().join("assistant-card");
        std::fs::create_dir_all(&there).unwrap();
        std::fs::write(there.join(PROGRAM), b"x").unwrap();
        assert_eq!(size(&paths, &c, None, "Hebrew"), Size::Large);
        assert_eq!(
            to_try(&paths, &c, None, "Hebrew"),
            [Size::Large, Size::Medium]
        );
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn the_processor_takes_over_when_the_card_does_not_work() {
        use std::os::unix::fs::PermissionsExt;
        let (dir, paths) = drive(&[Size::Small]);
        std::fs::create_dir_all(&paths.data).unwrap();
        std::fs::create_dir_all(paths.ai().join("assistant-card")).unwrap();
        // Both write down that they were started, and stop.
        let log = dir.path().join("log");
        for (folder, name) in [("assistant-card", "card"), ("assistant", "processor")] {
            let program = paths.ai().join(folder).join(PROGRAM);
            let script = format!(
                "#!/bin/sh\n[ \"$1\" = --list-devices ] && {{ echo '  Vulkan0: A card (8176 MiB, 8000 MiB free)'; exit; }}\n\
                 echo \"{name} $(echo \"$*\" | grep -o 'device [^ ]*')\" >> '{}'\nexit 1\n",
                log.display()
            );
            std::fs::write(&program, script).unwrap();
            std::fs::set_permissions(&program, PermissionsExt::from_mode(0o755)).unwrap();
        }
        assert_eq!(Computer::here(&paths).card.unwrap().name, "A card");
        let error = wake(&paths, None, "Hebrew", &Handle::quiet()).await.err();
        assert!(error
            .unwrap()
            .to_string()
            .contains("stopped while starting"));
        let log = std::fs::read_to_string(log).unwrap();
        let started: Vec<&str> = log.lines().map(str::trim).collect();
        assert_eq!(started, ["card device Vulkan0", "processor"]);
        // The card isn't tried again before the next start.
        assert!(card::has_failed());
        assert_eq!(Computer::here(&paths).card, None);

        // One that stops while it writes says so once, for the job to go on.
        assert!(!card::has_stopped());
        let mut gone = Local::at("http://127.0.0.1:9", "k");
        gone.on_card = true;
        assert!(gone.say("Hello", 5, 0.0).await.is_err());
        assert!(card::has_stopped() && !card::has_stopped());
    }

    #[test]
    fn only_unused_models_are_removed() {
        let (_dir, both) = drive(&[Size::Small, Size::Medium]);
        let has = |f: &File| both.ai().join(f.name).is_file();
        std::fs::write(both.ai().join("notes.txt"), b"x").unwrap();
        // From an older Wayleaf.
        let older = both.ai().join("gemma-4-E4B_q4_0-it.gguf");
        std::fs::write(&older, b"x").unwrap();
        assert_eq!(unused(&both, Size::Medium), 3);
        remove_unused(&both, Size::Medium).unwrap();
        assert!(ready(&both, Size::Medium, "Hebrew"));
        assert!(!has(&SMALL.pen) && !has(&SMALL.eyes) && !older.exists());
        assert!(both.ai().join("notes.txt").exists());
    }
}
