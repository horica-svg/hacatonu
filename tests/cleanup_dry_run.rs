//! Integration tests for `cleanup` in dry-run mode, on a temporary folder.
//!
//! Nothing here moves anything to the Recycle Bin: every test asserts that the
//! file tree is byte-for-byte identical (paths, sizes, modified times) after
//! the run.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime};

use chrono::Local;
use laptopcare::cleanup::scoring::Class;
use laptopcare::cleanup::{build_plan, user_path_roots};
use laptopcare::config::Scoring;
use laptopcare::paths::{Allowlist, Category, ScanRoot};

const DAY: Duration = Duration::from_secs(86_400);

fn write(path: &Path, bytes: usize, age: Duration) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, vec![b'x'; bytes]).unwrap();
    File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(SystemTime::now() - age)
        .unwrap();
}

/// (size, modified) of every file under `root`, without following links.
fn snapshot(root: &Path) -> BTreeMap<PathBuf, (u64, SystemTime)> {
    let mut out = BTreeMap::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(&dir).unwrap().flatten() {
            let meta = fs::symlink_metadata(entry.path()).unwrap();
            if meta.file_type().is_symlink() {
                continue;
            }
            if meta.is_dir() {
                stack.push(entry.path());
            } else {
                out.insert(entry.path(), (meta.len(), meta.modified().unwrap()));
            }
        }
    }
    out
}

#[cfg(windows)]
fn junction(link: &Path, target: &Path) {
    let ok = Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(link)
        .arg(target)
        .stdout(Stdio::null())
        .status()
        .unwrap()
        .success();
    assert!(ok, "mklink /J failed");
}

#[cfg(not(windows))]
fn junction(link: &Path, target: &Path) {
    std::os::unix::fs::symlink(target, link).unwrap();
}

/// Builds a fake machine layout under `base`.
///
/// ```text
/// base/Temp/a8f3k2q9z7x1w4m6.tmp      old + temp ext + generated  -> safe (85)
/// base/Temp/sub/3f2a...a91.etl        old + temp ext + generated  -> safe (85)
/// base/Temp/old.log                   old + temp ext              -> safe (75)
/// base/Temp/setup.log                 new + temp ext              -> review (60)
/// base/Temp/notes.txt                 new                         -> keep (40)
/// base/Temp/raport.docx, backup.zip   protected                   -> excluded
/// base/Temp/link -> base/Outside      junction                    -> never followed
/// base/Outside/z9y8x7w6v5u4t3s2.tmp   only reachable via the link
/// base/User/Documents/q1w2e3r4t5y6u7i8.tmp  --path folder         -> list only
/// ```
fn layout(base: &Path) {
    let temp = base.join("Temp");
    write(&temp.join("a8f3k2q9z7x1w4m6.tmp"), 4000, 120 * DAY);
    write(
        &temp.join("sub/3f2a9c1e7b4d4e8a9f610c2b5d7e8a91.etl"),
        3000,
        200 * DAY,
    );
    write(&temp.join("old.log"), 1500, 120 * DAY);
    write(&temp.join("setup.log"), 2000, DAY);
    write(&temp.join("notes.txt"), 1000, DAY);
    write(&temp.join("raport.docx"), 9000, 400 * DAY);
    write(&temp.join("backup.zip"), 8000, 400 * DAY);
    write(&base.join("Outside/z9y8x7w6v5u4t3s2.tmp"), 7000, 400 * DAY);
    junction(&temp.join("link"), &base.join("Outside"));
    write(
        &base.join("User/Documents/q1w2e3r4t5y6u7i8.tmp"),
        500,
        400 * DAY,
    );
}

#[test]
fn dry_run_scores_files_and_changes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path();
    layout(base);
    let before = snapshot(base);

    let allowlist = Allowlist::new(
        vec![ScanRoot {
            path: base.join("Temp"),
            category: Category::UserTemp,
        }],
        vec![base.join("User/Documents")],
    );
    let user_roots = user_path_roots(&[base.join("User/Documents")]).unwrap();
    let plan = build_plan(&allowlist, &user_roots, &Scoring::default(), Local::now());

    let class_of = |name: &str| {
        plan.items
            .iter()
            .find(|i| i.file.name == name)
            .map(|i| (i.score.class, i.score.points))
    };
    assert_eq!(class_of("a8f3k2q9z7x1w4m6.tmp"), Some((Class::Safe, 85)));
    assert_eq!(
        class_of("3f2a9c1e7b4d4e8a9f610c2b5d7e8a91.etl"),
        Some((Class::Safe, 85))
    );
    assert_eq!(class_of("old.log"), Some((Class::Safe, 75)));
    assert_eq!(class_of("setup.log"), Some((Class::Review, 60)));
    assert_eq!(class_of("notes.txt"), Some((Class::Keep, 40)));
    assert_eq!(
        class_of("q1w2e3r4t5y6u7i8.tmp"),
        Some((Class::ListOnly, 45))
    );
    // Excluded files are not listed at all, only counted.
    assert_eq!(class_of("raport.docx"), None);
    assert_eq!(class_of("backup.zip"), None);
    assert_eq!(plan.excluded.count, 2);
    // The junction is skipped and its target never reached.
    assert_eq!(class_of("z9y8x7w6v5u4t3s2.tmp"), None);
    assert_eq!(plan.skipped_links, 1);

    // Sorted by size, largest first.
    assert!(plan
        .items
        .windows(2)
        .all(|w| w[0].file.size >= w[1].file.size));

    // Totals per category.
    let temp = &plan.totals[&Category::UserTemp];
    assert_eq!((temp.safe.count, temp.safe.bytes), (3, 8500));
    assert_eq!((temp.review.count, temp.review.bytes), (1, 2000));
    assert_eq!((temp.keep.count, temp.keep.bytes), (1, 1000));
    assert_eq!(plan.totals[&Category::UserPath].list_only.count, 1);
    assert_eq!(plan.safe_total().bytes, 8500);
    // Only allowlisted files are deletion candidates.
    assert!(plan
        .safe_items()
        .all(|i| allowlist.check_deletable(&i.file.path).is_ok()));

    assert_eq!(snapshot(base), before, "dry run must not change any file");
}

#[test]
fn guard_rejects_everything_outside_the_allowlist() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path();
    let allowlist = Allowlist::new(
        vec![ScanRoot {
            path: base.join("Temp"),
            category: Category::UserTemp,
        }],
        vec![base.join("User/Documents")],
    );
    assert!(allowlist.check_deletable(&base.join("Temp/a.tmp")).is_ok());
    for path in [
        base.join("Outside/a.tmp"),
        base.join("User/Documents/a.tmp"),
        base.join("Temp/../User/Documents/a.tmp"),
        base.join("Temp"),
        PathBuf::from("Temp/a.tmp"),
    ] {
        assert!(
            allowlist.check_deletable(&path).is_err(),
            "{}",
            path.display()
        );
    }
}

/// Runs the real binary with the well-known folders redirected into `base`.
fn laptopcare(base: &Path, args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_laptopcare"))
        .args(args)
        .env("TEMP", base.join("Temp"))
        .env("TMP", base.join("Temp"))
        .env("LOCALAPPDATA", base.join("Local"))
        .env("SystemRoot", base.join("Windows"))
        .env("USERPROFILE", base.join("User"))
        .env_remove("OneDrive")
        .env_remove("OneDriveCommercial")
        .env_remove("OneDriveConsumer")
        .stdin(Stdio::null())
        .output()
        .unwrap()
}

#[test]
fn binary_dry_run_lists_but_does_not_delete() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path();
    layout(base);
    write(
        &base.join("Local/CrashDumps/app.exe.1234.dmp"),
        6000,
        400 * DAY,
    );
    write(
        &base.join("Windows/SoftwareDistribution/Download/c0ffee11deadbeef2468ace013579bdf"),
        5000,
        400 * DAY,
    );
    let before = snapshot(base);
    let json = base.join("plan.json");

    let docs = base.join("User/Documents");
    let out = laptopcare(
        base,
        &[
            "cleanup",
            "--path",
            docs.to_str().unwrap(),
            "--json",
            json.to_str().unwrap(),
        ],
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "{stdout}\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(stdout.contains("simulare"));
    assert!(stdout.contains("laptopcare cleanup --apply"));

    let plan: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&json).unwrap()).unwrap();
    let class = |name: &str| {
        plan["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|i| i["name"] == name)
            .map(|i| i["class"].as_str().unwrap().to_string())
    };
    assert_eq!(class("a8f3k2q9z7x1w4m6.tmp").as_deref(), Some("safe"));
    assert_eq!(class("q1w2e3r4t5y6u7i8.tmp").as_deref(), Some("list_only"));
    // .dmp in CrashDumps, old: 40 + 20 + 15 = 75, safe ("app.exe.1234" is not a generated name).
    assert_eq!(class("app.exe.1234.dmp").as_deref(), Some("safe"));
    // Hash-named update file without extension: 40 + 15 + 10 = 65, review.
    assert_eq!(
        class("c0ffee11deadbeef2468ace013579bdf").as_deref(),
        Some("review")
    );
    assert_eq!(class("z9y8x7w6v5u4t3s2.tmp"), None, "junction followed");

    fs::remove_file(&json).unwrap();
    assert_eq!(snapshot(base), before, "dry run must not change any file");
}

#[test]
fn binary_apply_without_terminal_or_yes_moves_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path();
    layout(base);
    let before = snapshot(base);

    let out = laptopcare(base, &["cleanup", "--apply"]);
    assert!(
        !out.status.success(),
        "apply must refuse without confirmation"
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("Nu am mutat nimic"), "{stderr}");
    assert_eq!(snapshot(base), before);
}

#[test]
fn binary_rejects_yes_without_apply() {
    let dir = tempfile::tempdir().unwrap();
    let out = laptopcare(dir.path(), &["cleanup", "--yes"]);
    assert!(!out.status.success());
}
