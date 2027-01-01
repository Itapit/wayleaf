//! ffmpeg, which makes the small copies of videos for sites: an optional
//! download, and a program of its own. It only ever reads the originals.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use anyhow::{bail, ensure, Context, Result};

use crate::ai::files::{self, File};
use crate::jobs::Handle;
use crate::paths::Paths;
use crate::trips::Cut;
use crate::videos::plain;

pub const TOOL: &File = &files::FILM;
const PROGRAM: &str = if cfg!(windows) {
    "ffmpeg.exe"
} else {
    "ffmpeg"
};

fn folder(paths: &Paths) -> PathBuf {
    paths.ai().join("film")
}

/// Where it is, when it is here.
pub fn program(paths: &Paths) -> Option<PathBuf> {
    Some(folder(paths).join(PROGRAM)).filter(|p| p.is_file())
}

pub async fn install(paths: &Paths, job: &Handle) -> Result<()> {
    if program(paths).is_some() {
        return Ok(());
    }
    let part = paths.ai().join("film.part");
    files::unpack(TOOL, &part, job).await?;
    let to = folder(paths);
    tokio::task::spawn_blocking(move || {
        let inside = part.join("imageio_ffmpeg/binaries");
        let program = std::fs::read_dir(&inside)?
            .flatten()
            .map(|f| f.path())
            .find(|f| {
                let name = f.file_name().unwrap_or_default().to_string_lossy();
                name.starts_with("ffmpeg-")
            })
            .context("The download doesn't have what it should")?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755))?;
        }
        std::fs::create_dir_all(&to)?;
        // Under its own name only once it is whole.
        std::fs::rename(program, to.join(PROGRAM))?;
        std::fs::remove_dir_all(part)?;
        Ok(())
    })
    .await?
}

/// How small a copy is: its longest side, its quality (lower is better), and
/// the most it may take for a second, in kilobits.
#[derive(Debug, Clone, Copy)]
pub struct Small {
    pub side: u32,
    pub quality: u32,
    pub kbits: u32,
}

fn command(program: &Path) -> Command {
    let mut command = Command::new(program);
    command
        .args(["-hide_banner", "-nostdin"])
        .stdin(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // No window, and the computer stays quick for everything else.
        command.creation_flags(0x0800_0000 | 0x0000_4000);
    }
    command
}

/// Read this file and nothing else: some kinds of video name other files, or
/// addresses on the internet, to go on with.
fn read(command: &mut Command, video: &Path) {
    let mut name = std::ffi::OsString::from("file:");
    name.push(plain(video));
    command
        .args(["-protocol_whitelist", "file"])
        .arg("-i")
        .arg(name);
}

/// The brighter colours of newer phones, which a browser would show as grey.
fn is_hdr(program: &Path, video: &Path) -> Result<bool> {
    let mut command = command(program);
    read(&mut command, video);
    // Without anything to make, it says what is in the file and stops.
    let said = command.output().context("ffmpeg didn't start")?.stderr;
    let said = String::from_utf8_lossy(&said);
    Ok(said
        .lines()
        .filter(|l| l.contains("Video:"))
        .any(|l| l.contains("arib-std-b67") || l.contains("smpte2084")))
}

/// How the picture is changed: whole lines, no wider than it was, with square
/// dots and everyday colours. ffmpeg turns it upright by itself.
fn look(side: u32, hdr: bool) -> String {
    let mut steps = vec![
        // Only old cameras that filmed every other line.
        "yadif=deint=interlaced".to_string(),
        // Some of those also have dots that aren't square.
        "scale=w='trunc(iw*if(sar,sar,1)/2)*2':h='trunc(ih/2)*2',setsar=1".to_string(),
        format!(
            "scale=w='if(gte(iw,ih),min({side},iw),-2)':h='if(gte(iw,ih),-2,min({side},ih))':flags=lanczos"
        ),
    ];
    if hdr {
        steps.push(
            "zscale=t=linear:npl=203,format=gbrpf32le,zscale=p=bt709,\
             tonemap=mobius:desat=0,zscale=t=bt709:m=bt709:r=tv"
                .into(),
        );
    }
    steps.push("format=yuv420p".into());
    steps.join(",")
}

/// Make a small copy of a part of a video that every browser plays: nothing in
/// it says where, when or with what it was filmed.
pub fn shrink(
    program: &Path,
    video: &Path,
    cut: Cut,
    small: Small,
    to: &Path,
    job: &Handle,
) -> Result<()> {
    let seconds = |ms: i64| format!("{:.3}", ms as f64 / 1000.0);
    let hdr = is_hdr(program, video)?;
    let mut command = command(program);
    command.args(["-v", "error", "-y", "-ss", &seconds(cut.from)]);
    command.args(["-t", &seconds(cut.to - cut.from)]);
    read(&mut command, video);
    command
        // One picture and one sound: phones add tracks of their own.
        .args(["-map", "0:v:0", "-map", "0:a:0?", "-sn", "-dn"])
        .args(["-map_metadata", "-1", "-map_chapters", "-1"])
        .args(["-fflags", "+bitexact", "-flags:v", "+bitexact"])
        .args(["-flags:a", "+bitexact"])
        .args(["-vf", &look(small.side, hdr), "-fpsmax", "30"])
        .args(["-c:v", "libx264", "-profile:v", "high", "-preset", "medium"])
        .args(["-crf", &small.quality.to_string()])
        .args(["-maxrate", &format!("{}k", small.kbits)])
        .args(["-bufsize", &format!("{}k", small.kbits * 2)])
        .args(["-c:a", "aac", "-b:a", "96k", "-ac", "2", "-ar", "48000"])
        // So that it starts before all of it has come.
        .args(["-movflags", "+faststart", "-f", "mp4"])
        .arg(plain(to));
    run(command, job)
}

/// The first picture of a small copy.
pub fn first_picture(program: &Path, film: &Path) -> Result<image::DynamicImage> {
    let mut command = command(program);
    command.args(["-v", "error"]);
    read(&mut command, film);
    let png = command
        .args([
            "-frames:v",
            "1",
            "-f",
            "image2pipe",
            "-c:v",
            "png",
            "pipe:1",
        ])
        .output()
        .context("ffmpeg didn't start")?
        .stdout;
    image::load_from_memory_with_format(&png, image::ImageFormat::Png)
        .context("There is no picture in that video")
}

/// Wait for it, or end it when the job is stopped.
fn run(mut command: Command, job: &Handle) -> Result<()> {
    let mut child = command
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .context("ffmpeg didn't start")?;
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if job.stopped() {
            let _ = child.kill();
            let _ = child.wait();
            bail!("Stopped");
        }
        std::thread::sleep(Duration::from_millis(40));
    };
    ensure!(status.success(), "ffmpeg couldn't read it ({status})");
    Ok(())
}
