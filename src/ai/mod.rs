//! Models: what's installed, and who writes captions.
//!
//! Everything here runs on this computer except [`claude`], which is put away
//! for now (`App::claude_on`). When it's back, it is off until the person turns
//! it on for one trip, and then sees only the photos they approved.

pub mod captions;
pub mod claude;
pub mod files;
pub mod local;

use anyhow::{anyhow, Result};
use serde::Serialize;
use smriti::services::semantic::SemanticSearchService;

use self::local::{Computer, Size};
use crate::jobs::Handle;
use crate::paths::Paths;
use crate::settings::Settings;

/// What one model needs, and whether it's here.
#[derive(Debug, Clone, Serialize)]
pub struct Model {
    pub installed: bool,
    /// What's still to download.
    pub bytes: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Models {
    /// Sees what photos show: better picks, better covers, the right style.
    pub eye: Model,
    /// Writes captions.
    pub pen: Model,
    /// The size of pen in use here, and the best this computer runs.
    pub size: Size,
    pub fits: Size,
    /// What the best one still has to download.
    pub fits_bytes: u64,
    pub computer: Computer,
    /// Bytes on the drive in models of other sizes.
    pub unused: u64,
}

pub fn models(paths: &Paths, settings: &Settings) -> Models {
    let runtime = if smriti::bootstrap::onnx_runtime_exists() {
        0
    } else {
        files::RUNTIME.bytes
    };
    let (computer, language) = (Computer::here(), &settings.language);
    let size = local::size(paths, &computer, settings.caption_model, language);
    let fits = computer.fits(language);
    Models {
        eye: Model {
            installed: eye_ready(),
            bytes: SemanticSearchService::model_download_bytes_remaining() + runtime,
        },
        pen: Model {
            installed: local::ready(paths, size, language),
            bytes: local::missing(paths, size, language),
        },
        size,
        fits,
        fits_bytes: local::missing(paths, fits, language),
        computer,
        unused: local::unused(paths, size),
    }
}

pub fn eye_ready() -> bool {
    SemanticSearchService::model_assets_installed() && smriti::bootstrap::onnx_runtime_exists()
}

/// Download the visual model: Smriti's own, from its own release.
pub async fn install_eye(job: &Handle) -> Result<()> {
    if !smriti::bootstrap::onnx_runtime_exists() {
        let root = smriti::bootstrap::default_asset_install_dir();
        files::unpack(&files::RUNTIME, &root, job).await?;
    }
    SemanticSearchService::install_model_assets(Some(&job.cancel), |_, done, total| {
        job.step("Downloading the visual model", done, total.unwrap_or(0));
    })
    .await
    .map_err(|e| anyhow!("{e}"))
}
