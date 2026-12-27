//! Models: what's installed, and who writes captions.
//!
//! Everything here runs on this computer except [`claude`], which is off
//! until the person turns it on for one trip, and then sees only the photos
//! they approved.

pub mod captions;
pub mod claude;
pub mod files;
pub mod local;

use anyhow::{anyhow, Result};
use serde::Serialize;
use smriti::services::semantic::SemanticSearchService;

use crate::jobs::Handle;
use crate::paths::Paths;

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
}

pub fn models(paths: &Paths) -> Models {
    let runtime = if smriti::bootstrap::onnx_runtime_exists() {
        0
    } else {
        files::RUNTIME.bytes
    };
    Models {
        eye: Model {
            installed: eye_ready(),
            bytes: SemanticSearchService::model_download_bytes_remaining() + runtime,
        },
        pen: Model {
            installed: local::ready(paths),
            bytes: local::missing(paths),
        },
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
