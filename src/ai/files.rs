//! Downloading model files: carried on after a break, and checked against a
//! checksum written here, so nothing else can be put in their place.

use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use futures::StreamExt;
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;

use crate::jobs::Handle;

pub struct File {
    pub name: &'static str,
    pub url: &'static str,
    pub sha256: &'static str,
    pub bytes: u64,
    /// For the progress line.
    pub what: &'static str,
}

/// The library that runs the visual model.
#[cfg(windows)]
pub const RUNTIME: File = File {
    name: "Smriti-Runtime-Windows.zip",
    url: "https://github.com/Itapit/photovault/releases/download/assets-v1/Smriti-Runtime-Windows.zip",
    sha256: "a7f1e35e27b669509f934922cf0d067cc3501ee852bba686cea6b4a98cf57794",
    bytes: 6_000_000,
    what: "Downloading what runs the visual model",
};
#[cfg(not(windows))]
pub const RUNTIME: File = File {
    name: "Smriti-Runtime-Linux.zip",
    url:
        "https://github.com/Itapit/photovault/releases/download/assets-v1/Smriti-Runtime-Linux.zip",
    sha256: "ce2bc69d284d2b64e72b16658d3d37ba01e0f554bb2730338c71026bd8b8f22b",
    bytes: 8_080_441,
    what: "Downloading what runs the visual model",
};

/// llama.cpp's server, which runs the caption model.
#[cfg(windows)]
pub const SERVER: File = File {
    name: "Smriti-Assistant-Windows.zip",
    url: "https://github.com/Itapit/photovault/releases/download/assets-v1/Smriti-Assistant-Windows.zip",
    sha256: "86551847de2d893a28e0e4942a519b283c14f3be9069ac38e04ab729f9b4a8d4",
    bytes: 18_000_000,
    what: "Downloading what runs the caption model",
};
#[cfg(not(windows))]
pub const SERVER: File = File {
    name: "Smriti-Assistant-Linux.zip",
    url: "https://github.com/Itapit/photovault/releases/download/assets-v1/Smriti-Assistant-Linux.zip",
    sha256: "8c1da1a5286126ea4d22b4c8e1baf75361deb5e087282ddf17d7f21bd15becdd",
    bytes: 18_620_811,
    what: "Downloading what runs the caption model",
};

/// Qwen3-VL 2B (Apache 2.0), small enough for a laptop without a graphics
/// card, and its eyes. Pinned to one commit.
pub const WEIGHTS: File = File {
    name: "Qwen3VL-2B-Instruct-Q4_K_M.gguf",
    url: "https://huggingface.co/Qwen/Qwen3-VL-2B-Instruct-GGUF/resolve/52d6c8ffea26cc873ac5ad116f8631268d7eb503/Qwen3VL-2B-Instruct-Q4_K_M.gguf",
    sha256: "089d75c52f4b7ffc56ba998ffc50aae89fcafc755f9e7208aacca281dca6c2ae",
    bytes: 1_107_409_952,
    what: "Downloading the caption model",
};
pub const EYES: File = File {
    name: "mmproj-Qwen3VL-2B-Instruct-Q8_0.gguf",
    url: "https://huggingface.co/Qwen/Qwen3-VL-2B-Instruct-GGUF/resolve/52d6c8ffea26cc873ac5ad116f8631268d7eb503/mmproj-Qwen3VL-2B-Instruct-Q8_0.gguf",
    sha256: "f9a68fabba69c3b81e153367b2c7521030b0fa8bb0de400c9599c8e6725f9c82",
    bytes: 445_053_216,
    what: "Downloading the caption model's eyes",
};

fn sum(path: &Path) -> std::io::Result<String> {
    let mut hash = Sha256::new();
    std::io::copy(&mut std::fs::File::open(path)?, &mut hash)?;
    Ok(format!("{:x}", hash.finalize()))
}

/// Get a file into a folder. Returns where it is.
pub async fn get(file: &File, folder: &Path, job: &Handle) -> Result<PathBuf> {
    fetch(file.url, file, folder, job).await
}

async fn fetch(url: &str, file: &File, folder: &Path, job: &Handle) -> Result<PathBuf> {
    let path = folder.join(file.name);
    if path.is_file() {
        return Ok(path);
    }
    tokio::fs::create_dir_all(folder).await?;
    let part = folder.join(format!("{}.part", file.name));
    let had = tokio::fs::metadata(&part).await.map_or(0, |m| m.len());
    let client = reqwest::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(20))
        .read_timeout(std::time::Duration::from_secs(60))
        .build()?;
    let mut request = client.get(url);
    if had > 0 {
        request = request.header("range", format!("bytes={had}-"));
    }
    let response = request
        .send()
        .await
        .context("The download didn't start. Is this computer online?")?;
    let status = response.status();
    // 416: the part is the whole file already.
    if !status.is_success() && status.as_u16() != 416 {
        bail!("The download was refused ({status}). Try again later");
    }
    if status.as_u16() != 416 {
        let carries_on = status.as_u16() == 206;
        let mut done = if carries_on { had } else { 0 };
        let total = response.content_length().map_or(file.bytes, |n| n + done);
        let mut out = tokio::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .append(carries_on)
            .truncate(!carries_on)
            .open(&part)
            .await?;
        let mut body = response.bytes_stream();
        let mut said = 0;
        while let Some(chunk) = body.next().await {
            job.check()?;
            let chunk =
                chunk.context("The connection was lost. Try again to carry on from here")?;
            out.write_all(&chunk)
                .await
                .context("The file couldn't be written. Is the drive full?")?;
            done += chunk.len() as u64;
            if done - said > 500_000 {
                said = done;
                job.step(file.what, done, total);
            }
        }
        out.flush().await?;
        out.sync_all().await?;
    }
    job.step("Checking the download", 0, 0);
    let checked = part.clone();
    let sum = tokio::task::spawn_blocking(move || sum(&checked)).await??;
    if sum != file.sha256 {
        let _ = tokio::fs::remove_file(&part).await;
        bail!("The download came through damaged. Try again");
    }
    tokio::fs::rename(&part, &path).await?;
    Ok(path)
}

/// Get a zip and unpack it into a folder.
pub async fn unpack(file: &File, folder: &Path, job: &Handle) -> Result<()> {
    let zip = get(file, folder, job).await?;
    let folder = folder.to_path_buf();
    tokio::task::spawn_blocking(move || {
        extract(&zip, &folder)?;
        let _ = std::fs::remove_file(zip);
        Ok(())
    })
    .await?
}

fn extract(zip: &Path, folder: &Path) -> Result<()> {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(zip)?)?;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i)?;
        // Never outside the folder, whatever the zip says.
        let Some(name) = entry.enclosed_name() else {
            bail!("The download has a file with a bad name");
        };
        let target = folder.join(name);
        if entry.is_dir() {
            std::fs::create_dir_all(&target)?;
            continue;
        }
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mode = entry.unix_mode();
        std::io::copy(&mut entry, &mut std::fs::File::create(&target)?)?;
        #[cfg(unix)]
        if let Some(mode) = mode {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&target, std::fs::Permissions::from_mode(mode))?;
        }
        #[cfg(not(unix))]
        let _ = mode;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::{header, HeaderMap, StatusCode};

    const BODY: &[u8] = b"a model, more or less";

    fn file(sha256: &'static str) -> File {
        File {
            name: "m.bin",
            url: "",
            sha256,
            bytes: BODY.len() as u64,
            what: "Downloading",
        }
    }

    async fn serve() -> String {
        let answer = |headers: HeaderMap| async move {
            let from = headers.get(header::RANGE).and_then(|r| {
                r.to_str()
                    .ok()?
                    .strip_prefix("bytes=")?
                    .strip_suffix('-')?
                    .parse::<usize>()
                    .ok()
            });
            match from {
                Some(from) => (StatusCode::PARTIAL_CONTENT, BODY[from..].to_vec()),
                None => (StatusCode::OK, BODY.to_vec()),
            }
        };
        let app = axum::Router::new().route("/m.bin", axum::routing::get(answer));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/m.bin", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await });
        url
    }

    #[tokio::test]
    async fn carries_on_and_checks() {
        let url = serve().await;
        let good: &'static str = Box::leak(format!("{:x}", Sha256::digest(BODY)).into_boxed_str());
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("m.bin.part"), &BODY[..7]).unwrap();
        let got = fetch(&url, &file(good), dir.path(), &Handle::quiet())
            .await
            .unwrap();
        assert_eq!(std::fs::read(got).unwrap(), BODY);

        // Something else under the same name is thrown away.
        let dir = tempfile::tempdir().unwrap();
        let error = fetch(&url, &file("00"), dir.path(), &Handle::quiet())
            .await
            .unwrap_err();
        assert!(error.to_string().contains("damaged"));
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }
}
