//! OS version, hardware model, CPU, RAM, uptime and boot time.

use chrono::{DateTime, Local, TimeZone};
use serde::{Deserialize, Serialize};
use sysinfo::System;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SystemInfo {
    pub manufacturer: Option<String>,
    pub model: Option<String>,
    pub os_name: Option<String>,
    pub os_version: Option<String>,
    pub os_build: Option<String>,
    pub cpu_name: Option<String>,
    pub cpu_logical_cores: Option<usize>,
    pub ram_total_bytes: Option<u64>,
    pub ram_used_bytes: Option<u64>,
    pub uptime_seconds: Option<u64>,
    pub boot_time: Option<DateTime<Local>>,
}

impl SystemInfo {
    /// RAM usage in percent, if both figures are known.
    pub fn ram_used_percent(&self) -> Option<f64> {
        match (self.ram_used_bytes, self.ram_total_bytes) {
            (Some(used), Some(total)) if total > 0 => Some(used as f64 * 100.0 / total as f64),
            _ => None,
        }
    }
}

/// Fills the fields that come from `sysinfo` (the system must already have
/// memory and CPU information refreshed).
pub fn collect(sys: &System) -> SystemInfo {
    let (manufacturer, model) = manufacturer_and_model();
    let cpu_name = sys
        .cpus()
        .first()
        .map(|cpu| cpu.brand().trim().to_string())
        .filter(|s| !s.is_empty());
    let total = sys.total_memory();
    SystemInfo {
        manufacturer,
        model,
        os_name: System::long_os_version().ok(),
        os_version: System::os_version().ok(),
        os_build: System::kernel_version().ok(),
        cpu_name,
        cpu_logical_cores: (!sys.cpus().is_empty()).then(|| sys.cpus().len()),
        ram_total_bytes: (total > 0).then_some(total),
        ram_used_bytes: (total > 0).then(|| sys.used_memory()),
        uptime_seconds: System::uptime().ok(),
        boot_time: System::boot_time()
            .ok()
            .and_then(|secs| Local.timestamp_opt(secs as i64, 0).single()),
    }
}

/// Manufacturer and model from `Win32_ComputerSystem`.
#[cfg(windows)]
fn manufacturer_and_model() -> (Option<String>, Option<String>) {
    use super::powershell::{run_powershell, DEFAULT_TIMEOUT};

    #[derive(Deserialize)]
    #[serde(rename_all = "PascalCase")]
    struct ComputerSystem {
        manufacturer: Option<String>,
        model: Option<String>,
    }

    let script = "Get-CimInstance Win32_ComputerSystem | \
                  Select-Object Manufacturer,Model | ConvertTo-Json -Compress";
    let parsed = run_powershell(script, DEFAULT_TIMEOUT)
        .and_then(|out| serde_json::from_str::<ComputerSystem>(out.trim()).ok());
    let clean = |s: Option<String>| s.map(|v| v.trim().to_string()).filter(|v| !v.is_empty());
    match parsed {
        Some(cs) => (clean(cs.manufacturer), clean(cs.model)),
        None => (None, None),
    }
}

#[cfg(not(windows))]
fn manufacturer_and_model() -> (Option<String>, Option<String>) {
    (None, None)
}
