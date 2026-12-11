//! Windowless reboot reminder for Task Scheduler and desktop shortcuts.
//!
//! Same logic as `laptopcare remind`, but built for the Windows GUI
//! subsystem so no console window flashes on the employee's screen.
//! Usage: `laptopcare-remind.exe` or `laptopcare-remind.exe --snooze`.
#![cfg_attr(windows, windows_subsystem = "windows")]

use std::process::ExitCode;

use laptopcare::config;
use laptopcare::reminder::{self, RemindAction};

fn main() -> ExitCode {
    let action = if std::env::args().skip(1).any(|a| a == "--snooze") {
        RemindAction::Snooze
    } else {
        RemindAction::Check
    };
    // An invalid config.toml falls back to defaults inside `load`.
    let config = config::load(None).map(|(c, _)| c).unwrap_or_default();
    match reminder::run(&config, action) {
        Ok(_) => ExitCode::SUCCESS,
        Err(_) => ExitCode::FAILURE,
    }
}
