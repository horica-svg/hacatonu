//! Top processes by memory and CPU.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use sysinfo::System;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProcessInfo {
    pub name: String,
    pub pid: u32,
    pub memory_bytes: u64,
    /// Share of total CPU capacity (0–100), averaged over the sample interval.
    pub cpu_percent: f32,
}

/// Memory used by all processes with the same executable name.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AppMemory {
    pub name: String,
    pub process_count: usize,
    pub memory_bytes: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct TopProcesses {
    pub by_memory: Vec<ProcessInfo>,
    pub by_cpu: Vec<ProcessInfo>,
    /// The application (all processes of one name) using the most memory.
    pub top_memory_app: Option<AppMemory>,
}

/// Builds the top-N lists from an already refreshed `System` (CPU usage needs
/// two process refreshes separated by a sampling interval).
pub fn collect(sys: &System, n: usize) -> TopProcesses {
    let cores = sys.cpus().len().max(1) as f32;
    let all: Vec<ProcessInfo> = sys
        .processes()
        .iter()
        .map(|(pid, p)| ProcessInfo {
            name: p.name().to_string_lossy().into_owned(),
            pid: pid.as_u32(),
            memory_bytes: p.memory(),
            cpu_percent: p.cpu_usage() / cores,
        })
        .filter(|p| p.pid != 0)
        .collect();
    top_from(all, n)
}

/// Pure part of [`collect`], separated for testing.
pub fn top_from(all: Vec<ProcessInfo>, n: usize) -> TopProcesses {
    let mut groups: HashMap<String, AppMemory> = HashMap::new();
    for p in &all {
        let entry = groups
            .entry(p.name.to_lowercase())
            .or_insert_with(|| AppMemory {
                name: p.name.clone(),
                process_count: 0,
                memory_bytes: 0,
            });
        entry.process_count += 1;
        entry.memory_bytes += p.memory_bytes;
    }
    let top_memory_app = groups.into_values().max_by_key(|g| g.memory_bytes);

    let mut by_memory = all.clone();
    by_memory.sort_by_key(|p| std::cmp::Reverse(p.memory_bytes));
    by_memory.truncate(n);

    let mut by_cpu = all;
    by_cpu.sort_by(|a, b| b.cpu_percent.total_cmp(&a.cpu_percent));
    by_cpu.truncate(n);

    TopProcesses {
        by_memory,
        by_cpu,
        top_memory_app,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(name: &str, pid: u32, mem: u64, cpu: f32) -> ProcessInfo {
        ProcessInfo {
            name: name.into(),
            pid,
            memory_bytes: mem,
            cpu_percent: cpu,
        }
    }

    #[test]
    fn groups_processes_by_name() {
        let all = vec![
            p("msedge.exe", 1, 300, 1.0),
            p("msedge.exe", 2, 300, 1.0),
            p("Teams.exe", 3, 500, 9.0),
        ];
        let top = top_from(all, 2);
        assert_eq!(top.by_memory[0].name, "Teams.exe");
        assert_eq!(top.by_cpu[0].name, "Teams.exe");
        let app = top.top_memory_app.unwrap();
        assert_eq!(
            (app.name.as_str(), app.process_count, app.memory_bytes),
            ("msedge.exe", 2, 600)
        );
    }
}
