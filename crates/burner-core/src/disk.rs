//! Free disk space checks before a job starts writing large files.

use std::path::{Component, Path, PathBuf};

use crate::{Error, Result};

/// Free bytes available to the user on the volume holding `path` (or its
/// nearest existing ancestor). `None` if unknown.
pub fn free_bytes(path: &Path) -> Option<u64> {
    let existing = path.ancestors().find(|p| p.exists())?;
    platform::free_bytes(existing)
}

/// Identifies the volume of a path (drive letter / UNC share on Windows).
fn volume_key(path: &Path) -> String {
    match path.components().next() {
        Some(Component::Prefix(p)) => p.as_os_str().to_string_lossy().to_uppercase(),
        _ => "/".into(),
    }
}

/// Checks that every volume has room for the bytes that will be written to
/// it. `needs` lists target paths with their size; paths on the same volume
/// are added up. A safety margin of 256 MB per volume is required on top.
pub fn check_space(needs: &[(PathBuf, u64)]) -> Result<()> {
    const MARGIN: u64 = 256 * 1024 * 1024;
    let mut per_volume: Vec<(String, &Path, u64)> = Vec::new();
    for (path, bytes) in needs {
        let key = volume_key(path);
        match per_volume.iter_mut().find(|(k, _, _)| *k == key) {
            Some(v) => v.2 += bytes,
            None => per_volume.push((key, path, *bytes)),
        }
    }
    for (_, path, bytes) in per_volume {
        if let Some(free) = free_bytes(path) {
            if free < bytes + MARGIN {
                return Err(Error::NoSpace {
                    path: path.display().to_string(),
                    needed_mb: (bytes + MARGIN) / 1_000_000,
                    free_mb: free / 1_000_000,
                });
            }
        }
    }
    Ok(())
}

#[cfg(windows)]
mod platform {
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;

    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;

    pub fn free_bytes(path: &Path) -> Option<u64> {
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        let mut free = 0u64;
        // SAFETY: NUL-terminated path, valid out pointer.
        unsafe { GetDiskFreeSpaceExW(PCWSTR(wide.as_ptr()), Some(&mut free), None, None) }.ok()?;
        Some(free)
    }
}

#[cfg(not(windows))]
mod platform {
    use std::path::Path;

    // TODO: statvfs via libc.
    pub fn free_bytes(_path: &Path) -> Option<u64> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn temp_dir_has_some_space_but_not_an_exabyte() {
        let tmp = std::env::temp_dir();
        let free = free_bytes(&tmp.join("does/not/exist/yet"));
        if cfg!(windows) {
            assert!(free.unwrap() > 0);
        }
        assert!(check_space(&[(tmp.clone(), 1)]).is_ok());
        let huge = u64::MAX / 4;
        if cfg!(windows) {
            // Two halves on the same volume are added up.
            let r = check_space(&[(tmp.join("a"), huge), (tmp.join("b"), huge)]);
            assert!(matches!(r, Err(Error::NoSpace { .. })), "{r:?}");
        }
    }

    #[test]
    fn volumes_are_compared_by_prefix() {
        if cfg!(windows) {
            assert_eq!(
                volume_key(Path::new(r"c:\a\b")),
                volume_key(Path::new(r"C:\x"))
            );
            assert_ne!(
                volume_key(Path::new(r"C:\a")),
                volume_key(Path::new(r"D:\a"))
            );
        }
    }
}
