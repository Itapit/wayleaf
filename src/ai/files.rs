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
    url: "https://github.com/Itapit/wayleaf/releases/download/assets-v1/Smriti-Runtime-Windows.zip",
    sha256: "a7f1e35e27b669509f934922cf0d067cc3501ee852bba686cea6b4a98cf57794",
    bytes: 6_000_000,
    what: "Downloading what runs the visual model",
};
#[cfg(not(windows))]
pub const RUNTIME: File = File {
    name: "Smriti-Runtime-Linux.zip",
    url: "https://github.com/Itapit/wayleaf/releases/download/assets-v1/Smriti-Runtime-Linux.zip",
    sha256: "ce2bc69d284d2b64e72b16658d3d37ba01e0f554bb2730338c71026bd8b8f22b",
    bytes: 8_080_441,
    what: "Downloading what runs the visual model",
};

/// What finds faces and tells them apart.
pub const FACES: File = File {
    name: "Smriti-Faces.zip",
    url: "https://github.com/Itapit/wayleaf/releases/download/assets-v1/Smriti-Faces.zip",
    sha256: "086ae42a9bfe85a7a280e4495482628803eb4b105c6406cb6fa1a37bc1461853",
    bytes: 258_798_676,
    what: "Downloading what finds faces",
};

/// llama.cpp's server, which runs the caption model.
#[cfg(windows)]
pub const SERVER: File = File {
    name: "Smriti-Assistant-Windows.zip",
    url:
        "https://github.com/Itapit/wayleaf/releases/download/assets-v1/Smriti-Assistant-Windows.zip",
    sha256: "86551847de2d893a28e0e4942a519b283c14f3be9069ac38e04ab729f9b4a8d4",
    bytes: 18_000_000,
    what: "Downloading what runs the caption model",
};
#[cfg(not(windows))]
pub const SERVER: File = File {
    name: "Smriti-Assistant-Linux.zip",
    url: "https://github.com/Itapit/wayleaf/releases/download/assets-v1/Smriti-Assistant-Linux.zip",
    sha256: "8c1da1a5286126ea4d22b4c8e1baf75361deb5e087282ddf17d7f21bd15becdd",
    bytes: 18_620_811,
    what: "Downloading what runs the caption model",
};

/// The same with Vulkan in it, for graphics cards of any make: llama.cpp's own
/// build. Only for Windows, the one Wayleaf is made for.
#[cfg(windows)]
pub const CARD_SERVER: Option<File> = Some(File {
    name: "llama-b13751-bin-win-vulkan-x64.zip",
    url: "https://github.com/ggml-org/llama.cpp/releases/download/b13751/llama-b13751-bin-win-vulkan-x64.zip",
    sha256: "f34d777f0580c6553a7d36689059e48eca683378660fa3c3f533f607824ce004",
    bytes: 31_200_190,
    what: "Downloading what uses the graphics card",
});
#[cfg(not(windows))]
pub const CARD_SERVER: Option<File> = None;

/// ffmpeg, which makes the small copies of videos for sites. The packages of
/// imageio-ffmpeg (a Python library) hold nothing but the program for one
/// system, are a third of the size of ffmpeg's own downloads, and stay where
/// they are for good. It is under the GPL: downloaded and run on its own,
/// never part of Wayleaf.
#[cfg(windows)]
pub const FILM: File = File {
    name: "imageio_ffmpeg-0.8.2-py3-none-win_amd64.whl",
    url: "https://files.pythonhosted.org/packages/d9/07/73b19acba7237928a8199c5526d9370b842bf51db457c4cbe835d7d2b9cd/imageio_ffmpeg-0.8.2-py3-none-win_amd64.whl",
    sha256: "c5d528e1daa9c17c71d7a600c31e1a0983ca739a20dd014159b2b7431b0b1ea7",
    bytes: 38_893_844,
    what: "Downloading what makes videos small",
};
#[cfg(not(windows))]
pub const FILM: File = File {
    name: "imageio_ffmpeg-0.8.2-py3-none-manylinux_2_28_x86_64.whl",
    url: "https://files.pythonhosted.org/packages/5d/14/3b70aad546d18016d41ab45f41046ea0ab857a9b353fdf12f3f07a7a6f15/imageio_ffmpeg-0.8.2-py3-none-manylinux_2_28_x86_64.whl",
    sha256: "4749aa8d7c46c0c194373e97d0dba0b8cee66cd1c4fcea84a91ac37d46f79dc1",
    bytes: 67_998_765,
    what: "Downloading what makes videos small",
};

macro_rules! model {
    ($from:literal, $file:literal, $name:literal, $sha:literal, $bytes:literal, $what:literal) => {
        File {
            name: $name,
            url: concat!("https://huggingface.co/", $from, "/", $file),
            sha256: $sha,
            bytes: $bytes,
            what: $what,
        }
    };
}

/// A caption model and what goes with it. Each file is pinned to one commit.
/// How they were chosen is in DECISIONS.md. All are under Apache 2.0.
pub struct Kit {
    /// Qwen, and its eyes.
    pub pen: File,
    pub eyes: File,
    /// Hy-MT3, for Hebrew. No caption model this size writes Hebrew one could
    /// publish; this one translates it well. Its smaller brother turns lambs
    /// into cows, so every size of kit has this one.
    pub tongue: File,
}

const TONGUE: File = model!(
    "tencent/Hy-MT3-7B-GGUF/resolve/4447cb3fa166b0a9b7219fe942a7fa979ac46423",
    "Hy-MT3-7B-Q4_K_M.gguf",
    "Hy-MT3-7B-Q4_K_M.gguf",
    "e08a5098918c6615e1a84fbe714637237bfdc832e17761bdde4bb65878eb17c9",
    5_145_531_232,
    "Downloading the translation model"
);

pub static SMALL: Kit = Kit {
    pen: model!(
        "unsloth/Qwen3.5-4B-GGUF/resolve/e87f176479d0855a907a41277aca2f8ee7a09523",
        "Qwen3.5-4B-Q4_K_M.gguf",
        "Qwen3.5-4B-Q4_K_M.gguf",
        "00fe7986ff5f6b463e62455821146049db6f9313603938a70800d1fb69ef11a4",
        2_740_937_888,
        "Downloading the caption model"
    ),
    eyes: model!(
        "unsloth/Qwen3.5-4B-GGUF/resolve/e87f176479d0855a907a41277aca2f8ee7a09523",
        "mmproj-F16.gguf",
        "Qwen3.5-4B-eyes.gguf",
        "cd88edcf8d031894960bb0c9c5b9b7e1fea6ebee02b9f7ce925a00d12891f864",
        672_423_616,
        "Downloading the caption model's eyes"
    ),
    tongue: TONGUE,
};
pub static MEDIUM: Kit = Kit {
    pen: model!(
        "unsloth/Qwen3.5-9B-GGUF/resolve/3885219b6810b007914f3a7950a8d1b469d598a5",
        "Qwen3.5-9B-Q4_K_M.gguf",
        "Qwen3.5-9B-Q4_K_M.gguf",
        "03b74727a860a56338e042c4420bb3f04b2fec5734175f4cb9fa853daf52b7e8",
        5_680_522_464,
        "Downloading the caption model"
    ),
    eyes: model!(
        "unsloth/Qwen3.5-9B-GGUF/resolve/3885219b6810b007914f3a7950a8d1b469d598a5",
        "mmproj-F16.gguf",
        "Qwen3.5-9B-eyes.gguf",
        "f70dc3509053962b0d0d3ee8a7eacebf5d60aa560cad78254ae8698516ae029f",
        918_166_080,
        "Downloading the caption model's eyes"
    ),
    tongue: TONGUE,
};
pub static LARGE: Kit = Kit {
    pen: model!(
        "unsloth/Qwen3.6-35B-A3B-GGUF/resolve/a483e9e6cbd595906af30beda3187c2663a1118c",
        "Qwen3.6-35B-A3B-UD-IQ4_XS.gguf",
        "Qwen3.6-35B-A3B-UD-IQ4_XS.gguf",
        "649d7508507b84638732c4f52c24c8b15843c6dca2f3ff793ae07c14a67ebbb3",
        17_730_509_792,
        "Downloading the caption model"
    ),
    eyes: model!(
        "unsloth/Qwen3.6-35B-A3B-GGUF/resolve/a483e9e6cbd595906af30beda3187c2663a1118c",
        "mmproj-F16.gguf",
        "Qwen3.6-35B-A3B-eyes.gguf",
        "8971ee4f331ff0a4c609374f32984b3d4e6dc086c0aa35f1d637fad1829e887f",
        899_283_680,
        "Downloading the caption model's eyes"
    ),
    tongue: TONGUE,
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
        // Under its own name only once it is whole: half a model looks installed.
        let part = target.with_file_name(format!(
            "{}.part",
            target.file_name().unwrap_or_default().to_string_lossy()
        ));
        std::io::copy(&mut entry, &mut std::fs::File::create(&part)?)
            .context("The file couldn't be written. Is the drive full?")?;
        #[cfg(unix)]
        if let Some(mode) = mode {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&part, std::fs::Permissions::from_mode(mode))?;
        }
        #[cfg(not(unix))]
        let _ = mode;
        std::fs::rename(&part, &target)?;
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
