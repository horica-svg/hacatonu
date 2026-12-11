//! Data collection. Every collector degrades to "unknown" instead of failing.

pub mod battery;
pub mod disk;
pub mod events;
pub mod powershell;
pub mod processes;
pub mod startup;
pub mod system;
pub mod thermal;
pub mod updates;

use std::time::Duration;

use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};
use sysinfo::{ProcessesToUpdate, System};

/// Number of entries in the top-process lists.
pub const TOP_N: usize = 5;
/// CPU sampling interval for per-process CPU usage.
const CPU_SAMPLE: Duration = Duration::from_millis(1000);

/// Everything `laptopcare check` measures. Missing fields deserialize to
/// "unknown", so older JSON reports still load.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Diagnostics {
    pub collected_at: Option<DateTime<Local>>,
    pub system: system::SystemInfo,
    pub disks: Vec<disk::DiskInfo>,
    /// `None` when Windows Storage Management is unavailable.
    pub storage_health: Option<Vec<disk::PhysicalDiskHealth>>,
    pub battery: battery::BatteryInfo,
    pub processes: processes::TopProcesses,
    pub startup_items: Vec<startup::StartupItem>,
    pub reboot: updates::RebootStatus,
    /// Blue screens, unexpected shutdowns and other System log signals.
    pub events: events::HealthEvents,
    /// `None` when the thermal counters are unavailable.
    pub thermal: Option<thermal::ThermalInfo>,
}

/// Collects all diagnostics. Slow external queries run in parallel.
/// `event_window_days` is how far back the System event log is read.
pub fn collect_all(event_window_days: u32) -> Diagnostics {
    std::thread::scope(|s| {
        let storage = s.spawn(disk::collect_storage_health);
        let events = s.spawn(move || events::collect(event_window_days));
        let thermal = s.spawn(thermal::collect);
        let battery = s.spawn(battery::collect);
        let sys_and_procs = s.spawn(|| {
            let Ok(mut sys) = System::new() else {
                return (
                    system::SystemInfo::default(),
                    processes::TopProcesses::default(),
                );
            };
            sys.refresh_memory();
            sys.refresh_cpu_all();
            sys.refresh_processes(ProcessesToUpdate::All, true);
            std::thread::sleep(CPU_SAMPLE);
            sys.refresh_processes(ProcessesToUpdate::All, true);
            (system::collect(&sys), processes::collect(&sys, TOP_N))
        });
        let disks = disk::collect_volumes();
        let startup_items = startup::collect();
        let reboot = updates::collect();

        let (system, processes) = sys_and_procs.join().unwrap_or_default();
        Diagnostics {
            collected_at: Some(Local::now()),
            system,
            disks,
            storage_health: storage.join().unwrap_or(None),
            battery: battery.join().unwrap_or_default(),
            processes,
            startup_items,
            reboot,
            events: events.join().unwrap_or_default(),
            thermal: thermal.join().unwrap_or(None),
        }
    })
}
