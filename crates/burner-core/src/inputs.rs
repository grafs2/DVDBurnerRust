//! Expanding input arguments: wildcards and ordering.
//!
//! Windows shells do not expand `*.mp4` for native programs, so we do it.
//! Rules:
//! - An argument that exists as given is taken literally (even with `[`).
//! - Otherwise, if it contains `*`, `?` or `[`, it is a wildcard pattern.
//! - Explicit arguments keep their command-line position; the matches of a
//!   pattern are inserted at the pattern's position, sorted among themselves.

use std::cmp::Ordering;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::{Error, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SortOrder {
    /// Natural file-name order (`Tag 2` before `Tag 10`).
    #[default]
    Name,
    /// Recording date (video metadata), falling back to modification time.
    Date,
}

/// Inputs grouped by command-line argument. A literal argument is a group of
/// one; a wildcard pattern is a group of its matches in natural name order.
pub fn expand_groups(args: &[PathBuf], files_only: bool) -> Result<Vec<Vec<PathBuf>>> {
    let mut groups = Vec::with_capacity(args.len());
    for arg in args {
        let text = arg.to_string_lossy();
        let is_pattern = !arg.exists() && text.contains(['*', '?', '[']);
        if !is_pattern {
            groups.push(vec![arg.clone()]);
            continue;
        }
        let opts = glob::MatchOptions {
            case_sensitive: !cfg!(windows),
            require_literal_separator: true,
            require_literal_leading_dot: true,
        };
        let mut matches: Vec<PathBuf> = glob::glob_with(&text, opts)
            .map_err(|e| Error::NoMatch(format!("{text} ({e})")))?
            .filter_map(std::result::Result::ok)
            .filter(|p| !files_only || p.is_file())
            .collect();
        if matches.is_empty() {
            return Err(Error::NoMatch(text.into_owned()));
        }
        matches.sort_by(|a, b| natural_cmp(&file_key(a), &file_key(b)));
        groups.push(matches);
    }
    Ok(groups)
}

/// Sort each group by `key` (stable) and flatten, keeping group order.
pub fn sort_within_groups<T, K: Ord>(groups: Vec<Vec<T>>, key: impl Fn(&T) -> K) -> Vec<T> {
    groups
        .into_iter()
        .flat_map(|mut g| {
            g.sort_by_key(|t| key(t));
            g
        })
        .collect()
}

/// Expand and order plain paths (data discs): date = modification time.
pub fn expand(args: &[PathBuf], order: SortOrder) -> Result<Vec<PathBuf>> {
    let groups = expand_groups(args, false)?;
    Ok(match order {
        SortOrder::Name => groups.into_iter().flatten().collect(),
        SortOrder::Date => sort_within_groups(groups, |p| modified(p)),
    })
}

/// File extensions treated as video when a folder is added.
pub const VIDEO_EXTENSIONS: &[&str] = &[
    "mp4", "m4v", "mov", "mkv", "avi", "mts", "m2ts", "ts", "mpg", "mpeg", "vob", "wmv", "webm",
    "3gp", "dv", "flv",
];

pub fn is_video_file(p: &Path) -> bool {
    p.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| VIDEO_EXTENSIONS.iter().any(|v| v.eq_ignore_ascii_case(e)))
}

/// Paths dropped onto the GUI: files are kept as they are (in order),
/// folders are replaced by the video files directly inside them, in natural
/// name order.
pub fn expand_dropped(paths: &[PathBuf]) -> Vec<PathBuf> {
    expand_dropped_with(paths, is_video_file)
}

/// Like [`expand_dropped`], folders are replaced by the files `keep` accepts.
pub fn expand_dropped_with(paths: &[PathBuf], keep: fn(&Path) -> bool) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for p in paths {
        if p.is_dir() {
            let mut files: Vec<PathBuf> = std::fs::read_dir(p)
                .into_iter()
                .flatten()
                .flatten()
                .map(|e| e.path())
                .filter(|f| f.is_file() && keep(f))
                .collect();
            files.sort_by(|a, b| natural_cmp(&file_key(a), &file_key(b)));
            out.extend(files);
        } else {
            out.push(p.clone());
        }
    }
    out
}

/// Size of a file or folder tree as it will land on a data disc.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TreeSize {
    pub bytes: u64,
    pub files: u64,
    pub dirs: u64,
}

/// Recursively sums up `path` (symlinks are not followed).
pub fn tree_size(path: &Path) -> Result<TreeSize> {
    let meta =
        std::fs::symlink_metadata(path).map_err(|_| Error::InputMissing(path.to_path_buf()))?;
    let mut size = TreeSize::default();
    if meta.is_file() {
        size.bytes = meta.len();
        size.files = 1;
        return Ok(size);
    }
    if meta.is_dir() {
        let mut stack = vec![path.to_path_buf()];
        while let Some(dir) = stack.pop() {
            size.dirs += 1;
            for entry in std::fs::read_dir(&dir)?.flatten() {
                let Ok(m) = entry.metadata() else { continue };
                if m.is_dir() && !m.file_type().is_symlink() {
                    stack.push(entry.path());
                } else if m.is_file() {
                    size.bytes += m.len();
                    size.files += 1;
                }
            }
        }
    }
    Ok(size)
}

/// Modification time of a file (`None` if unavailable).
pub fn modified(p: &Path) -> Option<SystemTime> {
    std::fs::metadata(p).and_then(|m| m.modified()).ok()
}

fn file_key(p: &Path) -> String {
    p.file_name()
        .map(|f| f.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Case-insensitive comparison where digit runs compare by value.
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let (mut a, mut b) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (a.peek().copied(), b.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let na = take_number(&mut a);
                let nb = take_number(&mut b);
                // Compare by value: strip leading zeros, then length, then digits.
                let (ta, tb) = (na.trim_start_matches('0'), nb.trim_start_matches('0'));
                let ord = ta.len().cmp(&tb.len()).then_with(|| ta.cmp(tb));
                if ord != Ordering::Equal {
                    return ord;
                }
            }
            (Some(x), Some(y)) => {
                let ord = x.to_lowercase().cmp(y.to_lowercase());
                if ord != Ordering::Equal {
                    return ord;
                }
                a.next();
                b.next();
            }
        }
    }
}

fn take_number(it: &mut std::iter::Peekable<std::str::Chars<'_>>) -> String {
    let mut s = String::new();
    while let Some(c) = it.peek().copied().filter(char::is_ascii_digit) {
        s.push(c);
        it.next();
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tree_size_counts_nested_files() {
        let dir = std::env::temp_dir().join(format!("burner-tree-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("a/b")).unwrap();
        std::fs::write(dir.join("x.txt"), b"12345").unwrap();
        std::fs::write(dir.join("a/b/y.bin"), [0u8; 100]).unwrap();
        let s = tree_size(&dir).unwrap();
        assert_eq!(
            s,
            TreeSize {
                bytes: 105,
                files: 2,
                dirs: 3
            }
        );
        assert_eq!(tree_size(&dir.join("x.txt")).unwrap().files, 1);
        assert!(tree_size(&dir.join("fehlt")).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn dropped_folder_yields_its_videos_in_natural_order() {
        let dir = std::env::temp_dir().join(format!("burner-drop-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        for f in ["Tag 10.MP4", "Tag 2.mov", "notiz.txt", "sub/tief.mp4"] {
            std::fs::write(dir.join(f), b"x").unwrap();
        }
        let single = PathBuf::from("C:/x/intro.mkv");
        let got = expand_dropped(&[single.clone(), dir.clone()]);
        assert_eq!(
            got,
            vec![single, dir.join("Tag 2.mov"), dir.join("Tag 10.MP4")]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn natural_order() {
        let mut v = vec![
            "Tag 10.mp4",
            "tag 2.mp4",
            "Tag 1.mp4",
            "Tag 02b.mp4",
            "Abend.mp4",
        ];
        v.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(
            v,
            [
                "Abend.mp4",
                "Tag 1.mp4",
                "tag 2.mp4",
                "Tag 02b.mp4",
                "Tag 10.mp4"
            ]
        );
    }

    #[test]
    fn wildcard_expands_in_place_and_sorted() {
        let dir = std::env::temp_dir().join(format!("burner-inputs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("sub.mp4")).unwrap(); // a directory, not a file
        for f in [
            "Tag 10.mp4",
            "Tag 2.mp4",
            "intro.mov",
            "notiz.txt",
            "Video [1].mp4",
        ] {
            std::fs::write(dir.join(f), b"x").unwrap();
        }
        let args = vec![
            dir.join("intro.mov"),
            dir.join("Tag*.MP4"),      // case-insensitive on Windows
            dir.join("Video [1].mp4"), // exists → literal, not a pattern
        ];
        if cfg!(windows) {
            let names: Vec<String> = expand_groups(&args, true)
                .unwrap()
                .into_iter()
                .flatten()
                .map(|p| file_key(&p))
                .collect();
            assert_eq!(
                names,
                ["intro.mov", "Tag 2.mp4", "Tag 10.mp4", "Video [1].mp4"]
            );
        }
        // directories are skipped for files_only, kept otherwise
        let all = expand(&[dir.join("*.mp4")], SortOrder::Name).unwrap();
        assert!(all.iter().any(|p| p.ends_with("sub.mp4")));
        let files = expand_groups(&[dir.join("*.mp4")], true).unwrap();
        assert!(!files[0].iter().any(|p| p.ends_with("sub.mp4")));

        assert!(matches!(
            expand_groups(&[dir.join("*.mkv")], true),
            Err(Error::NoMatch(_))
        ));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sorting_stays_within_groups() {
        let groups = vec![vec![5], vec![3, 1, 2], vec![0]];
        assert_eq!(sort_within_groups(groups, |x| *x), [5, 1, 2, 3, 0]);
    }
}
