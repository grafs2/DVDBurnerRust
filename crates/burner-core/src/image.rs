//! Building disc images in-process (without external tools).
//!
//! On Windows this uses IMAPI2FS (`IFileSystemImage`). On other platforms the
//! [`crate::pipeline::Planner`] plans an `xorriso` invocation instead.

use std::path::{Path, PathBuf};

use crate::job::MediaSize;
use crate::{Error, Result};

/// What to put into a data disc image.
#[derive(Debug, Clone)]
pub struct DataImageSpec<'a> {
    pub label: &'a str,
    /// Files and directories. A single directory is placed with its *contents*
    /// at the disc root; otherwise every input keeps its own name.
    pub inputs: &'a [PathBuf],
    /// Target medium; the image is refused if it would not fit.
    pub media: MediaSize,
    pub out: &'a Path,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImageSummary {
    pub bytes: u64,
    pub files: u32,
    pub directories: u32,
}

/// Build an ISO 9660 + Joliet + UDF image.
///
/// `on_progress(written, total)` is called while the image file is written.
pub fn build_data_image(
    spec: &DataImageSpec<'_>,
    on_progress: &mut dyn FnMut(u64, u64),
) -> Result<ImageSummary> {
    if spec.inputs.is_empty() {
        return Err(Error::NoInput);
    }
    if let Some(missing) = spec.inputs.iter().find(|p| !p.exists()) {
        return Err(Error::InputMissing(missing.clone()));
    }
    #[cfg(windows)]
    {
        crate::imapi2::build_data_image(spec, on_progress)
    }
    #[cfg(not(windows))]
    {
        let _ = on_progress;
        Err(Error::NotImplemented(
            "in-process image building (use the xorriso pipeline)",
        ))
    }
}
