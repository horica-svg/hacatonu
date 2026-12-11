//! Cleanup pipeline: scan allowlisted folders, score files, and (only on
//! request) move "safe" files to the Recycle Bin.

pub mod actions;
pub mod scanner;
pub mod scoring;

use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;

use anyhow::{bail, Result};
use chrono::{DateTime, Local};
use serde::Serialize;

use crate::config::Scoring;
use crate::paths::{Allowlist, Category, ScanRoot};
use scanner::{ScanOutcome, ScannedFile};
use scoring::{Class, Facts, Score};

/// One scanned file with its score.
#[derive(Debug, Clone, Serialize)]
pub struct Item {
    #[serde(flatten)]
    pub file: ScannedFile,
    #[serde(flatten)]
    pub score: Score,
}

/// Count and size of files in one class.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct Tally {
    pub count: usize,
    pub bytes: u64,
}

impl Tally {
    pub(crate) fn add(&mut self, bytes: u64) {
        self.count += 1;
        self.bytes += bytes;
    }
}

/// Totals for one category.
#[derive(Debug, Clone, Default, Serialize)]
pub struct CategoryTotals {
    pub safe: Tally,
    pub review: Tally,
    pub keep: Tally,
    pub list_only: Tally,
    pub skipped: Tally,
}

/// The result of a dry run: what would happen, nothing changed.
#[derive(Debug, Serialize)]
pub struct Plan {
    /// Every scored file except excluded ones, largest first.
    pub items: Vec<Item>,
    pub totals: BTreeMap<Category, CategoryTotals>,
    pub excluded: Tally,
    pub skipped_links: usize,
    pub unreadable: usize,
    pub missing_roots: Vec<PathBuf>,
}

impl Plan {
    pub fn safe_items(&self) -> impl Iterator<Item = &Item> {
        self.items.iter().filter(|i| i.score.class == Class::Safe)
    }

    pub fn safe_total(&self) -> Tally {
        self.totals.values().fold(Tally::default(), |mut acc, t| {
            acc.count += t.safe.count;
            acc.bytes += t.safe.bytes;
            acc
        })
    }
}

/// Validates folders given with `--path`: they must exist, be real folders
/// (not links) and are always list-only.
pub fn user_path_roots(paths: &[PathBuf]) -> Result<Vec<ScanRoot>> {
    paths
        .iter()
        .map(|p| {
            let meta = std::fs::symlink_metadata(p);
            match meta {
                Ok(m) if m.is_dir() && !scanner::is_link(&m) => Ok(ScanRoot {
                    path: std::path::absolute(p)?,
                    category: Category::UserPath,
                }),
                Ok(_) => bail!("{} nu este un folder obișnuit", p.display()),
                Err(_) => bail!("folderul {} nu există", p.display()),
            }
        })
        .collect()
}

/// Scans and scores. Never modifies anything.
pub fn build_plan(
    allowlist: &Allowlist,
    user_roots: &[ScanRoot],
    cfg: &Scoring,
    now: DateTime<Local>,
) -> Plan {
    let mut roots: Vec<ScanRoot> = allowlist.roots().to_vec();
    roots.extend(user_roots.iter().cloned());
    let outcome = scanner::scan(&roots);
    plan_from_scan(outcome, allowlist, cfg, now, scanner::lock_state)
}

/// Pure part of [`build_plan`]; the lock check is injected for testing.
pub fn plan_from_scan(
    outcome: ScanOutcome,
    allowlist: &Allowlist,
    cfg: &Scoring,
    now: DateTime<Local>,
    lock_check: impl Fn(&std::path::Path) -> scanner::LockState,
) -> Plan {
    let mut seen = HashSet::new();
    let mut items = Vec::new();
    let mut totals: BTreeMap<Category, CategoryTotals> = BTreeMap::new();
    let mut excluded = Tally::default();

    for mut file in outcome.files {
        // A file reachable from two roots is reported once (first root wins).
        if !seen.insert(file.path.to_string_lossy().to_lowercase()) {
            continue;
        }
        // Belt and braces: anything the guard rejects is list-only.
        if file.category.is_cleanable() && allowlist.check_deletable(&file.path).is_err() {
            file.category = Category::UserPath;
        }
        let mut score = scoring::score(&Facts::from_file(&file, None), cfg, now);
        // The lock check opens a handle, so only do it for deletion candidates.
        if score.class == Class::Safe {
            let lock = lock_check(&file.path);
            score = scoring::score(&Facts::from_file(&file, Some(lock)), cfg, now);
        }
        if score.class == Class::Excluded {
            excluded.add(file.size);
            continue;
        }
        let t = totals.entry(file.category).or_default();
        match score.class {
            Class::Safe => t.safe.add(file.size),
            Class::Review => t.review.add(file.size),
            Class::Keep => t.keep.add(file.size),
            Class::ListOnly => t.list_only.add(file.size),
            Class::Locked | Class::NoAccess => t.skipped.add(file.size),
            Class::Excluded => unreachable!(),
        }
        items.push(Item { file, score });
    }
    items.sort_by_key(|i| std::cmp::Reverse(i.file.size));

    Plan {
        items,
        totals,
        excluded,
        skipped_links: outcome.skipped_links,
        unreadable: outcome.unreadable,
        missing_roots: outcome.missing_roots,
    }
}
