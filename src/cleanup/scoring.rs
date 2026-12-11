//! Safety score: how confident we are that a file is disposable.

use chrono::{DateTime, Duration, Local};
use serde::Serialize;

use crate::cleanup::scanner::{LockState, ScannedFile};
use crate::config::Scoring;
use crate::entropy::name_entropy;

/// Outcome for one file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Class {
    /// Score ≥ `safe_min`: the only class that is ever moved to the Recycle Bin.
    Safe,
    /// `review_min` ≤ score < `safe_min`: shown, never deleted automatically.
    Review,
    /// Score < `review_min`.
    Keep,
    /// Found in a folder passed with `--path`: listed only.
    ListOnly,
    /// Protected extension (documents, archives, databases): excluded completely.
    Excluded,
    /// Open in another process: skipped.
    Locked,
    /// Lock state could not be confirmed (e.g. access denied): skipped.
    NoAccess,
}

impl Class {
    pub fn label(self) -> &'static str {
        match self {
            Class::Safe => "sigur",
            Class::Review => "de verificat",
            Class::Keep => "păstrat",
            Class::ListOnly => "doar listare",
            Class::Excluded => "exclus",
            Class::Locked => "în uz",
            Class::NoAccess => "fără acces",
        }
    }
}

/// Why points were awarded (shown in JSON output).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    KnownLocation,
    TempExtension,
    OldFile,
    GeneratedName,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Score {
    pub points: u32,
    pub class: Class,
    pub reasons: Vec<Reason>,
}

/// Inputs to the score, independent of the file system (easy to test).
#[derive(Debug, Clone)]
pub struct Facts<'a> {
    pub name: &'a str,
    pub extension: Option<&'a str>,
    pub modified: Option<DateTime<Local>>,
    /// In an allowlisted cache/temp location (false for `--path` folders).
    pub in_known_location: bool,
    /// `None` when not checked.
    pub lock: Option<LockState>,
}

impl<'a> Facts<'a> {
    pub fn from_file(file: &'a ScannedFile, lock: Option<LockState>) -> Self {
        Facts {
            name: &file.name,
            extension: file.extension.as_deref(),
            modified: file.modified,
            in_known_location: file.category.is_cleanable(),
            lock,
        }
    }
}

/// Computes points and class. Excluded extensions win over everything;
/// a locked file is skipped whatever its score.
pub fn score(facts: &Facts<'_>, cfg: &Scoring, now: DateTime<Local>) -> Score {
    if facts
        .extension
        .is_some_and(|ext| cfg.is_excluded_extension(ext))
    {
        return Score {
            points: 0,
            class: Class::Excluded,
            reasons: Vec::new(),
        };
    }

    let mut points = 0u32;
    let mut reasons = Vec::new();
    let mut award = |condition: bool, weight: u32, reason: Reason| {
        if condition && weight > 0 {
            points += weight;
            reasons.push(reason);
        }
    };
    award(
        facts.in_known_location,
        cfg.known_location,
        Reason::KnownLocation,
    );
    award(
        facts.extension.is_some_and(|e| cfg.is_temp_extension(e)),
        cfg.temp_extension,
        Reason::TempExtension,
    );
    // Files without a readable modified time are never considered old.
    award(
        facts
            .modified
            .is_some_and(|m| now - m > Duration::days(cfg.old_after_days)),
        cfg.old_file,
        Reason::OldFile,
    );
    award(
        name_entropy(facts.name) > cfg.entropy_threshold,
        cfg.generated_name,
        Reason::GeneratedName,
    );
    let points = points.min(100);

    let class = if facts.lock == Some(LockState::Locked) {
        Class::Locked
    } else if matches!(facts.lock, Some(LockState::NoAccess | LockState::Unknown)) {
        Class::NoAccess
    } else if !facts.in_known_location {
        Class::ListOnly
    } else if points >= cfg.safe_min {
        Class::Safe
    } else if points >= cfg.review_min {
        Class::Review
    } else {
        Class::Keep
    };
    Score {
        points,
        class,
        reasons,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GENERATED: &str = "a8f3k2q9z7x1w4m6";

    fn facts<'a>(name: &'a str, ext: Option<&'a str>, age_days: i64, known: bool) -> Facts<'a> {
        Facts {
            name,
            extension: ext,
            modified: Some(Local::now() - Duration::days(age_days)),
            in_known_location: known,
            lock: None,
        }
    }

    fn s(f: &Facts<'_>) -> Score {
        score(f, &Scoring::default(), Local::now())
    }

    #[test]
    fn all_signals_reach_safe() {
        let r = s(&facts(&format!("{GENERATED}.tmp"), Some(".tmp"), 120, true));
        assert_eq!(r.points, 85);
        assert_eq!(r.class, Class::Safe);
        assert_eq!(r.reasons.len(), 4);
    }

    #[test]
    fn old_temp_file_in_known_location_is_safe_by_default() {
        // 40 + 20 + 15 = 75: exactly safe_min, so safe.
        let r = s(&facts("setup.log", Some(".log"), 120, true));
        assert_eq!((r.points, r.class), (75, Class::Safe));
        // 40 + 15 + 10 = 65 without a temp extension: review.
        let r = s(&facts("a8f3k2q9z7x1w4m6", None, 120, true));
        assert_eq!((r.points, r.class), (65, Class::Review));
        // 40 + 20 = 60: review.
        let r = s(&facts("setup.log", Some(".log"), 1, true));
        assert_eq!((r.points, r.class), (60, Class::Review));
        // 40 only: keep.
        let r = s(&facts("data_0", None, 1, true));
        assert_eq!((r.points, r.class), (40, Class::Keep));
    }

    #[test]
    fn boundaries_are_inclusive() {
        let cfg = Scoring {
            known_location: 50,
            temp_extension: 30,
            ..Scoring::default()
        };
        let f = facts("x.tmp", Some(".tmp"), 1, true);
        assert_eq!(score(&f, &cfg, Local::now()).points, 80);
        assert_eq!(score(&f, &cfg, Local::now()).class, Class::Safe);
        let f = facts("x", None, 1, true);
        assert_eq!(score(&f, &cfg, Local::now()).class, Class::Review); // exactly 50
    }

    #[test]
    fn age_must_exceed_threshold() {
        let r = s(&facts("x.tmp", Some(".tmp"), 89, true));
        assert!(!r.reasons.contains(&Reason::OldFile));
        let r = s(&facts("x.tmp", Some(".tmp"), 91, true));
        assert!(r.reasons.contains(&Reason::OldFile));
        let mut f = facts("x.tmp", Some(".tmp"), 400, true);
        f.modified = None;
        assert!(!s(&f).reasons.contains(&Reason::OldFile));
    }

    #[test]
    fn protected_extensions_are_excluded_even_in_temp() {
        for ext in [
            ".docx", ".xlsx", ".pdf", ".pptx", ".pst", ".kdbx", ".psd", ".zip",
        ] {
            let r = s(&facts(GENERATED, Some(ext), 400, true));
            assert_eq!((r.class, r.points), (Class::Excluded, 0), "{ext}");
        }
    }

    #[test]
    fn locked_files_are_skipped() {
        let name = format!("{GENERATED}.tmp");
        let mut f = facts(&name, Some(".tmp"), 120, true);
        f.lock = Some(LockState::Locked);
        assert_eq!(s(&f).class, Class::Locked);
        f.lock = Some(LockState::NoAccess);
        assert_eq!(s(&f).class, Class::NoAccess);
        f.lock = Some(LockState::Unknown);
        assert_eq!(s(&f).class, Class::NoAccess);
        f.lock = Some(LockState::Free);
        assert_eq!(s(&f).class, Class::Safe);
    }

    #[test]
    fn user_paths_are_list_only() {
        let r = s(&facts(
            &format!("{GENERATED}.tmp"),
            Some(".tmp"),
            400,
            false,
        ));
        assert_eq!((r.points, r.class), (45, Class::ListOnly));
    }

    #[test]
    fn score_is_capped_at_100() {
        let cfg = Scoring {
            known_location: 100,
            temp_extension: 100,
            ..Scoring::default()
        };
        let f = facts("x.tmp", Some(".tmp"), 1, true);
        assert_eq!(score(&f, &cfg, Local::now()).points, 100);
    }
}
