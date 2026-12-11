//! Well-known locations, the cleanup allowlist and the safety guard.
//!
//! The allowlist is hard-coded on purpose: it is not configurable, so a
//! wrong `config.toml` can never widen what LaptopCare may touch.

use std::env;
use std::fmt;
use std::path::{Component, Path, PathBuf, Prefix};

use serde::{Deserialize, Serialize};

/// Name of the per-user application folder under `%LOCALAPPDATA%`.
pub const APP_DIR_NAME: &str = "LaptopCare";

/// Returns `%LOCALAPPDATA%\LaptopCare`, creating it if needed.
///
/// Falls back to the system temp directory when `%LOCALAPPDATA%` is not set
/// (for example when tests run on a non-Windows machine).
pub fn app_data_dir() -> std::io::Result<PathBuf> {
    let base = env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(env::temp_dir);
    let dir = base.join(APP_DIR_NAME);
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

/// What kind of location a scanned file comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Category {
    UserTemp,
    WindowsTemp,
    BrowserCache,
    WindowsUpdate,
    CrashDumps,
    /// A folder passed with `--path`: listed only, never cleaned.
    UserPath,
}

impl Category {
    pub fn label(self) -> &'static str {
        match self {
            Category::UserTemp => "Fișiere temporare (utilizator)",
            Category::WindowsTemp => "Fișiere temporare (Windows)",
            Category::BrowserCache => "Cache browser",
            Category::WindowsUpdate => "Descărcări Windows Update",
            Category::CrashDumps => "Rapoarte de erori (crash dumps)",
            Category::UserPath => "Folder ales de tine (doar listare)",
        }
    }

    /// Short label for table columns.
    pub fn short_label(self) -> &'static str {
        match self {
            Category::UserTemp => "Temp utilizator",
            Category::WindowsTemp => "Temp Windows",
            Category::BrowserCache => "Cache browser",
            Category::WindowsUpdate => "Windows Update",
            Category::CrashDumps => "Crash dumps",
            Category::UserPath => "Folder --path",
        }
    }

    /// Whether files in this category may ever be moved to the Recycle Bin.
    pub fn is_cleanable(self) -> bool {
        self != Category::UserPath
    }
}

/// A folder to scan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScanRoot {
    pub path: PathBuf,
    pub category: Category,
}

/// Why the guard refused a path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GuardError {
    NotAbsolute,
    RelativeComponent,
    OutsideAllowlist,
    IsAllowlistRoot,
    ProtectedFolder(PathBuf),
}

impl fmt::Display for GuardError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            GuardError::NotAbsolute => write!(f, "calea nu este absolută"),
            GuardError::RelativeComponent => write!(f, "calea conține „..”"),
            GuardError::OutsideAllowlist => write!(f, "calea nu este într-o locație permisă"),
            GuardError::IsAllowlistRoot => write!(f, "folderul rădăcină nu se șterge"),
            GuardError::ProtectedFolder(p) => {
                write!(f, "calea este în folderul protejat {}", p.display())
            }
        }
    }
}

/// The set of folders LaptopCare may clean, plus folders it must never touch.
#[derive(Debug, Clone)]
pub struct Allowlist {
    roots: Vec<ScanRoot>,
    protected: Vec<PathBuf>,
}

impl Allowlist {
    /// Builds an allowlist from explicit roots (used by tests). Roots that
    /// are inside a protected folder are dropped.
    pub fn new(roots: Vec<ScanRoot>, protected: Vec<PathBuf>) -> Self {
        let mut list = Allowlist {
            roots: Vec::new(),
            protected,
        };
        for root in roots {
            let Some(key) = normalize(&root.path) else {
                continue;
            };
            if !root.category.is_cleanable() || list.protected_folder_of(&key).is_some() {
                continue;
            }
            // Skip duplicates and roots nested inside another root.
            let nested = list
                .roots
                .iter()
                .any(|r| normalize(&r.path).is_some_and(|k| starts_with(&key, &k)));
            if !nested {
                list.roots
                    .retain(|r| !normalize(&r.path).is_some_and(|k| starts_with(&k, &key)));
                list.roots.push(root);
            }
        }
        list
    }

    /// The real allowlist for the current user on this machine.
    pub fn from_environment() -> Self {
        Self::new(default_roots(), protected_folders())
    }

    pub fn roots(&self) -> &[ScanRoot] {
        &self.roots
    }

    pub fn protected(&self) -> &[PathBuf] {
        &self.protected
    }

    /// The safety guard: `Ok` only if `path` is strictly inside an
    /// allowlisted root and not inside any protected folder.
    pub fn check_deletable(&self, path: &Path) -> Result<Category, GuardError> {
        if !path.is_absolute() {
            return Err(GuardError::NotAbsolute);
        }
        let key = normalize(path).ok_or(GuardError::RelativeComponent)?;
        if let Some(p) = self.protected_folder_of(&key) {
            return Err(GuardError::ProtectedFolder(p.clone()));
        }
        for root in &self.roots {
            let Some(root_key) = normalize(&root.path) else {
                continue;
            };
            if key == root_key {
                return Err(GuardError::IsAllowlistRoot);
            }
            if starts_with(&key, &root_key) {
                return Ok(root.category);
            }
        }
        Err(GuardError::OutsideAllowlist)
    }

    /// Returns the protected folder containing `key`, if any.
    fn protected_folder_of(&self, key: &[String]) -> Option<&PathBuf> {
        self.protected
            .iter()
            .find(|p| normalize(p).is_some_and(|pk| !pk.is_empty() && starts_with(key, &pk)))
    }
}

/// Splits a path into lower-cased components for case-insensitive,
/// component-wise comparison (`C:\Temp2` is not inside `C:\Temp`).
/// Returns `None` if the path contains `..`.
fn normalize(path: &Path) -> Option<Vec<String>> {
    let mut out = Vec::new();
    for component in path.components() {
        match component {
            Component::Prefix(prefix) => out.push(match prefix.kind() {
                Prefix::Disk(d) | Prefix::VerbatimDisk(d) => {
                    format!("{}:", (d as char).to_ascii_lowercase())
                }
                _ => prefix.as_os_str().to_string_lossy().to_lowercase(),
            }),
            Component::RootDir => out.push(String::from("\\")),
            Component::CurDir => {}
            Component::ParentDir => return None,
            Component::Normal(part) => out.push(part.to_string_lossy().to_lowercase()),
        }
    }
    Some(out)
}

fn starts_with(path: &[String], prefix: &[String]) -> bool {
    path.len() >= prefix.len() && path[..prefix.len()] == *prefix
}

fn env_path(name: &str) -> Option<PathBuf> {
    env::var_os(name)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

/// The allowlisted locations from the brief.
fn default_roots() -> Vec<ScanRoot> {
    let mut roots = Vec::new();
    let mut push = |path: PathBuf, category| {
        if path.is_absolute() {
            roots.push(ScanRoot { path, category });
        }
    };
    if let Some(temp) = env_path("TEMP") {
        push(temp, Category::UserTemp);
    }
    let windir = env_path("SystemRoot").unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    push(windir.join("Temp"), Category::WindowsTemp);
    push(
        windir.join(r"SoftwareDistribution\Download"),
        Category::WindowsUpdate,
    );
    if let Some(local) = env_path("LOCALAPPDATA") {
        push(local.join("CrashDumps"), Category::CrashDumps);
        for cache in browser_cache_dirs(&local) {
            push(cache, Category::BrowserCache);
        }
    }
    roots
}

/// Cache folders of Chromium-based browsers and Firefox, per profile.
pub fn browser_cache_dirs(local_app_data: &Path) -> Vec<PathBuf> {
    const CHROMIUM: [&str; 3] = [
        r"Google\Chrome\User Data",
        r"Microsoft\Edge\User Data",
        r"BraveSoftware\Brave-Browser\User Data",
    ];
    const CHROMIUM_CACHES: [&str; 3] = ["Cache", "Code Cache", "GPUCache"];

    let mut out = Vec::new();
    for browser in CHROMIUM {
        for profile in subdirs(&local_app_data.join(browser)) {
            for cache in CHROMIUM_CACHES {
                let dir = profile.join(cache);
                if dir.is_dir() {
                    out.push(dir);
                }
            }
        }
    }
    for profile in subdirs(&local_app_data.join(r"Mozilla\Firefox\Profiles")) {
        let dir = profile.join("cache2");
        if dir.is_dir() {
            out.push(dir);
        }
    }
    out
}

/// Immediate subdirectories that are real directories (not links).
fn subdirs(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir() && !t.is_symlink()))
        .map(|e| e.path())
        .collect()
}

/// Documents, Desktop, Downloads and OneDrive: never cleaned, wherever they
/// actually are (folder redirection into OneDrive is common).
pub fn protected_folders() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(profile) = env_path("USERPROFILE") {
        for name in ["Documents", "Desktop", "Downloads", "OneDrive"] {
            out.push(profile.join(name));
        }
        // "OneDrive - Company" folders for business accounts.
        if let Ok(entries) = std::fs::read_dir(&profile) {
            for entry in entries.flatten() {
                if entry.file_name().to_string_lossy().starts_with("OneDrive") {
                    out.push(entry.path());
                }
            }
        }
    }
    for var in ["OneDrive", "OneDriveCommercial", "OneDriveConsumer"] {
        out.extend(env_path(var));
    }
    out.extend(shell_folders());
    out.retain(|p| p.is_absolute());
    out
}

/// Real locations of Documents, Desktop and Downloads from the registry.
#[cfg(windows)]
fn shell_folders() -> Vec<PathBuf> {
    use winreg::enums::HKEY_CURRENT_USER;
    use winreg::RegKey;

    const KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Shell Folders";
    const NAMES: [&str; 3] = [
        "Personal",
        "Desktop",
        "{374DE290-123F-4565-9164-39C4925E467B}",
    ];
    let Ok(key) = RegKey::predef(HKEY_CURRENT_USER).open_subkey(KEY) else {
        return Vec::new();
    };
    NAMES
        .iter()
        .filter_map(|name| key.get_value::<String, _>(name).ok())
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .collect()
}

#[cfg(not(windows))]
fn shell_folders() -> Vec<PathBuf> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn abs(p: &str) -> PathBuf {
        // Absolute on both Windows and Unix test hosts.
        if cfg!(windows) {
            PathBuf::from(format!(r"C:\{p}"))
        } else {
            PathBuf::from(format!("/{}", p.replace('\\', "/")))
        }
    }

    fn list() -> Allowlist {
        Allowlist::new(
            vec![
                ScanRoot {
                    path: abs(r"Users\ana\AppData\Local\Temp"),
                    category: Category::UserTemp,
                },
                ScanRoot {
                    path: abs(r"Windows\Temp"),
                    category: Category::WindowsTemp,
                },
            ],
            vec![
                abs(r"Users\ana\Documents"),
                abs(r"Users\ana\OneDrive - Firma"),
            ],
        )
    }

    #[test]
    fn accepts_files_inside_allowlist() {
        let l = list();
        assert_eq!(
            l.check_deletable(&abs(r"Users\ana\AppData\Local\Temp\x\a.tmp")),
            Ok(Category::UserTemp)
        );
        assert_eq!(
            l.check_deletable(&abs(r"Windows\Temp\b.log")),
            Ok(Category::WindowsTemp)
        );
    }

    #[test]
    fn comparison_is_case_insensitive() {
        assert!(list()
            .check_deletable(&abs(r"users\ANA\appdata\local\TEMP\a.tmp"))
            .is_ok());
    }

    #[test]
    fn rejects_paths_outside_allowlist() {
        let l = list();
        assert_eq!(
            l.check_deletable(&abs(r"Users\ana\Pictures\a.tmp")),
            Err(GuardError::OutsideAllowlist)
        );
        // Sibling with a common string prefix is not inside the root.
        assert_eq!(
            l.check_deletable(&abs(r"Windows\Temp2\a.tmp")),
            Err(GuardError::OutsideAllowlist)
        );
        assert_eq!(
            l.check_deletable(&abs(r"Windows\Temp")),
            Err(GuardError::IsAllowlistRoot)
        );
    }

    #[test]
    fn rejects_relative_and_parent_components() {
        let l = list();
        assert_eq!(
            l.check_deletable(Path::new("a.tmp")),
            Err(GuardError::NotAbsolute)
        );
        let escape = abs(r"Windows\Temp\..\..\Users\ana\Documents\cv.docx");
        assert_eq!(
            l.check_deletable(&escape),
            Err(GuardError::RelativeComponent)
        );
    }

    #[test]
    fn rejects_protected_folders() {
        let l = list();
        assert!(matches!(
            l.check_deletable(&abs(r"Users\ana\Documents\a.tmp")),
            Err(GuardError::ProtectedFolder(_))
        ));
        assert!(matches!(
            l.check_deletable(&abs(r"Users\ana\OneDrive - Firma\x.log")),
            Err(GuardError::ProtectedFolder(_))
        ));
    }

    #[test]
    fn root_inside_protected_folder_is_dropped() {
        // E.g. %TEMP% redirected into Documents: the root must not be used.
        let l = Allowlist::new(
            vec![ScanRoot {
                path: abs(r"Users\ana\Documents\Temp"),
                category: Category::UserTemp,
            }],
            vec![abs(r"Users\ana\Documents")],
        );
        assert!(l.roots().is_empty());
        assert!(l
            .check_deletable(&abs(r"Users\ana\Documents\Temp\a.tmp"))
            .is_err());
    }

    #[test]
    fn user_path_roots_never_become_cleanable() {
        let l = Allowlist::new(
            vec![ScanRoot {
                path: abs(r"Data"),
                category: Category::UserPath,
            }],
            vec![],
        );
        assert!(l.roots().is_empty());
    }

    #[test]
    fn nested_and_duplicate_roots_are_merged() {
        let l = Allowlist::new(
            vec![
                ScanRoot {
                    path: abs(r"Windows\Temp\sub"),
                    category: Category::WindowsTemp,
                },
                ScanRoot {
                    path: abs(r"Windows\Temp"),
                    category: Category::WindowsTemp,
                },
                ScanRoot {
                    path: abs(r"windows\temp"),
                    category: Category::UserTemp,
                },
            ],
            vec![],
        );
        assert_eq!(l.roots().len(), 1);
        assert_eq!(l.roots()[0].path, abs(r"Windows\Temp"));
    }
}
