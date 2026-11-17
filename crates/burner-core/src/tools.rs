//! Discovery of external tools (ffmpeg, dvdauthor, tsMuxeR, xorriso).

use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Ffmpeg,
    Ffprobe,
    Dvdauthor,
    Spumux,
    TsMuxer,
    Xorriso,
}

impl Tool {
    pub const ALL: [Tool; 6] = [
        Tool::Ffmpeg,
        Tool::Ffprobe,
        Tool::Dvdauthor,
        Tool::Spumux,
        Tool::TsMuxer,
        Tool::Xorriso,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Tool::Ffmpeg => "ffmpeg",
            Tool::Ffprobe => "ffprobe",
            Tool::Dvdauthor => "dvdauthor",
            Tool::Spumux => "spumux",
            Tool::TsMuxer => "tsMuxeR",
            Tool::Xorriso => "xorriso",
        }
    }

    /// What the tool is needed for (shown by `doctor`).
    pub fn purpose(self) -> &'static str {
        match self {
            Tool::Ffmpeg => "Video-DVD / Blu-ray: transcoding; audio CD: decoding",
            Tool::Ffprobe => "Video / audio input analysis",
            Tool::Dvdauthor => "Video-DVD: VIDEO_TS structure",
            Tool::Spumux => "Video-DVD: menu buttons (part of dvdauthor)",
            Tool::TsMuxer => "Blu-ray: BDMV structure + ISO",
            Tool::Xorriso => "Image + burning (Linux/macOS; optional on Windows)",
        }
    }

    /// Subdirectories of the local tools dir that may contain this tool.
    /// dvdauthor on Windows usually comes from DVDStyler's `bin` folder
    /// (together with the DLLs it needs), so it lives in `tools/dvdstyler/`.
    fn local_subdirs(self) -> &'static [&'static str] {
        match self {
            Tool::Dvdauthor | Tool::Spumux => &["dvdstyler"],
            _ => &[],
        }
    }

    /// Well-known install locations checked after PATH.
    fn install_dirs(self) -> Vec<PathBuf> {
        let mut dirs = Vec::new();
        if cfg!(windows) && matches!(self, Tool::Dvdauthor | Tool::Spumux) {
            for var in ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"] {
                if let Some(base) = std::env::var_os(var) {
                    let base = PathBuf::from(base);
                    dirs.push(base.join("DVDStyler").join("bin"));
                    dirs.push(base.join("Programs").join("DVDStyler").join("bin"));
                }
            }
        }
        dirs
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

    /// Locate a tool in `local_dir` (and tool-specific subdirs), then PATH,
    /// then well-known install locations.
    pub fn find(&self, tool: Tool) -> Option<PathBuf> {
        if let Some(dir) = &self.local_dir {
            let local = std::iter::once(dir.clone())
                .chain(tool.local_subdirs().iter().map(|s| dir.join(s)));
            for d in local {
                if let Some(p) = find_in_dir(&d, tool.name()) {
                    return Some(p);
                }
            }
        }
        if let Ok(p) = which::which(tool.name()) {
            return Some(p);
        }
        // A GUI may be started from a parent process whose PATH predates a
        // recent install (e.g. `winget install`); check the persisted PATH too.
        #[cfg(windows)]
        if let Some(paths) = registry_path::persisted_path() {
            let cwd = std::env::current_dir().unwrap_or_default();
            if let Ok(p) = which::which_in(tool.name(), Some(paths), cwd) {
                return Some(p);
            }
        }
        tool.install_dirs()
            .iter()
            .find_map(|d| find_in_dir(d, tool.name()))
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

/// The PATH as currently stored in the registry (machine + user), with
/// `%VARS%` expanded.
#[cfg(windows)]
mod registry_path {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;

    use windows::core::{w, PCWSTR};
    use windows::Win32::Foundation::ERROR_SUCCESS;
    use windows::Win32::System::Registry::{
        RegGetValueW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ,
    };

    fn read(root: HKEY, subkey: PCWSTR) -> Option<OsString> {
        let mut len = 0u32;
        // SAFETY: valid key/value names; first call only queries the size.
        let rc = unsafe {
            RegGetValueW(
                root,
                subkey,
                w!("Path"),
                RRF_RT_REG_SZ,
                None,
                None,
                Some(&mut len),
            )
        };
        if rc != ERROR_SUCCESS || len < 2 {
            return None;
        }
        let mut buf = vec![0u16; len as usize / 2 + 1];
        len = (buf.len() * 2) as u32;
        // SAFETY: buffer is `len` bytes large.
        let rc = unsafe {
            RegGetValueW(
                root,
                subkey,
                w!("Path"),
                RRF_RT_REG_SZ,
                None,
                Some(buf.as_mut_ptr().cast()),
                Some(&mut len),
            )
        };
        if rc != ERROR_SUCCESS {
            return None;
        }
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        Some(OsString::from_wide(&buf[..end]))
    }

    pub fn persisted_path() -> Option<OsString> {
        let machine = read(
            HKEY_LOCAL_MACHINE,
            w!("SYSTEM\\CurrentControlSet\\Control\\Session Manager\\Environment"),
        );
        let user = read(HKEY_CURRENT_USER, w!("Environment"));
        let parts: Vec<OsString> = machine.into_iter().chain(user).collect();
        if parts.is_empty() {
            return None;
        }
        Some(parts.join(std::ffi::OsStr::new(";")))
    }
}
