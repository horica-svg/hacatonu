//! Pending reboot detection.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct RebootStatus {
    /// `None` when the registry could not be read.
    pub pending: Option<bool>,
    /// Which signals indicated a pending reboot.
    pub reasons: Vec<String>,
}

/// Checks the Windows Update and servicing stack reboot flags.
///
/// `RebootRequired` under `WindowsUpdate\Auto Update` is normally a subkey;
/// a value with that name is accepted as well.
#[cfg(windows)]
pub fn collect() -> RebootStatus {
    use winreg::enums::HKEY_LOCAL_MACHINE;
    use winreg::RegKey;

    const AU: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\WindowsUpdate\Auto Update";
    const CBS: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Component Based Servicing";

    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    let mut reasons = Vec::new();
    let mut readable = false;

    if let Ok(au) = hklm.open_subkey(AU) {
        readable = true;
        if au.open_subkey("RebootRequired").is_ok() || au.get_raw_value("RebootRequired").is_ok() {
            reasons.push("Windows Update: RebootRequired".to_string());
        }
    }
    if let Ok(cbs) = hklm.open_subkey(CBS) {
        readable = true;
        if cbs.open_subkey("RebootPending").is_ok() {
            reasons.push("Component Based Servicing: RebootPending".to_string());
        }
    }
    RebootStatus {
        pending: readable.then_some(!reasons.is_empty()),
        reasons,
    }
}

#[cfg(not(windows))]
pub fn collect() -> RebootStatus {
    RebootStatus::default()
}
