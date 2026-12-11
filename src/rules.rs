//! Converts measurements into findings with plain-language Romanian text.
//!
//! The engine is a pure function of [`Diagnostics`] and [`Thresholds`], so it
//! can be tested with fixture data.

use serde::{Deserialize, Serialize};

use crate::config::Thresholds;
use crate::monitor::disk::HealthVerdict;
use crate::monitor::Diagnostics;
use crate::report::{format_bytes, format_duration};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Ok,
    Info,
    Warning,
    Critical,
}

impl Severity {
    /// Romanian label shown in the text report.
    pub fn label(self) -> &'static str {
        match self {
            Severity::Ok => "OK",
            Severity::Info => "INFO",
            Severity::Warning => "ATENȚIE",
            Severity::Critical => "CRITIC",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Finding {
    /// Stable identifier, e.g. `ram`, `disk:C:\`, `reboot`.
    pub id: String,
    pub severity: Severity,
    pub title: String,
    /// What was found and why it matters, in plain Romanian.
    pub explanation: String,
    /// What the employee can do about it.
    pub action: String,
}

impl Finding {
    fn new(id: impl Into<String>, severity: Severity, title: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            severity,
            title: title.into(),
            explanation: String::new(),
            action: String::new(),
        }
    }

    fn explain(mut self, text: impl Into<String>) -> Self {
        self.explanation = text.into();
        self
    }

    fn act(mut self, text: impl Into<String>) -> Self {
        self.action = text.into();
        self
    }
}

/// Applies every rule. Findings are sorted from most to least severe.
pub fn evaluate(d: &Diagnostics, t: &Thresholds) -> Vec<Finding> {
    let mut findings = Vec::new();
    findings.extend(ram_rule(d, t));
    findings.extend(disk_rules(d, t));
    findings.extend(reboot_rule(d, t));
    findings.extend(startup_rule(d, t));
    findings.extend(storage_rules(d));
    findings.extend(battery_rule(d, t));
    findings.sort_by_key(|f| std::cmp::Reverse(f.severity));
    findings
}

/// Highest severity among the findings (`Ok` when there are none).
pub fn overall(findings: &[Finding]) -> Severity {
    findings
        .iter()
        .map(|f| f.severity)
        .max()
        .unwrap_or(Severity::Ok)
}

fn ram_rule(d: &Diagnostics, t: &Thresholds) -> Option<Finding> {
    let percent = d.system.ram_used_percent()?;
    if percent <= t.ram_warning_percent {
        return Some(
            Finding::new("ram", Severity::Ok, "Memorie RAM")
                .explain(format!("Se folosește {percent:.0}% din memoria RAM.")),
        );
    }
    let consumer = match &d.processes.top_memory_app {
        Some(app) if app.process_count > 1 => format!(
            " Cel mai mult folosește {} ({} procese, {}).",
            app.name,
            app.process_count,
            format_bytes(app.memory_bytes)
        ),
        Some(app) => format!(
            " Cel mai mult folosește {} ({}).",
            app.name,
            format_bytes(app.memory_bytes)
        ),
        None => String::new(),
    };
    Some(
        Finding::new("ram", Severity::Warning, "Memoria RAM este aproape plină")
            .explain(format!(
                "Se folosește {percent:.0}% din memoria RAM, așa că laptopul poate merge greu.{consumer}"
            ))
            .act(
                "Închide aplicațiile și filele de browser de care nu ai nevoie acum. \
                 Dacă problema revine, repornește laptopul.",
            ),
    )
}

fn disk_rules(d: &Diagnostics, t: &Thresholds) -> Vec<Finding> {
    d.disks
        .iter()
        .filter(|disk| !disk.removable)
        .filter_map(|disk| {
            let free = disk.free_percent()?;
            let id = format!("disk:{}", disk.mount_point);
            let drive = disk.mount_point.trim_end_matches('\\');
            let detail = format!(
                "Pe unitatea {drive} mai este liber {free:.0}% ({} din {}).",
                format_bytes(disk.available_bytes),
                format_bytes(disk.total_bytes)
            );
            let finding = if free < t.disk_critical_free_percent {
                Finding::new(
                    id,
                    Severity::Critical,
                    format!("Spațiu foarte puțin pe {drive}"),
                )
                .explain(format!(
                    "{detail} Windows are nevoie de spațiu liber pentru actualizări și \
                         funcționare normală; aplicațiile pot da erori."
                ))
                .act(
                    "Rulează „laptopcare cleanup” pentru a vedea ce fișiere temporare pot fi \
                         eliminate, apoi mută documentele mari în OneDrive. Dacă nu se rezolvă, \
                         contactează IT.",
                )
            } else if free < t.disk_warning_free_percent {
                Finding::new(
                    id,
                    Severity::Warning,
                    format!("Spațiu liber puțin pe {drive}"),
                )
                .explain(format!("{detail} Laptopul poate deveni mai lent."))
                .act(
                    "Rulează „laptopcare cleanup” pentru a vedea ce fișiere temporare pot fi \
                         eliminate.",
                )
            } else {
                Finding::new(id, Severity::Ok, format!("Spațiu pe disc {drive}")).explain(detail)
            };
            Some(finding)
        })
        .collect()
}

/// Shared by `check` and `remind`: is a restart recommended?
pub fn restart_recommended(d: &Diagnostics, t: &Thresholds) -> bool {
    let long_uptime = d
        .system
        .uptime_seconds
        .is_some_and(|s| s > t.uptime_warning_days * 86_400);
    long_uptime || d.reboot.pending == Some(true)
}

fn reboot_rule(d: &Diagnostics, t: &Thresholds) -> Option<Finding> {
    if d.system.uptime_seconds.is_none() && d.reboot.pending.is_none() {
        return None;
    }
    let uptime = d
        .system
        .uptime_seconds
        .map(|s| {
            format!(
                "Laptopul funcționează fără repornire de {}.",
                format_duration(s)
            )
        })
        .unwrap_or_default();
    if !restart_recommended(d, t) {
        return Some(Finding::new("reboot", Severity::Ok, "Repornire").explain(uptime));
    }
    let mut explanation = uptime;
    if d.reboot.pending == Some(true) {
        if !explanation.is_empty() {
            explanation.push(' ');
        }
        explanation.push_str("Există actualizări Windows care așteaptă o repornire.");
    }
    explanation.push_str(
        " „Închidere” (Shut down) nu este suficientă, deoarece Windows păstrează sesiunea \
         (Fast Startup); doar „Repornire” curăță memoria.",
    );
    Some(
        Finding::new("reboot", Severity::Warning, "Este recomandată o repornire")
            .explain(explanation.trim_start().to_string())
            .act("Salvează-ți lucrul și alege Start → Pornire/Oprire → Repornire."),
    )
}

fn startup_rule(d: &Diagnostics, t: &Thresholds) -> Option<Finding> {
    let enabled: Vec<_> = d.startup_items.iter().filter(|i| i.is_enabled()).collect();
    if enabled.len() <= t.startup_items_info_count {
        return Some(
            Finding::new("startup", Severity::Ok, "Programe la pornire").explain(format!(
                "{} programe pornesc automat odată cu Windows.",
                enabled.len()
            )),
        );
    }
    let list = enabled
        .iter()
        .map(|i| i.name.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    Some(
        Finding::new("startup", Severity::Info, "Multe programe pornesc automat")
            .explain(format!(
                "{} programe pornesc automat odată cu Windows: {list}. Fiecare încetinește \
                 pornirea și consumă memorie.",
                enabled.len()
            ))
            .act(
                "Deschide Task Manager (Ctrl+Shift+Esc) → Aplicații de pornire și dezactivează \
                 programele de care nu ai nevoie imediat. Nu dezactiva programele IT sau de \
                 securitate; dacă nu ești sigur, întreabă IT.",
            ),
    )
}

fn storage_rules(d: &Diagnostics) -> Vec<Finding> {
    let Some(disks) = &d.storage_health else {
        return Vec::new();
    };
    disks
        .iter()
        .enumerate()
        .filter_map(|(i, disk)| {
            let name = disk
                .name
                .clone()
                .unwrap_or_else(|| format!("disc {}", i + 1));
            let id = format!("storage:{i}");
            match disk.verdict() {
                HealthVerdict::Failing => Some(
                    Finding::new(id, Severity::Critical, "Discul poate ceda")
                        .explain(format!(
                            "Windows raportează că discul „{name}” are probleme sau se \
                             așteaptă să cedeze. Datele nesalvate în OneDrive pot fi pierdute."
                        ))
                        .act(
                            "Asigură-te că documentele sunt salvate în OneDrive și contactează IT \
                             cât mai curând pentru înlocuirea discului.",
                        ),
                ),
                HealthVerdict::Degraded => Some(
                    Finding::new(id, Severity::Warning, "Discul raportează avertismente")
                        .explain(format!(
                            "Windows raportează starea „Warning” pentru discul „{name}”."
                        ))
                        .act("Contactează IT pentru o verificare a discului."),
                ),
                HealthVerdict::Healthy => Some(
                    Finding::new(id, Severity::Ok, "Starea discului")
                        .explain(format!("Discul „{name}” este raportat ca sănătos.")),
                ),
                HealthVerdict::Unknown => None,
            }
        })
        .collect()
}

fn battery_rule(d: &Diagnostics, t: &Thresholds) -> Option<Finding> {
    let wear = d.battery.wear_percent()?;
    let finding = if wear > t.battery_wear_info_percent {
        Finding::new("battery", Severity::Info, "Bateria s-a uzat")
            .explain(format!(
                "Bateria mai poate stoca doar {:.0}% din capacitatea inițială (uzură {wear:.0}%). \
                 Laptopul va rezista mai puțin pe baterie.",
                100.0 - wear
            ))
            .act("Dacă autonomia nu îți mai ajunge, cere la IT înlocuirea bateriei.")
    } else {
        Finding::new("battery", Severity::Ok, "Baterie")
            .explain(format!("Uzura bateriei este de {wear:.0}%."))
    };
    Some(finding)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::monitor::battery::BatteryInfo;
    use crate::monitor::disk::{DiskInfo, PhysicalDiskHealth};
    use crate::monitor::processes::AppMemory;
    use crate::monitor::startup::StartupItem;
    use crate::monitor::system::SystemInfo;
    use crate::monitor::updates::RebootStatus;

    const GB: u64 = 1024 * 1024 * 1024;

    /// A healthy laptop: every rule should report `Ok`.
    fn healthy() -> Diagnostics {
        Diagnostics {
            system: SystemInfo {
                ram_total_bytes: Some(16 * GB),
                ram_used_bytes: Some(8 * GB),
                uptime_seconds: Some(2 * 86_400),
                ..SystemInfo::default()
            },
            disks: vec![DiskInfo {
                mount_point: "C:\\".into(),
                total_bytes: 500 * GB,
                available_bytes: 200 * GB,
                removable: false,
            }],
            storage_health: Some(vec![PhysicalDiskHealth {
                name: Some("SSD".into()),
                media_type: Some("SSD".into()),
                health_status: Some("Healthy".into()),
                operational_status: vec!["OK".into()],
                wear_percent: None,
                temperature_celsius: None,
            }]),
            battery: BatteryInfo {
                present: Some(true),
                design_capacity_mwh: Some(50_000),
                full_charge_capacity_mwh: Some(45_000),
            },
            reboot: RebootStatus {
                pending: Some(false),
                reasons: vec![],
            },
            ..Diagnostics::default()
        }
    }

    fn startup(n: usize, enabled: Option<bool>) -> Vec<StartupItem> {
        (0..n)
            .map(|i| StartupItem {
                name: format!("App{i}"),
                command: format!("app{i}.exe"),
                source: "HKCU Run".into(),
                enabled,
            })
            .collect()
    }

    fn find<'a>(findings: &'a [Finding], id: &str) -> &'a Finding {
        findings
            .iter()
            .find(|f| f.id == id)
            .unwrap_or_else(|| panic!("no finding {id}"))
    }

    fn eval(d: &Diagnostics) -> Vec<Finding> {
        evaluate(d, &Thresholds::default())
    }

    #[test]
    fn healthy_laptop_is_all_ok() {
        let findings = eval(&healthy());
        assert!(!findings.is_empty());
        assert!(
            findings.iter().all(|f| f.severity == Severity::Ok),
            "{findings:#?}"
        );
        assert_eq!(overall(&findings), Severity::Ok);
    }

    #[test]
    fn high_ram_names_top_consumer() {
        let mut d = healthy();
        d.system.ram_used_bytes = Some(14 * GB); // 87.5 %
        d.processes.top_memory_app = Some(AppMemory {
            name: "msedge.exe".into(),
            process_count: 12,
            memory_bytes: 3 * GB,
        });
        let f = eval(&d);
        let ram = find(&f, "ram");
        assert_eq!(ram.severity, Severity::Warning);
        assert!(ram.explanation.contains("msedge.exe"));
        assert!(!ram.action.is_empty());
    }

    #[test]
    fn ram_exactly_at_threshold_is_ok() {
        let mut d = healthy();
        d.system.ram_total_bytes = Some(100);
        d.system.ram_used_bytes = Some(85);
        assert_eq!(find(&eval(&d), "ram").severity, Severity::Ok);
    }

    #[test]
    fn disk_thresholds() {
        let mut d = healthy();
        d.disks[0].available_bytes = 40 * GB; // 8 %
        assert_eq!(find(&eval(&d), "disk:C:\\").severity, Severity::Warning);
        d.disks[0].available_bytes = 20 * GB; // 4 %
        assert_eq!(find(&eval(&d), "disk:C:\\").severity, Severity::Critical);
    }

    #[test]
    fn removable_disks_are_ignored() {
        let mut d = healthy();
        d.disks.push(DiskInfo {
            mount_point: "E:\\".into(),
            total_bytes: 16 * GB,
            available_bytes: 0,
            removable: true,
        });
        assert!(eval(&d).iter().all(|f| f.id != "disk:E:\\"));
    }

    #[test]
    fn long_uptime_or_pending_reboot_warns() {
        let mut d = healthy();
        d.system.uptime_seconds = Some(8 * 86_400);
        let r = eval(&d);
        let f = find(&r, "reboot");
        assert_eq!(f.severity, Severity::Warning);
        assert!(f.action.contains("Repornire"));
        assert!(!f.action.contains("Oprește") && !f.explanation.contains("Oprește"));

        let mut d = healthy();
        d.reboot.pending = Some(true);
        assert_eq!(find(&eval(&d), "reboot").severity, Severity::Warning);
    }

    #[test]
    fn startup_count_counts_only_enabled() {
        let mut d = healthy();
        d.startup_items = startup(6, Some(true));
        let r = eval(&d);
        let f = find(&r, "startup");
        assert_eq!(f.severity, Severity::Info);
        assert!(f.explanation.contains("App5"));

        d.startup_items = startup(5, None);
        d.startup_items.extend(startup(3, Some(false)));
        assert_eq!(find(&eval(&d), "startup").severity, Severity::Ok);
    }

    #[test]
    fn failing_storage_is_critical() {
        let mut d = healthy();
        d.storage_health.as_mut().unwrap()[0].operational_status =
            vec!["Predictive Failure".into()];
        let f = eval(&d);
        assert_eq!(find(&f, "storage:0").severity, Severity::Critical);
        assert_eq!(
            f[0].severity,
            Severity::Critical,
            "critical findings come first"
        );
    }

    #[test]
    fn battery_wear() {
        let mut d = healthy();
        d.battery.full_charge_capacity_mwh = Some(29_000); // 42 % wear
        assert_eq!(find(&eval(&d), "battery").severity, Severity::Info);
    }

    #[test]
    fn unknown_values_produce_no_findings_and_no_panic() {
        let d = Diagnostics::default();
        let f = eval(&d);
        // Only the startup rule can speak with zero items.
        assert!(f.iter().all(|f| f.id == "startup"), "{f:#?}");
    }
}
