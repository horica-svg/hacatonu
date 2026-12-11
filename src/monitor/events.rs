//! Stability signals from the Windows System event log over a recent window:
//! blue screens, unexpected shutdowns, firmware CPU throttling, hardware
//! (WHEA) errors and disk errors.
//!
//! Only event counts, the time of the last blue screen and its stop code are
//! read. Event message text is never collected.

use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};

/// Event counts in the last `window_days` days. `None` means the log could
/// not be read (unknown), `Some(0)` means no such event.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct HealthEvents {
    pub window_days: u32,
    /// Blue screens (BugCheck, WER-SystemErrorReporting event 1001).
    pub bugchecks: Option<u32>,
    pub last_bugcheck_at: Option<DateTime<Local>>,
    /// Stop code of the last blue screen, e.g. `0x0000009f`.
    pub last_bugcheck_code: Option<String>,
    /// Kernel-Power event 41: the system restarted without shutting down cleanly.
    pub unexpected_shutdowns: Option<u32>,
    /// Kernel-Processor-Power event 37: CPU speed limited by firmware
    /// (usually heat or power supply).
    pub firmware_throttling: Option<u32>,
    /// WHEA-Logger errors (critical or error level): hardware faults.
    pub hardware_errors: Option<u32>,
    /// disk 7/51/153 and Ntfs 55: bad blocks, I/O errors, file system corruption.
    pub disk_errors: Option<u32>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Raw {
    bugchecks: Option<u32>,
    last_bugcheck: Option<String>,
    last_bugcheck_code: Option<String>,
    unexpected_shutdowns: Option<u32>,
    firmware_throttling: Option<u32>,
    hardware_errors: Option<u32>,
    disk_errors: Option<u32>,
}

/// Parses the JSON printed by the PowerShell query.
pub fn parse(json: &str, window_days: u32) -> Option<HealthEvents> {
    let raw: Raw = serde_json::from_str(json.trim()).ok()?;
    Some(HealthEvents {
        window_days,
        bugchecks: raw.bugchecks,
        last_bugcheck_at: raw
            .last_bugcheck
            .and_then(|s| DateTime::parse_from_rfc3339(&s).ok())
            .map(|t| t.with_timezone(&Local)),
        // "0x0000009f (0x..., 0x...)" -> "0x0000009f"
        last_bugcheck_code: raw
            .last_bugcheck_code
            .and_then(|s| s.split_whitespace().next().map(str::to_string)),
        unexpected_shutdowns: raw.unexpected_shutdowns,
        firmware_throttling: raw.firmware_throttling,
        hardware_errors: raw.hardware_errors,
        disk_errors: raw.disk_errors,
    })
}

/// PowerShell that counts each kind of event. A query that finds nothing
/// yields 0; a query that fails for any other reason yields null (unknown).
fn script(window_days: u32) -> String {
    format!(
        r#"$ErrorActionPreference = 'Stop'
$since = (Get-Date).AddDays(-{window_days})
function Find-Events($ids, $providers, $levels) {{
  $f = @{{ LogName = 'System'; StartTime = $since }}
  if ($ids) {{ $f['Id'] = $ids }}
  if ($levels) {{ $f['Level'] = $levels }}
  try {{
    $e = @(Get-WinEvent -FilterHashtable $f -ErrorAction Stop | Where-Object {{ $providers -contains $_.ProviderName }})
    return ,$e
  }} catch {{
    if ($_.FullyQualifiedErrorId -like 'NoMatchingEventsFound*') {{ return ,@() }}
    return $null
  }}
}}
function Count-Of($e) {{ if ($null -eq $e) {{ $null }} else {{ $e.Count }} }}
$bsod = Find-Events @(1001) @('Microsoft-Windows-WER-SystemErrorReporting') $null
$power = Find-Events @(41) @('Microsoft-Windows-Kernel-Power') $null
$throttle = Find-Events @(37) @('Microsoft-Windows-Kernel-Processor-Power') $null
$whea = Find-Events $null @('Microsoft-Windows-WHEA-Logger') @(1, 2)
$disk = Find-Events @(7, 51, 153, 55) @('disk', 'Ntfs', 'Microsoft-Windows-Ntfs') $null
$last = $null
if ($bsod) {{ $last = $bsod | Sort-Object TimeCreated -Descending | Select-Object -First 1 }}
[pscustomobject]@{{
  Bugchecks = Count-Of $bsod
  LastBugcheck = $(if ($last) {{ $last.TimeCreated.ToString('o') }} else {{ $null }})
  LastBugcheckCode = $(if ($last -and $last.Properties.Count -gt 0) {{ [string]$last.Properties[0].Value }} else {{ $null }})
  UnexpectedShutdowns = Count-Of $power
  FirmwareThrottling = Count-Of $throttle
  HardwareErrors = Count-Of $whea
  DiskErrors = Count-Of $disk
}} | ConvertTo-Json -Compress"#
    )
}

#[cfg(windows)]
pub fn collect(window_days: u32) -> HealthEvents {
    use super::powershell::{run_powershell, DEFAULT_TIMEOUT};
    run_powershell(&script(window_days), DEFAULT_TIMEOUT)
        .and_then(|out| parse(&out, window_days))
        .unwrap_or(HealthEvents {
            window_days,
            ..HealthEvents::default()
        })
}

#[cfg(not(windows))]
pub fn collect(window_days: u32) -> HealthEvents {
    let _ = script(window_days);
    HealthEvents {
        window_days,
        ..HealthEvents::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_counts_date_and_stop_code() {
        let json = r#"{"Bugchecks":2,"LastBugcheck":"2026-12-01T08:15:30.1234567+02:00",
            "LastBugcheckCode":"0x0000009f (0x0000000000000003, 0xffffa00b)",
            "UnexpectedShutdowns":3,"FirmwareThrottling":0,"HardwareErrors":null,"DiskErrors":1}"#;
        let e = parse(json, 30).unwrap();
        assert_eq!(e.bugchecks, Some(2));
        assert_eq!(e.last_bugcheck_code.as_deref(), Some("0x0000009f"));
        assert_eq!(
            e.last_bugcheck_at.unwrap().to_rfc3339(),
            DateTime::parse_from_rfc3339("2026-12-01T08:15:30.1234567+02:00")
                .unwrap()
                .with_timezone(&Local)
                .to_rfc3339()
        );
        assert_eq!(e.unexpected_shutdowns, Some(3));
        assert_eq!(e.firmware_throttling, Some(0));
        assert_eq!(e.hardware_errors, None, "null means unknown");
        assert_eq!(e.window_days, 30);
    }

    #[test]
    fn garbage_is_unknown() {
        assert_eq!(parse("not json", 30), None);
    }

    #[test]
    fn script_uses_the_window() {
        assert!(script(14).contains("AddDays(-14)"));
    }
}
