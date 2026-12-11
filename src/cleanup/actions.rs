//! Moves "safe" files to the Recycle Bin and writes a log.
//!
//! This is the only module that removes files, and it only ever calls
//! `trash::delete`. Every file is re-checked immediately before it is moved:
//! guard, class, still a regular file (not a link), unchanged size and
//! modified time, not in use, and within the Recycle Bin capacity limits.

use std::io::Write as _;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use chrono::{DateTime, Local};
use serde::Serialize;

use crate::cleanup::scanner::{is_link, lock_state, LockState};
use crate::cleanup::scoring::Class;
use crate::cleanup::{Item, Plan, Tally};
use crate::paths::Allowlist;

/// The exact word the user must type to confirm a cleanup (CLI and GUI).
pub const CONFIRMATION_WORD: &str = "DA";

/// True only if the user typed exactly the confirmation word (surrounding
/// whitespace is ignored; upper case is required).
pub fn is_confirmed(answer: &str) -> bool {
    answer.trim() == CONFIRMATION_WORD
}

/// File name of the cleanup log inside `%LOCALAPPDATA%\LaptopCare`.
pub const LOG_FILE_NAME: &str = "cleanup-log.jsonl";

/// Used when the Recycle Bin capacity cannot be read.
const FALLBACK_CAPACITY_BYTES: u64 = 1024 * 1024 * 1024;

/// What the Recycle Bin can safely take.
///
/// When a file does not fit in the Recycle Bin, Windows deletes it
/// permanently, and a full bin permanently drops its oldest items. To avoid
/// both, a single run moves at most half of the smallest bin capacity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct RecycleBinLimits {
    /// The Recycle Bin is turned off (files would be deleted permanently).
    pub disabled: bool,
    /// Largest single file that may be moved.
    pub max_file_bytes: u64,
    /// Largest total that may be moved in one run.
    pub max_run_bytes: u64,
}

impl RecycleBinLimits {
    pub fn from_capacity(disabled: bool, capacity_bytes: Option<u64>) -> Self {
        let budget = capacity_bytes.unwrap_or(FALLBACK_CAPACITY_BYTES) / 2;
        RecycleBinLimits {
            disabled,
            max_file_bytes: budget,
            max_run_bytes: budget,
        }
    }
}

/// Reads Recycle Bin settings from the registry.
///
/// Disabled when the `NoRecycleFiles` policy is set or `NukeOnDelete` is set
/// globally or for any volume. Capacity is the smallest `MaxCapacity` (MB)
/// over all volumes.
#[cfg(windows)]
pub fn recycle_bin_limits() -> RecycleBinLimits {
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    use winreg::RegKey;

    const POLICY: &str = r"Software\Microsoft\Windows\CurrentVersion\Policies\Explorer";
    const BITBUCKET: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\BitBucket";

    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    let dword = |key: &RegKey, name: &str| key.get_value::<u32, _>(name).ok();

    let mut disabled = [&hkcu, &hklm].iter().any(|root| {
        root.open_subkey(POLICY)
            .ok()
            .and_then(|k| dword(&k, "NoRecycleFiles"))
            == Some(1)
    });
    let mut capacity_mb: Option<u64> = None;
    if let Ok(bitbucket) = hkcu.open_subkey(BITBUCKET) {
        disabled |= dword(&bitbucket, "NukeOnDelete") == Some(1);
        if let Ok(volumes) = bitbucket.open_subkey("Volume") {
            for name in volumes.enum_keys().flatten() {
                let Ok(volume) = volumes.open_subkey(&name) else {
                    continue;
                };
                disabled |= dword(&volume, "NukeOnDelete") == Some(1);
                if let Some(mb) = dword(&volume, "MaxCapacity") {
                    let mb = u64::from(mb);
                    capacity_mb = Some(capacity_mb.map_or(mb, |c| c.min(mb)));
                }
            }
        }
    }
    RecycleBinLimits::from_capacity(disabled, capacity_mb.map(|mb| mb * 1024 * 1024))
}

#[cfg(not(windows))]
pub fn recycle_bin_limits() -> RecycleBinLimits {
    RecycleBinLimits::from_capacity(false, None)
}

/// What happened to one file.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "result", content = "detail", rename_all = "snake_case")]
pub enum Outcome {
    Moved,
    Skipped(String),
    Failed(String),
}

/// One line of the JSON Lines log.
#[derive(Debug, Serialize)]
pub struct LogEntry<'a> {
    pub timestamp: DateTime<Local>,
    pub path: &'a Path,
    pub size: u64,
    pub score: u32,
    #[serde(flatten)]
    pub outcome: &'a Outcome,
}

#[derive(Debug, Default, Serialize)]
pub struct ApplySummary {
    pub moved: Tally,
    pub skipped: Tally,
    pub failed: Tally,
    pub log_path: Option<PathBuf>,
}

/// Verifies, immediately before moving, that `item` may still be moved.
pub fn precheck(item: &Item, allowlist: &Allowlist) -> Result<(), String> {
    if item.score.class != Class::Safe {
        return Err(format!(
            "clasa este „{}”, nu „sigur”",
            item.score.class.label()
        ));
    }
    let path = &item.file.path;
    allowlist
        .check_deletable(path)
        .map_err(|e| format!("refuzat de protecție: {e}"))?;
    let meta = std::fs::symlink_metadata(path).map_err(|_| "fișierul nu mai există".to_string())?;
    if is_link(&meta) || !meta.is_file() {
        return Err("nu mai este un fișier obișnuit".into());
    }
    let modified = meta.modified().ok().map(DateTime::<Local>::from);
    if meta.len() != item.file.size || modified != item.file.modified {
        return Err("fișierul s-a modificat după scanare".into());
    }
    match lock_state(path) {
        LockState::Free => Ok(()),
        LockState::Locked => Err("fișierul este folosit de alt program".into()),
        _ => Err("nu se poate verifica dacă fișierul este folosit".into()),
    }
}

/// Moves every safe item of `plan` with `move_to_bin`, logging each attempt
/// to `log`. `move_to_bin` is `trash::delete` in production and a fake in tests.
pub fn apply(
    plan: &Plan,
    allowlist: &Allowlist,
    limits: RecycleBinLimits,
    log: &mut dyn std::io::Write,
    mut move_to_bin: impl FnMut(&Path) -> Result<(), String>,
) -> ApplySummary {
    let mut summary = ApplySummary::default();
    let mut budget = limits.max_run_bytes;
    for item in plan.safe_items() {
        let size = item.file.size;
        let outcome = if limits.disabled {
            Outcome::Skipped("Coșul de reciclare este dezactivat".into())
        } else if size > limits.max_file_bytes {
            Outcome::Skipped("prea mare pentru Coșul de reciclare".into())
        } else if size > budget {
            Outcome::Skipped("limita Coșului de reciclare pentru o rulare a fost atinsă".into())
        } else {
            match precheck(item, allowlist) {
                Err(reason) => Outcome::Skipped(reason),
                Ok(()) => match move_to_bin(&item.file.path) {
                    Ok(()) => {
                        budget -= size;
                        Outcome::Moved
                    }
                    Err(e) => Outcome::Failed(e),
                },
            }
        };
        match &outcome {
            Outcome::Moved => summary.moved.add(size),
            Outcome::Skipped(_) => summary.skipped.add(size),
            Outcome::Failed(_) => summary.failed.add(size),
        }
        let entry = LogEntry {
            timestamp: Local::now(),
            path: &item.file.path,
            size,
            score: item.score.points,
            outcome: &outcome,
        };
        if let Ok(line) = serde_json::to_string(&entry) {
            let _ = writeln!(log, "{line}");
        }
    }
    summary
}

/// Production entry point: appends to the log in the LaptopCare folder and
/// moves files with `trash::delete` (Recycle Bin, never permanent).
pub fn apply_to_recycle_bin(plan: &Plan, allowlist: &Allowlist) -> Result<ApplySummary> {
    let log_path = crate::paths::app_data_dir()
        .context("nu pot crea folderul LaptopCare")?
        .join(LOG_FILE_NAME);
    let mut log = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_path)
        .with_context(|| format!("nu pot scrie jurnalul {}", log_path.display()))?;
    let limits = recycle_bin_limits();
    let mut summary = apply(plan, allowlist, limits, &mut log, |path| {
        trash::delete(path).map_err(|e| e.to_string())
    });
    log.flush()?;
    summary.log_path = Some(log_path);
    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cleanup::{build_plan, Plan};
    use crate::config::Scoring;
    use crate::paths::{Category, ScanRoot};
    use chrono::Duration;

    const GENERATED: &str = "a8f3k2q9z7x1w4m6";

    /// Temp folder with one safe file (all four signals, using a "now" in
    /// the future so the file counts as old) and one review file (40 + 15).
    fn setup() -> (tempfile::TempDir, Allowlist, Plan) {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(format!("{GENERATED}.tmp")), b"0123456789").unwrap();
        std::fs::write(dir.path().join("notes.txt"), b"abc").unwrap();
        let allowlist = Allowlist::new(
            vec![ScanRoot {
                path: dir.path().to_path_buf(),
                category: Category::UserTemp,
            }],
            vec![],
        );
        let future = Local::now() + Duration::days(200);
        let plan = build_plan(&allowlist, &[], &Scoring::default(), future);
        assert_eq!(plan.safe_total().count, 1, "{plan:#?}");
        (dir, allowlist, plan)
    }

    fn limits() -> RecycleBinLimits {
        RecycleBinLimits::from_capacity(false, Some(1024 * 1024))
    }

    #[test]
    fn confirmation_requires_exactly_da() {
        assert!(is_confirmed("DA"));
        assert!(is_confirmed("  DA\r\n"));
        for no in ["", "da", "Da", "D A", "DA!", "yes", "NU"] {
            assert!(!is_confirmed(no), "{no:?}");
        }
    }

    #[test]
    fn moves_only_safe_items_and_logs_them() {
        let (_dir, allowlist, plan) = setup();
        let mut log = Vec::new();
        let mut moved = Vec::new();
        let summary = apply(&plan, &allowlist, limits(), &mut log, |p| {
            moved.push(p.to_path_buf());
            Ok(())
        });
        assert_eq!(moved.len(), 1);
        assert!(moved[0].ends_with(format!("{GENERATED}.tmp")));
        assert_eq!(
            summary.moved,
            Tally {
                count: 1,
                bytes: 10
            }
        );
        let log = String::from_utf8(log).unwrap();
        let line: serde_json::Value = serde_json::from_str(log.lines().next().unwrap()).unwrap();
        assert_eq!(line["result"], "moved");
        assert_eq!(line["size"], 10);
        assert_eq!(line["score"], 85);
        assert!(line["timestamp"].is_string() && line["path"].is_string());
    }

    #[test]
    fn disabled_recycle_bin_moves_nothing() {
        let (_dir, allowlist, plan) = setup();
        let summary = apply(
            &plan,
            &allowlist,
            RecycleBinLimits::from_capacity(true, Some(1 << 30)),
            &mut Vec::new(),
            |_| panic!("must not move anything"),
        );
        assert_eq!(summary.moved.count, 0);
        assert_eq!(summary.skipped.count, 1);
    }

    #[test]
    fn files_larger_than_bin_budget_are_skipped() {
        let (_dir, allowlist, plan) = setup();
        let tiny = RecycleBinLimits::from_capacity(false, Some(8)); // budget 4 bytes
        let summary = apply(&plan, &allowlist, tiny, &mut Vec::new(), |_| {
            panic!("must not move anything")
        });
        assert_eq!(summary.skipped.count, 1);
    }

    #[test]
    fn changed_file_is_skipped() {
        let (dir, allowlist, plan) = setup();
        std::fs::write(
            dir.path().join(format!("{GENERATED}.tmp")),
            b"changed!!!!!!",
        )
        .unwrap();
        let summary = apply(&plan, &allowlist, limits(), &mut Vec::new(), |_| {
            panic!("must not move a changed file")
        });
        assert_eq!(summary.skipped.count, 1);
    }

    #[test]
    fn guard_is_rechecked_before_moving() {
        let (_dir, _allowlist, plan) = setup();
        // A different allowlist that no longer covers the folder.
        let other = Allowlist::new(vec![], vec![]);
        let summary = apply(&plan, &other, limits(), &mut Vec::new(), |_| {
            panic!("must not move a file outside the allowlist")
        });
        assert_eq!(summary.skipped.count, 1);
    }

    #[test]
    fn mover_errors_are_reported_not_fatal() {
        let (_dir, allowlist, plan) = setup();
        let mut log = Vec::new();
        let summary = apply(
            &plan,
            &allowlist,
            limits(),
            &mut log,
            |_| Err("boom".into()),
        );
        assert_eq!(summary.failed.count, 1);
        assert!(String::from_utf8(log).unwrap().contains("boom"));
    }
}
