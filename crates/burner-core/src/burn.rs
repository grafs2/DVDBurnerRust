//! Burning backends.
//!
//! - Windows: IMAPI2 (COM) via the `windows` crate, see [`crate::imapi2`].
//! - Linux/macOS: `xorriso -as cdrecord -v dev=/dev/sr0 image.iso` (TODO).

use std::path::Path;

use crate::Result;

/// An optical drive as reported by the backend.
#[derive(Debug, Clone)]
pub struct DriveInfo {
    /// Backend-specific identifier (IMAPI2 unique id or `/dev/sr0`).
    pub id: String,
    /// Vendor + product, e.g. `ASUS SDRW-08U9M-U`.
    pub display_name: String,
    /// Mount points / drive letters, e.g. `E:\`.
    pub mount_points: Vec<String>,
    /// Inserted medium, `None` if the tray is empty or unreadable.
    pub media: Option<MediaInfo>,
}

/// The medium currently inserted in a drive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaInfo {
    /// Human readable type, e.g. `DVD-R`, `BD-RE`.
    pub kind: String,
    /// Medium can be written by this drive at all.
    pub supported: bool,
    pub blank: bool,
    /// More sessions can be appended.
    pub appendable: bool,
    /// Rewritable medium (CD-RW, DVD±RW, BD-RE, DVD-RAM).
    pub rewritable: bool,
    pub write_protected: bool,
    pub total_bytes: u64,
    pub free_bytes: u64,
}

impl MediaInfo {
    /// Short status for display, e.g. `leer` / `beschrieben` / `nicht unterstützt`.
    pub fn status_text(&self) -> &'static str {
        if !self.supported {
            "nicht unterstützt"
        } else if self.write_protected {
            "schreibgeschützt"
        } else if self.blank {
            "leer"
        } else if self.appendable {
            "teilweise beschrieben"
        } else {
            "beschrieben"
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct BurnOptions {
    /// Full read-back verification after writing (otherwise IMAPI2 "quick").
    pub verify: bool,
    /// Write speed in kB/s; `None` = drive default.
    pub speed: Option<u32>,
}

pub trait Burner {
    fn list_drives(&self) -> Result<Vec<DriveInfo>>;
    fn burn_image(&self, drive: &DriveInfo, image: &Path, opts: &BurnOptions) -> Result<()>;
    /// Erase a rewritable medium (quick erase unless `full`).
    fn erase(&self, drive: &DriveInfo, full: bool) -> Result<()>;
}

/// Returns the default backend for the current platform.
pub fn default_burner() -> Box<dyn Burner> {
    #[cfg(windows)]
    {
        Box::new(crate::imapi2::Imapi2Burner)
    }
    #[cfg(not(windows))]
    {
        Box::new(xorriso::XorrisoBurner)
    }
}

/// Pick a drive by index (`0`), drive letter (`E`, `E:`, `E:\`) or backend id.
pub fn select_drive<'a>(drives: &'a [DriveInfo], sel: &str) -> Option<&'a DriveInfo> {
    let sel = sel.trim();
    if let Ok(i) = sel.parse::<usize>() {
        return drives.get(i);
    }
    let letter = sel.trim_end_matches(['\\', '/']).trim_end_matches(':');
    if letter.len() == 1 {
        let l = letter.to_ascii_uppercase();
        if let Some(d) = drives.iter().find(|d| {
            d.mount_points
                .iter()
                .any(|m| m.to_ascii_uppercase().starts_with(&format!("{l}:")))
        }) {
            return Some(d);
        }
    }
    drives.iter().find(|d| d.id.eq_ignore_ascii_case(sel))
}

#[cfg(not(windows))]
mod xorriso {
    use super::*;
    use crate::Error;

    pub struct XorrisoBurner;

    impl Burner for XorrisoBurner {
        fn list_drives(&self) -> Result<Vec<DriveInfo>> {
            // TODO: parse `xorriso -devices`.
            Err(Error::NotImplemented("xorriso list_drives"))
        }

        fn burn_image(&self, _d: &DriveInfo, _i: &Path, _o: &BurnOptions) -> Result<()> {
            // TODO: `xorriso -as cdrecord -v dev=<id> [-sao] <image>`.
            Err(Error::NotImplemented("xorriso burn_image"))
        }

        fn erase(&self, _d: &DriveInfo, _full: bool) -> Result<()> {
            // TODO: `xorriso -outdev <id> -blank as_needed`.
            Err(Error::NotImplemented("xorriso erase"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drive(id: &str, mount: &str) -> DriveInfo {
        DriveInfo {
            id: id.into(),
            display_name: "Test".into(),
            mount_points: vec![mount.into()],
            media: None,
        }
    }

    #[test]
    fn select_by_index_letter_and_id() {
        let ds = [drive("{abc}", "D:\\"), drive("{def}", "E:\\")];
        assert_eq!(select_drive(&ds, "1").unwrap().id, "{def}");
        assert_eq!(select_drive(&ds, "e").unwrap().id, "{def}");
        assert_eq!(select_drive(&ds, "E:").unwrap().id, "{def}");
        assert_eq!(select_drive(&ds, "D:\\").unwrap().id, "{abc}");
        assert_eq!(select_drive(&ds, "{ABC}").unwrap().id, "{abc}");
        assert!(select_drive(&ds, "5").is_none());
        assert!(select_drive(&ds, "X:").is_none());
    }
}
