//! Opt-in test against the real Windows Recycle Bin.
//!
//! Ignored by default because it touches the user's Recycle Bin. It only
//! uses a file it creates itself, checks that the file landed in the
//! Recycle Bin (not permanently deleted), then restores it.
//!
//! Run with: `cargo test --test recycle_bin -- --ignored`

#![cfg(windows)]

use chrono::{Duration, Local};
use laptopcare::cleanup::actions::{apply, RecycleBinLimits};
use laptopcare::cleanup::build_plan;
use laptopcare::config::Scoring;
use laptopcare::paths::{Allowlist, Category, ScanRoot};

#[test]
#[ignore = "touches the real Recycle Bin"]
fn safe_file_goes_to_recycle_bin_and_can_be_restored() {
    let dir = tempfile::tempdir().unwrap();
    let name = format!("lc{}q7w9z2x5v8.tmp", std::process::id());
    let file = dir.path().join(&name);
    std::fs::write(&file, b"laptopcare recycle bin test").unwrap();

    let allowlist = Allowlist::new(
        vec![ScanRoot {
            path: dir.path().to_path_buf(),
            category: Category::UserTemp,
        }],
        vec![],
    );
    // Score as if 200 days later so the file counts as old -> "safe".
    let plan = build_plan(
        &allowlist,
        &[],
        &Scoring::default(),
        Local::now() + Duration::days(200),
    );
    assert_eq!(plan.safe_total().count, 1, "{plan:#?}");

    let limits = RecycleBinLimits::from_capacity(false, Some(1 << 30));
    let mut log = Vec::new();
    let summary = apply(&plan, &allowlist, limits, &mut log, |p| {
        trash::delete(p).map_err(|e| e.to_string())
    });
    assert_eq!(summary.moved.count, 1, "{}", String::from_utf8_lossy(&log));
    assert!(!file.exists(), "file should have left its folder");

    let in_bin: Vec<_> = trash::os_limited::list()
        .unwrap()
        .into_iter()
        .filter(|item| item.name == name.as_str())
        .collect();
    assert_eq!(in_bin.len(), 1, "file must be in the Recycle Bin, not gone");

    trash::os_limited::restore_all(in_bin).unwrap();
    assert!(
        file.exists(),
        "file should be restored from the Recycle Bin"
    );
}
