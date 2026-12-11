//! Current temperatures from the ACPI thermal zones.
//!
//! Uses the "Thermal Zone Information" performance counters, which a normal
//! user can read (`MSAcpi_ThermalZoneTemperature` needs administrator rights).
//! This is a snapshot: a short spike under load is normal; the rules treat
//! very high values and active thermal limiting as findings.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ThermalZone {
    /// ACPI zone name, e.g. `CPUZ` (vendor specific).
    pub name: String,
    pub celsius: f64,
    /// Below 100 means the zone is passively limiting performance (cooling
    /// by slowing down) right now.
    pub passive_limit_percent: Option<u32>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ThermalInfo {
    /// Zones with a plausible reading. Empty when none are reported.
    pub zones: Vec<ThermalZone>,
}

impl ThermalInfo {
    /// The hottest zone, if any.
    pub fn hottest(&self) -> Option<&ThermalZone> {
        self.zones
            .iter()
            .max_by(|a, b| a.celsius.total_cmp(&b.celsius))
    }

    /// Zones that are slowing the system down to cool it right now.
    pub fn limiting(&self) -> impl Iterator<Item = &ThermalZone> {
        self.zones
            .iter()
            .filter(|z| z.passive_limit_percent.is_some_and(|p| p < 100))
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Raw {
    name: Option<String>,
    temperature: Option<f64>,
    high_precision_temperature: Option<f64>,
    percent_passive_limit: Option<u32>,
}

/// Parses the JSON array printed by the PowerShell query. Temperatures are
/// reported in Kelvin (tenths of Kelvin for the high-precision value).
/// Zones reading 0 °C or less, or above 150 °C, are unpopulated sensors and
/// are dropped.
pub fn parse(json: &str) -> Option<ThermalInfo> {
    let raw: Vec<Raw> = serde_json::from_str(json.trim()).ok()?;
    let zones = raw
        .into_iter()
        .filter_map(|r| {
            let kelvin = match (r.high_precision_temperature, r.temperature) {
                (Some(hp), _) if hp > 0.0 => hp / 10.0,
                (_, Some(t)) if t > 0.0 => t,
                _ => return None,
            };
            let celsius = ((kelvin - 273.15) * 10.0).round() / 10.0;
            if !(1.0..=150.0).contains(&celsius) {
                return None;
            }
            let name = r.name.unwrap_or_default();
            Some(ThermalZone {
                name: name.trim_start_matches(r"\_TZ.").to_string(),
                celsius,
                passive_limit_percent: r.percent_passive_limit,
            })
        })
        .collect();
    Some(ThermalInfo { zones })
}

/// `None` when the counters are unavailable.
#[cfg(windows)]
pub fn collect() -> Option<ThermalInfo> {
    use super::powershell::{run_powershell, DEFAULT_TIMEOUT};
    let script = r#"$d = @(Get-CimInstance Win32_PerfFormattedData_Counters_ThermalZoneInformation -ErrorAction Stop |
  ForEach-Object { [pscustomobject]@{
    Name = [string]$_.Name
    Temperature = $_.Temperature
    HighPrecisionTemperature = $_.HighPrecisionTemperature
    PercentPassiveLimit = $_.PercentPassiveLimit
  } })
ConvertTo-Json -InputObject $d -Compress"#;
    let info = parse(&run_powershell(script, DEFAULT_TIMEOUT)?)?;
    (!info.zones.is_empty()).then_some(info)
}

#[cfg(not(windows))]
pub fn collect() -> Option<ThermalInfo> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_kelvin_and_drops_unpopulated_zones() {
        let json = r#"[
            {"Name":"\\_TZ.PCHZ","Temperature":273,"HighPrecisionTemperature":2732,"PercentPassiveLimit":100},
            {"Name":"\\_TZ.CPUZ","Temperature":343,"HighPrecisionTemperature":3442,"PercentPassiveLimit":100},
            {"Name":"\\_TZ.BATZ","Temperature":305,"HighPrecisionTemperature":0,"PercentPassiveLimit":80}
        ]"#;
        let t = parse(json).unwrap();
        assert_eq!(t.zones.len(), 2);
        let cpu = t.hottest().unwrap();
        assert_eq!((cpu.name.as_str(), cpu.celsius), ("CPUZ", 71.1));
        let limiting: Vec<_> = t.limiting().map(|z| z.name.as_str()).collect();
        assert_eq!(limiting, ["BATZ"]);
    }

    #[test]
    fn garbage_is_unknown() {
        assert_eq!(parse("oops"), None);
    }
}
