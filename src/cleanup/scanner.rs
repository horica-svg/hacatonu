//! Walks allowlisted folders and records file metadata only.
//!
//! * File contents are never read: only path, name, extension, size and
//!   last-modified time from the directory listing.
//! * Symbolic links, junctions and other reparse points (including OneDrive
//!   placeholders) are never followed, descended into or reported.

use std::fs::Metadata;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Local};
use serde::Serialize;
use walkdir::WalkDir;

use crate::paths::{Category, ScanRoot};

/// Metadata of one regular file.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ScannedFile {
    pub path: PathBuf,
    pub name: String,
    /// Lower-case extension including the dot, e.g. `.tmp`.
    pub extension: Option<String>,
    pub size: u64,
    /// Last-modified time (last-access times are unreliable on Windows).
    pub modified: Option<DateTime<Local>>,
    pub category: Category,
}

/// Result of scanning a set of roots.
#[derive(Debug, Default, Serialize)]
pub struct ScanOutcome {
    pub files: Vec<ScannedFile>,
    /// Links / junctions / reparse points that were skipped.
    pub skipped_links: usize,
    /// Entries that could not be read (e.g. access denied).
    pub unreadable: usize,
    /// Roots that do not exist or are themselves links.
    pub missing_roots: Vec<PathBuf>,
}

/// Scans every root. Never fails: problems are counted, not raised.
pub fn scan(roots: &[ScanRoot]) -> ScanOutcome {
    let mut out = ScanOutcome::default();
    for root in roots {
        scan_root(root, &mut out);
    }
    out
}

fn scan_root(root: &ScanRoot, out: &mut ScanOutcome) {
    match std::fs::symlink_metadata(&root.path) {
        Ok(meta) if meta.is_dir() && !is_link(&meta) => {}
        _ => {
            out.missing_roots.push(root.path.clone());
            return;
        }
    }

    let mut walker = WalkDir::new(&root.path)
        .follow_links(false)
        .follow_root_links(false)
        .into_iter();

    while let Some(entry) = walker.next() {
        let entry = match entry {
            Ok(e) => e,
            Err(_) => {
                out.unreadable += 1;
                continue;
            }
        };
        if entry.depth() == 0 {
            continue;
        }
        let meta = entry.metadata();
        // Any link or reparse point: never report it, never descend into it.
        if entry.path_is_symlink() || meta.as_ref().is_ok_and(is_walk_link) {
            out.skipped_links += 1;
            if entry.file_type().is_dir() {
                walker.skip_current_dir();
            }
            continue;
        }
        if !entry.file_type().is_file() {
            continue;
        }
        let Ok(meta) = meta else {
            out.unreadable += 1;
            continue;
        };
        let name = entry.file_name().to_string_lossy().into_owned();
        out.files.push(ScannedFile {
            extension: extension_of(&name),
            path: entry.path().to_path_buf(),
            name,
            size: meta.len(),
            modified: meta.modified().ok().map(DateTime::<Local>::from),
            category: root.category,
        });
    }
}

/// Lower-case extension with a leading dot.
pub fn extension_of(name: &str) -> Option<String> {
    Path::new(name)
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy().to_lowercase()))
}

/// True for symlinks, junctions and any other reparse point.
pub fn is_link(meta: &Metadata) -> bool {
    if meta.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return true;
        }
    }
    false
}

/// [`is_link`] for walkdir's own metadata type.
fn is_walk_link(meta: &walkdir::Metadata) -> bool {
    if meta.is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use walkdir::os::windows::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return true;
        }
    }
    false
}

/// Whether another process has the file open.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LockState {
    Free,
    Locked,
    NoAccess,
    Unknown,
}

/// Checks whether the file is in use, without reading it.
///
/// Opens a handle with `DELETE` access only (no read or write access) and no
/// sharing, then closes it. If another process has the file open, Windows
/// refuses with a sharing violation. Reparse points are opened as themselves.
#[cfg(windows)]
pub fn lock_state(path: &Path) -> LockState {
    use std::os::windows::fs::OpenOptionsExt;
    const DELETE: u32 = 0x0001_0000;
    const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
    const ERROR_SHARING_VIOLATION: i32 = 32;
    const ERROR_LOCK_VIOLATION: i32 = 33;

    match std::fs::OpenOptions::new()
        .access_mode(DELETE)
        .share_mode(0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
    {
        Ok(_handle) => LockState::Free,
        Err(e) => match e.raw_os_error() {
            Some(ERROR_SHARING_VIOLATION | ERROR_LOCK_VIOLATION) => LockState::Locked,
            _ if e.kind() == std::io::ErrorKind::PermissionDenied => LockState::NoAccess,
            _ => LockState::Unknown,
        },
    }
}

#[cfg(not(windows))]
pub fn lock_state(path: &Path) -> LockState {
    // No mandatory locking elsewhere; only check that the file still exists.
    if path.exists() {
        LockState::Free
    } else {
        LockState::Unknown
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extensions_are_lowercase_with_dot() {
        assert_eq!(extension_of("A.TMP").as_deref(), Some(".tmp"));
        assert_eq!(extension_of("archive.tar.gz").as_deref(), Some(".gz"));
        assert_eq!(extension_of("README"), None);
    }

    #[test]
    fn scans_metadata_and_reports_missing_roots() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("sub")).unwrap();
        std::fs::write(dir.path().join("sub").join("a.tmp"), b"12345").unwrap();
        let roots = [
            ScanRoot {
                path: dir.path().to_path_buf(),
                category: Category::UserTemp,
            },
            ScanRoot {
                path: dir.path().join("missing"),
                category: Category::CrashDumps,
            },
        ];
        let out = scan(&roots);
        assert_eq!(out.files.len(), 1);
        let f = &out.files[0];
        assert_eq!((f.name.as_str(), f.size), ("a.tmp", 5));
        assert_eq!(f.extension.as_deref(), Some(".tmp"));
        assert!(f.modified.is_some());
        assert_eq!(out.missing_roots, vec![dir.path().join("missing")]);
    }

    /// Junctions can be created without admin rights, so this runs on any
    /// Windows machine. The junction points to a folder outside the root.
    #[cfg(windows)]
    #[test]
    fn junctions_are_not_followed() {
        let outside = tempfile::tempdir().unwrap();
        std::fs::write(outside.path().join("secret.tmp"), b"x").unwrap();
        let root = tempfile::tempdir().unwrap();
        std::fs::write(root.path().join("own.tmp"), b"x").unwrap();
        let link = root.path().join("link");
        let status = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&link)
            .arg(outside.path())
            .output()
            .unwrap();
        assert!(status.status.success(), "mklink failed");

        let out = scan(&[ScanRoot {
            path: root.path().to_path_buf(),
            category: Category::UserTemp,
        }]);
        let names: Vec<_> = out.files.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["own.tmp"]);
        assert_eq!(out.skipped_links, 1);
        // Removing the junction (not its target) keeps the outside file intact.
        std::fs::remove_dir(&link).unwrap();
        assert!(outside.path().join("secret.tmp").exists());
    }

    #[cfg(windows)]
    #[test]
    fn junction_root_is_not_scanned() {
        let outside = tempfile::tempdir().unwrap();
        std::fs::write(outside.path().join("secret.tmp"), b"x").unwrap();
        let parent = tempfile::tempdir().unwrap();
        let link = parent.path().join("rootlink");
        let ok = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&link)
            .arg(outside.path())
            .output()
            .unwrap()
            .status
            .success();
        assert!(ok);
        let out = scan(&[ScanRoot {
            path: link.clone(),
            category: Category::UserTemp,
        }]);
        assert!(out.files.is_empty());
        assert_eq!(out.missing_roots, vec![link.clone()]);
        std::fs::remove_dir(&link).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn open_file_is_reported_locked() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("busy.tmp");
        std::fs::write(&path, b"x").unwrap();
        assert_eq!(lock_state(&path), LockState::Free);
        let _held = std::fs::OpenOptions::new()
            .write(true)
            .share_mode(0x1 | 0x2) // read + write sharing, no delete sharing
            .open(&path)
            .unwrap();
        assert_eq!(lock_state(&path), LockState::Locked);
    }
}
