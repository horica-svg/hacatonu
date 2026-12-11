//! Data sent to the web page. Pure functions over library types, so they
//! can be tested without a window.

use serde::Serialize;

use laptopcare::cleanup::actions::ApplySummary;
use laptopcare::cleanup::Plan;
use laptopcare::monitor::Diagnostics;
use laptopcare::report::{count_files, format_bytes, format_duration, render_check};
use laptopcare::rules::{overall, Finding, Severity};

/// Largest safe files listed under "Vezi fișierele".
pub const MAX_LISTED_FILES: usize = 100;

#[derive(Debug, Serialize)]
pub struct CheckView {
    pub overall: Severity,
    pub overall_text: String,
    /// Most severe first.
    pub findings: Vec<Finding>,
    /// Full text report, shown under "Detalii pentru IT".
    pub details: String,
}

pub fn check_view(d: &Diagnostics, findings: Vec<Finding>) -> CheckView {
    let level = overall(&findings);
    let overall_text = match level {
        Severity::Ok => "Laptopul este în stare bună.",
        Severity::Info => "Laptopul este în stare bună. Ai mai jos câteva sugestii.",
        Severity::Warning => "Câteva lucruri trebuie îmbunătățite. Vezi ce poți face mai jos.",
        Severity::Critical => "Există probleme care trebuie rezolvate cât mai curând.",
    };
    CheckView {
        overall: level,
        overall_text: overall_text.to_string(),
        details: render_check(d, &findings),
        findings,
    }
}

#[derive(Debug, Serialize)]
pub struct CategoryView {
    pub label: String,
    /// "Fișiere temporare (utilizator): 1,2 MB (3 fișiere)"
    pub text: String,
}

#[derive(Debug, Serialize)]
pub struct FileView {
    pub path: String,
    pub size_text: String,
}

#[derive(Debug, Serialize)]
pub struct CleanupView {
    pub safe_count: usize,
    pub safe_bytes: u64,
    /// "3 fișiere" / "1 fișier"
    pub safe_count_text: String,
    pub safe_size_text: String,
    pub summary: String,
    /// Only categories with something safe to remove.
    pub categories: Vec<CategoryView>,
    /// Largest safe files first, at most [`MAX_LISTED_FILES`].
    pub files: Vec<FileView>,
    /// "… și încă 20 de fișiere mai mici.", empty when all are listed.
    pub more_text: String,
    /// Files that were found but are not removed automatically.
    pub review_count: usize,
}

pub fn cleanup_view(plan: &Plan) -> CleanupView {
    let safe = plan.safe_total();
    let summary = if safe.count == 0 {
        "Nu am găsit fișiere care pot fi eliminate în siguranță. Nu este nevoie de nimic acum."
            .to_string()
    } else {
        format!(
            "Poți elibera în siguranță {} ({}).",
            format_bytes(safe.bytes),
            count_files(safe.count)
        )
    };
    let categories = plan
        .totals
        .iter()
        .filter(|(c, t)| c.is_cleanable() && t.safe.count > 0)
        .map(|(c, t)| CategoryView {
            label: c.label().to_string(),
            text: format!(
                "{}: {} ({})",
                c.label(),
                format_bytes(t.safe.bytes),
                count_files(t.safe.count)
            ),
        })
        .collect();
    let files: Vec<FileView> = plan
        .safe_items()
        .take(MAX_LISTED_FILES)
        .map(|i| FileView {
            path: i.file.path.display().to_string(),
            size_text: format_bytes(i.file.size),
        })
        .collect();
    let more = safe.count.saturating_sub(files.len());
    CleanupView {
        safe_count: safe.count,
        safe_bytes: safe.bytes,
        safe_count_text: count_files(safe.count),
        safe_size_text: format_bytes(safe.bytes),
        summary,
        categories,
        more_text: if more > 0 {
            format!("… și încă {} mai mici.", count_files(more))
        } else {
            String::new()
        },
        files,
        review_count: plan.totals.values().map(|t| t.review.count).sum(),
    }
}

#[derive(Debug, Serialize)]
pub struct ApplyView {
    pub moved_count: usize,
    pub message: String,
    pub log_path: Option<String>,
}

pub fn apply_view(s: &ApplySummary) -> ApplyView {
    let mut message = format!(
        "Am mutat în Coșul de reciclare: {} ({}).",
        count_files(s.moved.count),
        format_bytes(s.moved.bytes)
    );
    if s.skipped.count > 0 {
        message.push_str(&format!(
            " Sărite din motive de siguranță (de exemplu erau folosite de un program): {}.",
            count_files(s.skipped.count)
        ));
    }
    if s.failed.count > 0 {
        message.push_str(&format!(
            " Nu au putut fi mutate: {}.",
            count_files(s.failed.count)
        ));
    }
    message.push_str(" Le poți recupera oricând din Coșul de reciclare.");
    ApplyView {
        moved_count: s.moved.count,
        message,
        log_path: s.log_path.as_ref().map(|p| p.display().to_string()),
    }
}

#[derive(Debug, Serialize)]
pub struct RestartView {
    pub needed: bool,
    pub message: String,
}

pub fn restart_view(
    uptime_seconds: Option<u64>,
    pending: Option<bool>,
    needed: bool,
) -> RestartView {
    let uptime = uptime_seconds
        .map(|s| format!("Laptopul este pornit de {}. ", format_duration(s)))
        .unwrap_or_default();
    let message = if needed {
        let reason = if pending == Some(true) {
            "Windows are actualizări care așteaptă o repornire. "
        } else {
            ""
        };
        format!(
            "{uptime}{reason}Este recomandat să repornești laptopul: salvează-ți lucrul și alege \
             Start → Pornire/Oprire → Repornire. „Închidere” nu este suficientă."
        )
    } else {
        format!("{uptime}Nu este nevoie de repornire acum.")
    };
    RestartView { needed, message }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{Duration, Local};
    use laptopcare::cleanup::build_plan;
    use laptopcare::config::Scoring;
    use laptopcare::paths::{Allowlist, Category, ScanRoot};

    #[test]
    fn cleanup_view_summarises_safe_files_only() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a8f3k2q9z7x1w4m6.tmp"), vec![0u8; 2048]).unwrap();
        std::fs::write(dir.path().join("readme.txt"), b"x").unwrap();
        let allowlist = Allowlist::new(
            vec![ScanRoot {
                path: dir.path().to_path_buf(),
                category: Category::UserTemp,
            }],
            vec![],
        );
        let plan = build_plan(
            &allowlist,
            &[],
            &Scoring::default(),
            Local::now() + Duration::days(200),
        );
        let v = cleanup_view(&plan);
        assert_eq!((v.safe_count, v.safe_bytes), (1, 2048));
        assert_eq!(v.summary, "Poți elibera în siguranță 2,0 KB (1 fișier).");
        assert_eq!(v.safe_count_text, "1 fișier");
        assert_eq!(v.more_text, "");
        assert_eq!(v.categories.len(), 1);
        assert_eq!(v.files.len(), 1);
        assert_eq!(v.review_count, 1); // readme.txt: 40 + 15
    }

    #[test]
    fn empty_plan_says_nothing_to_do() {
        let dir = tempfile::tempdir().unwrap();
        let allowlist = Allowlist::new(
            vec![ScanRoot {
                path: dir.path().to_path_buf(),
                category: Category::UserTemp,
            }],
            vec![],
        );
        let v = cleanup_view(&build_plan(
            &allowlist,
            &[],
            &Scoring::default(),
            Local::now(),
        ));
        assert_eq!(v.safe_count, 0);
        assert!(v.summary.starts_with("Nu am găsit"));
    }

    #[test]
    fn check_view_overall_text_follows_severity() {
        let v = check_view(&Diagnostics::default(), vec![]);
        assert_eq!(v.overall, Severity::Ok);
        assert!(v.overall_text.contains("stare bună"));
        assert!(v.details.contains("necunoscut"));
    }

    #[test]
    fn restart_message_never_says_shut_down() {
        for (needed, pending) in [(true, Some(true)), (true, None), (false, Some(false))] {
            let v = restart_view(Some(9 * 86_400), pending, needed);
            assert!(
                !v.message.to_lowercase().contains("oprește"),
                "{}",
                v.message
            );
            assert_eq!(v.needed, needed);
        }
        assert!(restart_view(None, Some(true), true)
            .message
            .contains("actualizări"));
    }
}
