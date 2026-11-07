//! Discovery of external tools (ffmpeg, dvdauthor, tsMuxeR, xorriso).

use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Ffmpeg,
    Ffprobe,
    Dvdauthor,
    TsMuxer,
    Xorriso,
}

impl Tool {
    pub const ALL: [Tool; 5] = [
        Tool::Ffmpeg,
        Tool::Ffprobe,
        Tool::Dvdauthor,
        Tool::TsMuxer,
        Tool::Xorriso,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Tool::Ffmpeg => "ffmpeg",
            Tool::Ffprobe => "ffprobe",
            Tool::Dvdauthor => "dvdauthor",
            Tool::TsMuxer => "tsMuxeR",
            Tool::Xorriso => "xorriso",
        }
    }

    /// What the tool is needed for (shown by `doctor`).
    pub fn purpose(self) -> &'static str {
        match self {
            Tool::Ffmpeg => "Video-DVD / Blu-ray: transcoding",
            Tool::Ffprobe => "Video-DVD / Blu-ray: input analysis",
            Tool::Dvdauthor => "Video-DVD: VIDEO_TS structure",
            Tool::TsMuxer => "Blu-ray: BDMV structure + ISO",
            Tool::Xorriso => "Image + burning (Linux/macOS; optional on Windows)",
        }
    }

    /// Whether the tool is required on the current platform.
    pub fn required_here(self) -> bool {
        !(cfg!(windows) && self == Tool::Xorriso)
    }
}

/// Resolved tool locations.
#[derive(Debug, Clone, Default)]
pub struct Toolbox {
    /// Extra directory searched before PATH (e.g. `./tools`).
    pub local_dir: Option<PathBuf>,
}

impl Toolbox {
    pub fn new(local_dir: Option<PathBuf>) -> Self {
        Self { local_dir }
    }

    /// Locate a tool in `local_dir` first, then PATH.
    pub fn find(&self, tool: Tool) -> Option<PathBuf> {
        if let Some(dir) = &self.local_dir {
            if let Some(p) = find_in_dir(dir, tool.name()) {
                return Some(p);
            }
        }
        which::which(tool.name()).ok()
    }

    /// Like [`find`](Self::find), but in dry-run mode falls back to the bare
    /// name so pipelines can be planned without the tool installed.
    pub fn resolve(&self, tool: Tool, dry_run: bool) -> crate::Result<PathBuf> {
        match self.find(tool) {
            Some(p) => Ok(p),
            None if dry_run => Ok(PathBuf::from(tool.name())),
            None => Err(crate::Error::ToolMissing(tool.name())),
        }
    }
}

fn find_in_dir(dir: &Path, name: &str) -> Option<PathBuf> {
    let candidates = [name.to_string(), format!("{name}.exe")];
    candidates.iter().map(|c| dir.join(c)).find(|p| p.is_file())
}
