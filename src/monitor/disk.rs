//! Free space per drive and physical storage health.

use serde::{Deserialize, Serialize};
use sysinfo::Disks;

/// One mounted volume (drive letter).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DiskInfo {
    pub mount_point: String,
    pub total_bytes: u64,
    pub available_bytes: u64,
    pub removable: bool,
}

impl DiskInfo {
    pub fn free_percent(&self) -> Option<f64> {
        (self.total_bytes > 0)
            .then(|| self.available_bytes as f64 * 100.0 / self.total_bytes as f64)
    }
}

/// Health of one physical disk as reported by Windows Storage Management.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PhysicalDiskHealth {
    pub name: Option<String>,
    pub media_type: Option<String>,
    /// `Healthy`, `Warning`, `Unhealthy` or `Unknown`.
    pub health_status: Option<String>,
    /// E.g. `OK`, `Predictive Failure`.
    pub operational_status: Vec<String>,
    /// SSD wear in percent (requires administrator rights; often unknown).
    pub wear_percent: Option<u32>,
    pub temperature_celsius: Option<u32>,
}

/// Overall verdict for one physical disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HealthVerdict {
    Healthy,
    Degraded,
    Failing,
    Unknown,
}

impl PhysicalDiskHealth {
    pub fn verdict(&self) -> HealthVerdict {
        let predicted_failure = self
            .operational_status
            .iter()
            .any(|s| s.eq_ignore_ascii_case("Predictive Failure"));
        match self.health_status.as_deref() {
            _ if predicted_failure => HealthVerdict::Failing,
            Some(s) if s.eq_ignore_ascii_case("Unhealthy") => HealthVerdict::Failing,
            Some(s) if s.eq_ignore_ascii_case("Warning") => HealthVerdict::Degraded,
            Some(s) if s.eq_ignore_ascii_case("Healthy") => HealthVerdict::Healthy,
            _ => HealthVerdict::Unknown,
        }
    }
}

/// Fixed drives with their free space. Removable drives are included but flagged.
pub fn collect_volumes() -> Vec<DiskInfo> {
    let Ok(disks) = Disks::new_with_refreshed_list() else {
        return Vec::new();
    };
    let mut out: Vec<DiskInfo> = disks
        .iter()
        .map(|d| DiskInfo {
            mount_point: d.mount_point().display().to_string(),
            total_bytes: d.total_space(),
            available_bytes: d.available_space(),
            removable: d.is_removable(),
        })
        .collect();
    out.sort_by(|a, b| a.mount_point.cmp(&b.mount_point));
    out
}

/// Physical disk health, or `None` when the query is unsupported.
#[cfg(windows)]
pub fn collect_storage_health() -> Option<Vec<PhysicalDiskHealth>> {
    use super::powershell::{run_powershell, DEFAULT_TIMEOUT};

    #[derive(Deserialize)]
    #[serde(rename_all = "PascalCase")]
    struct Raw {
        name: Option<String>,
        media_type: Option<String>,
        health_status: Option<String>,
        #[serde(default)]
        operational_status: Vec<String>,
        wear: Option<u32>,
        temperature: Option<u32>,
    }

    // Get-StorageReliabilityCounter usually needs admin rights; when it fails
    // the wear/temperature fields stay null ("unknown").
    let script = r#"$ErrorActionPreference = 'Stop'
$d = @(Get-PhysicalDisk | ForEach-Object {
  $r = $null
  try { $r = $_ | Get-StorageReliabilityCounter -ErrorAction Stop } catch {}
  [pscustomobject]@{
    Name = [string]$_.FriendlyName
    MediaType = [string]$_.MediaType
    HealthStatus = [string]$_.HealthStatus
    OperationalStatus = @($_.OperationalStatus | ForEach-Object { [string]$_ })
    Wear = $(if ($r) { $r.Wear } else { $null })
    Temperature = $(if ($r) { $r.Temperature } else { $null })
  }
})
ConvertTo-Json -InputObject $d -Compress -Depth 3"#;

    let out = run_powershell(script, DEFAULT_TIMEOUT)?;
    let raw: Vec<Raw> = serde_json::from_str(out.trim()).ok()?;
    if raw.is_empty() {
        return None;
    }
    let nonempty = |s: Option<String>| s.filter(|v| !v.trim().is_empty());
    Some(
        raw.into_iter()
            .map(|r| PhysicalDiskHealth {
                name: nonempty(r.name),
                media_type: nonempty(r.media_type),
                health_status: nonempty(r.health_status),
                operational_status: r.operational_status,
                // A zero temperature means "not reported".
                wear_percent: r.wear,
                temperature_celsius: r.temperature.filter(|t| *t > 0),
            })
            .collect(),
    )
}

#[cfg(not(windows))]
pub fn collect_storage_health() -> Option<Vec<PhysicalDiskHealth>> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn disk(health: Option<&str>, op: &[&str]) -> PhysicalDiskHealth {
        PhysicalDiskHealth {
            name: None,
            media_type: None,
            health_status: health.map(String::from),
            operational_status: op.iter().map(|s| s.to_string()).collect(),
            wear_percent: None,
            temperature_celsius: None,
        }
    }

    #[test]
    fn verdicts() {
        assert_eq!(
            disk(Some("Healthy"), &["OK"]).verdict(),
            HealthVerdict::Healthy
        );
        assert_eq!(
            disk(Some("Warning"), &["OK"]).verdict(),
            HealthVerdict::Degraded
        );
        assert_eq!(
            disk(Some("Unhealthy"), &[]).verdict(),
            HealthVerdict::Failing
        );
        assert_eq!(
            disk(Some("Warning"), &["Predictive Failure"]).verdict(),
            HealthVerdict::Failing
        );
        assert_eq!(disk(None, &[]).verdict(), HealthVerdict::Unknown);
    }

    #[test]
    fn free_percent_handles_zero_total() {
        let d = DiskInfo {
            mount_point: "C:\\".into(),
            total_bytes: 0,
            available_bytes: 0,
            removable: false,
        };
        assert_eq!(d.free_percent(), None);
    }
}
