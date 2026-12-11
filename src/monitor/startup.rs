//! Programs that start automatically at logon.
//!
//! Sources: `Run` registry keys (HKCU, HKLM, HKLM WOW6432Node) and the
//! Startup folders. Only names and launch commands are read. Whether Task
//! Manager has disabled an item comes from the `StartupApproved` keys.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StartupItem {
    pub name: String,
    /// Registry command line, or file name for Startup-folder entries.
    pub command: String,
    /// Human-readable origin, e.g. `HKCU Run` or `Startup (utilizator)`.
    pub source: String,
    /// `Some(false)` when disabled in Task Manager; `None` when unknown
    /// (treated as enabled).
    pub enabled: Option<bool>,
}

impl StartupItem {
    pub fn is_enabled(&self) -> bool {
        self.enabled != Some(false)
    }
}

/// Interprets a `StartupApproved` binary value: the first byte is even when
/// the item is enabled (0x02, 0x06) and odd when disabled (0x03, 0x07).
pub fn approved_state(bytes: &[u8]) -> Option<bool> {
    bytes.first().map(|b| b & 1 == 0)
}

#[cfg(windows)]
pub fn collect() -> Vec<StartupItem> {
    use std::path::PathBuf;
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    use winreg::RegKey;

    const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    const RUN_WOW: &str = r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run";
    const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved";

    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);

    let approved = |root: &RegKey, sub: &str, name: &str| -> Option<bool> {
        let key = root.open_subkey(format!(r"{APPROVED}\{sub}")).ok()?;
        let value = key.get_raw_value(name).ok()?;
        approved_state(&value.bytes)
    };

    let mut items = Vec::new();
    let mut read_run = |root: &RegKey, path: &str, approved_sub: &str, label: &str| {
        let Ok(key) = root.open_subkey(path) else {
            return;
        };
        for (name, value) in key.enum_values().flatten() {
            if name.is_empty() {
                continue;
            }
            let command = value.to_string().trim_matches('"').to_string();
            items.push(StartupItem {
                enabled: approved(root, approved_sub, &name),
                name,
                command,
                source: label.to_string(),
            });
        }
    };
    read_run(&hkcu, RUN, "Run", "HKCU Run");
    read_run(&hklm, RUN, "Run", "HKLM Run");
    read_run(&hklm, RUN_WOW, "Run32", "HKLM Run (32-bit)");

    let folders: [(Option<PathBuf>, &RegKey, &str); 2] = [
        (
            std::env::var_os("APPDATA")
                .map(|p| PathBuf::from(p).join(r"Microsoft\Windows\Start Menu\Programs\Startup")),
            &hkcu,
            "Startup (utilizator)",
        ),
        (
            std::env::var_os("ProgramData")
                .map(|p| PathBuf::from(p).join(r"Microsoft\Windows\Start Menu\Programs\StartUp")),
            &hklm,
            "Startup (toți utilizatorii)",
        ),
    ];
    for (folder, root, label) in folders {
        let Some(entries) = folder.and_then(|f| std::fs::read_dir(f).ok()) else {
            continue;
        };
        for entry in entries.flatten() {
            let file_name = entry.file_name().to_string_lossy().into_owned();
            if file_name.eq_ignore_ascii_case("desktop.ini") {
                continue;
            }
            let name = std::path::Path::new(&file_name)
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| file_name.clone());
            items.push(StartupItem {
                enabled: approved(root, "StartupFolder", &file_name),
                name,
                command: file_name,
                source: label.to_string(),
            });
        }
    }
    items
}

#[cfg(not(windows))]
pub fn collect() -> Vec<StartupItem> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn approved_bytes() {
        assert_eq!(approved_state(&[0x02, 0, 0]), Some(true));
        assert_eq!(approved_state(&[0x06]), Some(true));
        assert_eq!(approved_state(&[0x03, 1, 2]), Some(false));
        assert_eq!(approved_state(&[]), None);
    }
}
