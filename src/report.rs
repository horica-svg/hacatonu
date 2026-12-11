//! Text (Romanian) and JSON output.

use std::fmt::Write as _;
use std::path::Path;

use anyhow::{Context, Result};
use serde::Serialize;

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
    fn durations() {
        assert_eq!(format_duration(59), "0 minute");
        assert_eq!(format_duration(3_600 + 60), "1 oră, 1 minut");
        assert_eq!(format_duration(3 * 86_400 + 4 * 3_600), "3 zile, 4 ore");
    }

    #[test]
    fn render_with_unknowns_does_not_panic() {
        let text = render_check(&Diagnostics::default(), &[]);
        assert!(text.contains(UNKNOWN));
    }
}
