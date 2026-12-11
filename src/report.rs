//! Text (Romanian) and JSON output.

use std::fmt::Write as _;
use std::path::Path;

use anyhow::{Context, Result};
use serde::Serialize;

use crate::cleanup::actions::ApplySummary;
use crate::cleanup::scoring::Class;
use crate::cleanup::{Plan, Tally};
use crate::monitor::Diagnostics;
use crate::rules::{overall, Finding, Severity};

/// Text shown for any value that could not be measured.
pub const UNKNOWN: &str = "necunoscut";

/// Full machine-readable report written by `check --json`.
#[derive(Debug, Serialize)]
pub struct CheckReport<'a> {
    pub tool: &'static str,
    pub version: &'static str,
    pub overall: Severity,
    pub diagnostics: &'a Diagnostics,
    pub findings: &'a [Finding],
}

impl<'a> CheckReport<'a> {
    pub fn new(diagnostics: &'a Diagnostics, findings: &'a [Finding]) -> Self {
        Self {
            tool: "laptopcare",
            version: env!("CARGO_PKG_VERSION"),
            overall: overall(findings),
            diagnostics,
            findings,
        }
    }
}

/// Writes any serializable value as pretty JSON.
pub fn write_json<T: Serialize>(value: &T, path: &Path) -> Result<()> {
    let text = serde_json::to_string_pretty(value)?;
    std::fs::write(path, text)
        .with_context(|| format!("nu pot scrie fișierul JSON {}", path.display()))
}

/// "12,3 GB" style sizes (binary units, as Windows Explorer shows them).
pub fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", UNITS[unit]).replace('.', ",")
    }
}

/// Romanian count of files: "1 fișier", "5 fișiere", "20 de fișiere".
pub fn count_files(n: usize) -> String {
    match n {
        1 => "1 fișier".to_string(),
        n if n > 0 && (n % 100 == 0 || n % 100 >= 20) => format!("{n} de fișiere"),
        n => format!("{n} fișiere"),
    }
}

/// "3 zile, 4 ore" / "5 ore, 12 minute".
pub fn format_duration(seconds: u64) -> String {
    let days = seconds / 86_400;
    let hours = (seconds % 86_400) / 3_600;
    let minutes = (seconds % 3_600) / 60;
    let plural = |n: u64, one: &str, many: &str| {
        if n == 1 {
            format!("1 {one}")
        } else {
            format!("{n} {many}")
        }
    };
    if days > 0 {
        format!(
            "{}, {}",
            plural(days, "zi", "zile"),
            plural(hours, "oră", "ore")
        )
    } else if hours > 0 {
        format!(
            "{}, {}",
            plural(hours, "oră", "ore"),
            plural(minutes, "minut", "minute")
        )
    } else {
        plural(minutes, "minut", "minute")
    }
}

fn or_unknown(value: Option<&str>) -> &str {
    value.unwrap_or(UNKNOWN)
}

/// Human-readable summary for `laptopcare check`.
pub fn render_check(d: &Diagnostics, findings: &[Finding]) -> String {
    let mut out = String::new();
    let s = &d.system;
    let _ = writeln!(out, "LaptopCare — verificarea laptopului");
    if let Some(at) = d.collected_at {
        let _ = writeln!(out, "Data: {}", at.format("%d.%m.%Y %H:%M"));
    }
    let _ = writeln!(out);

    let _ = writeln!(out, "Sistem");
    let model = match (&s.manufacturer, &s.model) {
        (Some(m), Some(model)) if model.starts_with(m.as_str()) => model.clone(),
        (Some(m), Some(model)) => format!("{m} {model}"),
        (None, Some(model)) => model.clone(),
        (Some(m), None) => m.clone(),
        (None, None) => UNKNOWN.to_string(),
    };
    let _ = writeln!(out, "  Model:        {model}");
    let os = match (&s.os_name, &s.os_build) {
        (Some(name), Some(build)) => format!("{name} (build {build})"),
        (Some(name), None) => name.clone(),
        _ => UNKNOWN.to_string(),
    };
    let _ = writeln!(out, "  Windows:      {os}");
    let _ = writeln!(out, "  Procesor:     {}", or_unknown(s.cpu_name.as_deref()));
    let ram = match (s.ram_used_bytes, s.ram_total_bytes, s.ram_used_percent()) {
        (Some(used), Some(total), Some(p)) => format!(
            "{} folosiți din {} ({p:.0}%)",
            format_bytes(used),
            format_bytes(total)
        ),
        _ => UNKNOWN.to_string(),
    };
    let _ = writeln!(out, "  Memorie RAM:  {ram}");
    let uptime = match (s.uptime_seconds, s.boot_time) {
        (Some(secs), Some(boot)) => format!(
            "{} (de la {})",
            format_duration(secs),
            boot.format("%d.%m.%Y %H:%M")
        ),
        (Some(secs), None) => format_duration(secs),
        _ => UNKNOWN.to_string(),
    };
    let _ = writeln!(out, "  Pornit de:    {uptime}");
    let reboot = match d.reboot.pending {
        Some(true) => "da",
        Some(false) => "nu",
        None => UNKNOWN,
    };
    let _ = writeln!(out, "  Repornire în așteptare: {reboot}");
    let _ = writeln!(out);

    let _ = writeln!(out, "Stocare");
    if d.disks.is_empty() {
        let _ = writeln!(out, "  Spațiu liber: {UNKNOWN}");
    }
    for disk in &d.disks {
        let free = disk
            .free_percent()
            .map(|p| format!("{p:.0}% liber"))
            .unwrap_or_else(|| UNKNOWN.to_string());
        let _ = writeln!(
            out,
            "  {:<6} {} liberi din {} ({free}){}",
            disk.mount_point,
            format_bytes(disk.available_bytes),
            format_bytes(disk.total_bytes),
            if disk.removable { ", amovibil" } else { "" }
        );
    }
    match &d.storage_health {
        None => {
            let _ = writeln!(out, "  Starea discului: {UNKNOWN}");
        }
        Some(disks) => {
            for disk in disks {
                let wear = disk
                    .wear_percent
                    .map(|w| format!(", uzură {w}%"))
                    .unwrap_or_default();
                let _ = writeln!(
                    out,
                    "  {} ({}): {}{wear}",
                    or_unknown(disk.name.as_deref()),
                    or_unknown(disk.media_type.as_deref()),
                    or_unknown(disk.health_status.as_deref()),
                );
            }
        }
    }
    let _ = writeln!(out);

    let _ = writeln!(out, "Baterie");
    let battery = match (d.battery.present, d.battery.wear_percent()) {
        (Some(false), _) => "nu există baterie".to_string(),
        (_, Some(wear)) => format!(
            "capacitate {} mWh din {} mWh inițial (uzură {wear:.0}%)",
            d.battery.full_charge_capacity_mwh.unwrap_or_default(),
            d.battery.design_capacity_mwh.unwrap_or_default()
        ),
        _ => UNKNOWN.to_string(),
    };
    let _ = writeln!(out, "  {battery}");
    let _ = writeln!(out);

    let e = &d.events;
    let count = |c: Option<u32>| c.map_or_else(|| UNKNOWN.to_string(), |n| n.to_string());
    let _ = writeln!(out, "Stabilitate (ultimele {} de zile)", e.window_days);
    let last = match (e.last_bugcheck_at, &e.last_bugcheck_code) {
        (Some(at), Some(code)) => format!(" (ultimul: {}, cod {code})", at.format("%d.%m.%Y")),
        (Some(at), None) => format!(" (ultimul: {})", at.format("%d.%m.%Y")),
        _ => String::new(),
    };
    let _ = writeln!(
        out,
        "  Blue screen:                {}{last}",
        count(e.bugchecks)
    );
    let _ = writeln!(
        out,
        "  Opriri neașteptate:         {}",
        count(e.unexpected_shutdowns)
    );
    let _ = writeln!(
        out,
        "  Procesor încetinit:         {}",
        count(e.firmware_throttling)
    );
    let _ = writeln!(
        out,
        "  Erori hardware:             {}",
        count(e.hardware_errors)
    );
    let _ = writeln!(
        out,
        "  Erori disc / fișiere:       {}",
        count(e.disk_errors)
    );
    let _ = writeln!(out);

    let _ = writeln!(out, "Temperatură");
    match d.thermal.as_ref().and_then(|t| t.hottest().map(|h| (t, h))) {
        None => {
            let _ = writeln!(out, "  {UNKNOWN}");
        }
        Some((thermal, hottest)) => {
            let limiting = thermal.limiting().count();
            let _ = writeln!(
                out,
                "  Maximă acum: {:.0} °C (zona {}), încetinire termică acum: {}",
                hottest.celsius,
                hottest.name,
                if limiting > 0 { "da" } else { "nu" }
            );
        }
    }
    let _ = writeln!(out);

    if !d.processes.by_memory.is_empty() {
        let _ = writeln!(out, "Procese care folosesc cea mai multă memorie");
        for p in &d.processes.by_memory {
            let _ = writeln!(out, "  {:<32} {:>10}", p.name, format_bytes(p.memory_bytes));
        }
        let _ = writeln!(out);
        let _ = writeln!(out, "Procese care folosesc cel mai mult procesorul");
        for p in &d.processes.by_cpu {
            let cpu = format!("{:.1}%", p.cpu_percent).replace('.', ",");
            let _ = writeln!(out, "  {:<32} {cpu:>10}", p.name);
        }
        let _ = writeln!(out);
    }

    let enabled = d.startup_items.iter().filter(|i| i.is_enabled()).count();
    let _ = writeln!(
        out,
        "Programe la pornire: {enabled} active ({} în total)",
        d.startup_items.len()
    );
    for item in &d.startup_items {
        let state = if item.is_enabled() {
            ""
        } else {
            " [dezactivat]"
        };
        let _ = writeln!(out, "  {} — {}{state}", item.name, item.source);
    }
    let _ = writeln!(out);

    let _ = writeln!(out, "Rezultat general: {}", overall(findings).label());
    let _ = writeln!(out);
    for f in findings {
        let _ = writeln!(out, "[{}] {}", f.severity.label(), f.title);
        if !f.explanation.is_empty() {
            let _ = writeln!(out, "    {}", f.explanation);
        }
        if !f.action.is_empty() {
            let _ = writeln!(out, "    Ce poți face: {}", f.action);
        }
    }
    out
}

/// Number of rows shown by `cleanup` without `--all`.
pub const DEFAULT_ROWS: usize = 30;

/// Shortens long paths from the left so the table stays readable.
fn shorten(path: &str, max: usize) -> String {
    let count = path.chars().count();
    if count <= max {
        return path.to_string();
    }
    let tail: String = path.chars().skip(count - (max - 1)).collect();
    format!("…{tail}")
}

fn tally(t: Tally) -> String {
    format!("{}, {}", count_files(t.count), format_bytes(t.bytes))
}

/// Table and totals for `laptopcare cleanup` (dry run).
pub fn render_cleanup(plan: &Plan, all_rows: bool, user_paths: bool) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "LaptopCare — curățare (simulare: nu se șterge nimic)");
    let _ = writeln!(out);

    let rows = if all_rows {
        plan.items.len()
    } else {
        DEFAULT_ROWS.min(plan.items.len())
    };
    if plan.items.is_empty() {
        let _ = writeln!(out, "Nu am găsit fișiere în locațiile verificate.");
    } else {
        let _ = writeln!(
            out,
            "{:>10}  {:>4}  {:<13} {:<16} Fișier",
            "Mărime", "Scor", "Clasă", "Categorie"
        );
        for item in &plan.items[..rows] {
            let _ = writeln!(
                out,
                "{:>10}  {:>4}  {:<13} {:<16} {}",
                format_bytes(item.file.size),
                item.score.points,
                item.score.class.label(),
                item.file.category.short_label(),
                shorten(&item.file.path.display().to_string(), 70)
            );
        }
        if rows < plan.items.len() {
            let _ = writeln!(
                out,
                "… și încă {} mai mici (folosește --all pentru lista completă).",
                count_files(plan.items.len() - rows)
            );
        }
    }
    let _ = writeln!(out);

    let _ = writeln!(out, "Total pe categorii");
    for (category, t) in &plan.totals {
        let _ = writeln!(out, "  {}", category.label());
        if category.is_cleanable() {
            let _ = writeln!(out, "    sigur (se poate elibera): {}", tally(t.safe));
            let _ = writeln!(out, "    de verificat:             {}", tally(t.review));
            let _ = writeln!(out, "    păstrat:                  {}", tally(t.keep));
            if t.skipped.count > 0 {
                let _ = writeln!(out, "    în uz / fără acces:       {}", tally(t.skipped));
            }
        } else {
            let _ = writeln!(out, "    doar listare:             {}", tally(t.list_only));
        }
    }
    if plan.excluded.count > 0 {
        let _ = writeln!(
            out,
            "  Documente, arhive și baze de date (excluse complet): {}",
            tally(plan.excluded)
        );
    }
    if plan.skipped_links > 0 {
        let _ = writeln!(
            out,
            "  Scurtături / legături ignorate (nu sunt urmate): {}",
            plan.skipped_links
        );
    }
    if plan.unreadable > 0 {
        let _ = writeln!(
            out,
            "  Elemente care nu au putut fi citite: {}",
            plan.unreadable
        );
    }
    let _ = writeln!(out);

    let safe = plan.safe_total();
    let _ = writeln!(
        out,
        "Spațiu care poate fi eliberat în siguranță: {} ({}).",
        format_bytes(safe.bytes),
        count_files(safe.count)
    );
    if user_paths {
        let _ = writeln!(
            out,
            "Fișierele din folderele date cu --path sunt doar listate și nu vor fi șterse."
        );
    }
    if safe.count > 0 {
        let _ = writeln!(
            out,
            "Pentru a le muta în Coșul de reciclare, rulează: laptopcare cleanup --apply"
        );
    }
    let review: usize = plan
        .items
        .iter()
        .filter(|i| i.score.class == Class::Review)
        .count();
    if review > 0 {
        let _ = writeln!(
            out,
            "Fișierele „de verificat” ({review}) nu sunt șterse automat."
        );
    }
    out
}

/// Result of `laptopcare cleanup --apply`.
pub fn render_apply(summary: &ApplySummary) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "Mutate în Coșul de reciclare: {}",
        tally(summary.moved)
    );
    if summary.skipped.count > 0 {
        let _ = writeln!(
            out,
            "Sărite (verificare de siguranță): {}",
            tally(summary.skipped)
        );
    }
    if summary.failed.count > 0 {
        let _ = writeln!(out, "Nu au putut fi mutate: {}", tally(summary.failed));
    }
    if let Some(path) = &summary.log_path {
        let _ = writeln!(out, "Jurnal: {}", path.display());
    }
    let _ = writeln!(
        out,
        "Fișierele pot fi recuperate din Coșul de reciclare dacă e nevoie."
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bytes() {
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(1536), "1,5 KB");
        assert_eq!(format_bytes(16 * 1024 * 1024 * 1024), "16,0 GB");
    }

    #[test]
    fn romanian_file_counts() {
        let cases = [
            (0, "0 fișiere"),
            (1, "1 fișier"),
            (2, "2 fișiere"),
            (19, "19 fișiere"),
            (20, "20 de fișiere"),
            (101, "101 fișiere"),
            (119, "119 fișiere"),
            (120, "120 de fișiere"),
            (200, "200 de fișiere"),
            (1003, "1003 fișiere"),
            (9654, "9654 de fișiere"),
        ];
        for (n, expected) in cases {
            assert_eq!(count_files(n), expected);
        }
    }

    #[test]
    fn durations() {
        assert_eq!(format_duration(59), "0 minute");
        assert_eq!(format_duration(3_600 + 60), "1 oră, 1 minut");
        assert_eq!(format_duration(3 * 86_400 + 4 * 3_600), "3 zile, 4 ore");
    }

    #[test]
    fn shorten_keeps_the_end() {
        assert_eq!(shorten("abc", 5), "abc");
        assert_eq!(shorten("abcdefgh", 5), "…efgh");
    }

    #[test]
    fn render_with_unknowns_does_not_panic() {
        let text = render_check(&Diagnostics::default(), &[]);
        assert!(text.contains(UNKNOWN));
    }
}
