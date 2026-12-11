//! Reboot reminder with snooze. Never restarts the computer.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use chrono::{DateTime, Duration, Local};
use serde::{Deserialize, Serialize};

use crate::config::Thresholds;
use crate::monitor::{system::SystemInfo, updates, Diagnostics};

/// Notification text. It says "restart" on purpose: with Fast Startup a
/// shutdown does not clear memory or finish updates.
pub const MESSAGE: &str = "Repornește laptopul pentru a aplica actualizările și a elibera memoria.";
pub const TITLE: &str = "LaptopCare";
/// How long `--snooze` postpones the next reminder.
pub const SNOOZE_HOURS: i64 = 2;
/// A reminder scheduled up to this long in the future counts as due, so a
/// task that runs every N hours is not pushed back by a few seconds of drift.
const GRACE_MINUTES: i64 = 5;
/// State file name inside `%LOCALAPPDATA%\LaptopCare`.
pub const STATE_FILE_NAME: &str = "reminder-state.json";

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ReminderState {
    /// No reminder is shown before this time.
    pub next_reminder_at: Option<DateTime<Local>>,
    pub last_shown_at: Option<DateTime<Local>>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Decision {
    /// No restart is needed.
    NotNeeded,
    /// Restart needed, but the user snoozed or was reminded recently.
    Waiting(DateTime<Local>),
    /// Show the reminder now.
    Due,
}

/// Pure decision logic.
pub fn decide(restart_needed: bool, state: &ReminderState, now: DateTime<Local>) -> Decision {
    if !restart_needed {
        return Decision::NotNeeded;
    }
    match state.next_reminder_at {
        Some(next) if next > now + Duration::minutes(GRACE_MINUTES) => Decision::Waiting(next),
        _ => Decision::Due,
    }
}

/// State after showing a reminder: the next one comes after `interval_hours`.
pub fn after_shown(now: DateTime<Local>, interval_hours: i64) -> ReminderState {
    ReminderState {
        next_reminder_at: Some(now + Duration::hours(interval_hours)),
        last_shown_at: Some(now),
    }
}

/// State after snoozing: the next reminder comes in two hours.
pub fn snoozed(state: &ReminderState, now: DateTime<Local>) -> ReminderState {
    ReminderState {
        next_reminder_at: Some(now + Duration::hours(SNOOZE_HOURS)),
        ..state.clone()
    }
}

pub fn state_path() -> Result<PathBuf> {
    Ok(crate::paths::app_data_dir()
        .context("nu pot crea folderul LaptopCare")?
        .join(STATE_FILE_NAME))
}

/// Loads the state; a missing or corrupt file means "no reminder scheduled".
pub fn load_state(path: &Path) -> ReminderState {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

pub fn save_state(path: &Path, state: &ReminderState) -> Result<()> {
    let text = serde_json::to_string_pretty(state)?;
    std::fs::write(path, text).with_context(|| format!("nu pot salva {}", path.display()))
}

/// Measures only what the reminder needs: uptime and pending reboot.
pub fn current_diagnostics() -> Diagnostics {
    Diagnostics {
        collected_at: Some(Local::now()),
        system: SystemInfo {
            uptime_seconds: sysinfo::System::uptime().ok(),
            ..SystemInfo::default()
        },
        reboot: updates::collect(),
        ..Diagnostics::default()
    }
}

pub fn restart_needed(thresholds: &Thresholds) -> bool {
    crate::rules::restart_recommended(&current_diagnostics(), thresholds)
}

/// What `laptopcare remind` was asked to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemindAction {
    /// Show the reminder if it is due.
    Check,
    /// Postpone the next reminder by two hours.
    Snooze,
    /// Show the notification now without changing the state.
    Test,
}

/// Runs the reminder command and returns a status message (Romanian).
/// Shared by `laptopcare remind` and the windowless `laptopcare-remind`.
pub fn run(config: &crate::config::Config, action: RemindAction) -> Result<String> {
    if action == RemindAction::Test {
        notify()?;
        return Ok("Notificarea de test a fost trimisă.".into());
    }
    let path = state_path()?;
    let state = load_state(&path);
    let now = Local::now();
    if action == RemindAction::Snooze {
        let state = snoozed(&state, now);
        save_state(&path, &state)?;
        let next = state.next_reminder_at.unwrap_or(now);
        return Ok(format!("Memento amânat până la {}.", next.format("%H:%M")));
    }
    Ok(
        match decide(restart_needed(&config.thresholds), &state, now) {
            Decision::NotNeeded => {
                // Forget old schedules so the next real need is reported at once.
                if state != ReminderState::default() {
                    save_state(&path, &ReminderState::default())?;
                }
                "Nu este nevoie de repornire acum.".into()
            }
            Decision::Waiting(next) => format!(
                "Repornirea este recomandată; următorul memento după {}.",
                next.format("%d.%m.%Y %H:%M")
            ),
            Decision::Due => {
                let shown = notify();
                save_state(&path, &after_shown(now, config.reminder.interval_hours))?;
                match shown {
                    Ok(()) => {
                        "Memento afișat. Pentru a-l amâna 2 ore: laptopcare remind --snooze".into()
                    }
                    // Still tell the user on the console if the toast fails.
                    Err(err) => format!("{MESSAGE}\n(Notificarea nu a putut fi afișată: {err:#})"),
                }
            }
        },
    )
}

/// Shows a Windows toast notification.
#[cfg(windows)]
pub fn notify() -> Result<()> {
    notify_rust::Notification::new()
        .summary(TITLE)
        .body(MESSAGE)
        .show()
        .map(|_| ())
        .map_err(|e| anyhow::anyhow!("notificarea nu a putut fi afișată: {e}"))
}

#[cfg(not(windows))]
pub fn notify() -> Result<()> {
    println!("{TITLE}: {MESSAGE}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn now() -> DateTime<Local> {
        Local::now()
    }

    #[test]
    fn message_says_restart_never_shut_down() {
        assert!(MESSAGE.starts_with("Repornește"));
        for text in [MESSAGE, TITLE] {
            assert!(!text.to_lowercase().contains("oprește"), "{text}");
        }
    }

    #[test]
    fn not_needed_when_no_restart_is_recommended() {
        assert_eq!(
            decide(false, &ReminderState::default(), now()),
            Decision::NotNeeded
        );
    }

    #[test]
    fn due_when_never_shown() {
        assert_eq!(
            decide(true, &ReminderState::default(), now()),
            Decision::Due
        );
    }

    #[test]
    fn snooze_postpones_by_two_hours() {
        let t = now();
        let state = snoozed(&ReminderState::default(), t);
        assert_eq!(state.next_reminder_at, Some(t + Duration::hours(2)));
        assert!(matches!(
            decide(true, &state, t + Duration::minutes(90)),
            Decision::Waiting(_)
        ));
        assert_eq!(
            decide(true, &state, t + Duration::minutes(121)),
            Decision::Due
        );
    }

    #[test]
    fn interval_between_reminders_tolerates_scheduler_drift() {
        let t = now();
        let state = after_shown(t, 4);
        assert!(matches!(
            decide(true, &state, t + Duration::hours(1)),
            Decision::Waiting(_)
        ));
        // The next scheduled run starts a few seconds early: still due.
        assert_eq!(
            decide(true, &state, t + Duration::hours(4) - Duration::seconds(30)),
            Decision::Due
        );
    }

    #[test]
    fn state_round_trips_and_corrupt_file_is_ignored() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(STATE_FILE_NAME);
        assert_eq!(load_state(&path), ReminderState::default());
        let state = after_shown(now(), 4);
        save_state(&path, &state).unwrap();
        assert_eq!(load_state(&path), state);
        std::fs::write(&path, "{not json").unwrap();
        assert_eq!(load_state(&path), ReminderState::default());
    }
}
