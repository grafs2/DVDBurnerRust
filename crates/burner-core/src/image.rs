//! Building disc images in-process (without external tools).
//!
//! On Windows this uses IMAPI2FS (`IFileSystemImage`). On other platforms the
//! [`crate::pipeline::Planner`] plans an `xorriso` invocation instead.

use std::path::PathBuf;

use crate::job::MediaSize;
use crate::{Error, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageKind {
    /// ISO 9660 + Joliet + UDF (revision chosen for the medium).
    Data,
    /// ISO 9660 + UDF 1.02 bridge, as required by DVD players.
    /// The input directory must contain `VIDEO_TS/`.
    DvdVideo,
}

/// What to put into an image.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageSpec {
    pub kind: ImageKind,
    pub label: String,
    /// Files and directories. A single directory is placed with its *contents*
    /// at the disc root; otherwise every input keeps its own name.
    pub inputs: Vec<PathBuf>,
    /// Target medium; the image is refused if it would not fit.
    pub media: MediaSize,
    pub out: PathBuf,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImageSummary {
    pub bytes: u64,
    pub files: u32,
    pub directories: u32,
}

/// Build the image described by `spec`.
///
/// `on_progress(written, total)` is called while the image file is written.
pub fn build_image(
    spec: &ImageSpec,
    on_progress: &mut dyn FnMut(u64, u64),
) -> Result<ImageSummary> {
    if spec.inputs.is_empty() {
        return Err(Error::NoInput);
    }
    if let Some(missing) = spec.inputs.iter().find(|p| !p.exists()) {
        return Err(Error::InputMissing(missing.clone()));
    }
    if spec.kind == ImageKind::DvdVideo {
        let ifo = spec.inputs[0].join("VIDEO_TS").join("VIDEO_TS.IFO");
        if spec.inputs.len() != 1 || !ifo.is_file() {
            return Err(Error::InputMissing(ifo));
        }
    }
    #[cfg(windows)]
    {
        crate::imapi2::build_image(spec, on_progress)
    }
    #[cfg(not(windows))]
    {
        let _ = on_progress;
        Err(Error::NotImplemented(
            "in-process image building (use the xorriso pipeline)",
        ))
    }
}
