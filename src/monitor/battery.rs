//! Battery design capacity vs. full-charge capacity (wear).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct BatteryInfo {
    /// `Some(false)` when the report lists no battery; `None` when unknown.
    pub present: Option<bool>,
    pub design_capacity_mwh: Option<u64>,
    pub full_charge_capacity_mwh: Option<u64>,
}

impl BatteryInfo {
    /// Capacity lost compared to the design capacity, in percent (never negative).
    pub fn wear_percent(&self) -> Option<f64> {
        match (self.design_capacity_mwh, self.full_charge_capacity_mwh) {
            (Some(design), Some(full)) if design > 0 => {
                Some((100.0 - full as f64 * 100.0 / design as f64).max(0.0))
            }
            _ => None,
        }
    }
}

/// Parses the XML produced by `powercfg /batteryreport /xml`.
///
/// Only `DesignCapacity` and `FullChargeCapacity` inside `<Battery>` elements
/// are read; values of several batteries are summed.
pub fn parse_battery_report(xml: &str) -> BatteryInfo {
    let batteries: Vec<&str> = xml
        .split("<Battery>")
        .skip(1)
        .map(|chunk| chunk.split("</Battery>").next().unwrap_or(chunk))
        .collect();
    if batteries.is_empty() {
        // A well-formed report without batteries means "no battery".
        return BatteryInfo {
            present: xml.contains("<Batteries").then_some(false),
            ..BatteryInfo::default()
        };
    }
    let sum = |tag: &str| -> Option<u64> {
        let values: Vec<u64> = batteries.iter().filter_map(|b| tag_value(b, tag)).collect();
        (!values.is_empty()).then(|| values.iter().sum())
    };
    BatteryInfo {
        present: Some(true),
        design_capacity_mwh: sum("DesignCapacity"),
        full_charge_capacity_mwh: sum("FullChargeCapacity"),
    }
}

fn tag_value(xml: &str, tag: &str) -> Option<u64> {
    let open = format!("<{tag}>");
    let start = xml.find(&open)? + open.len();
    let end = xml[start..].find('<')? + start;
    xml[start..end].trim().parse().ok()
}

/// Decodes a report file that may be UTF-8 (with or without BOM) or UTF-16 LE.
pub fn decode_report(bytes: &[u8]) -> String {
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        let units: Vec<u16> = rest
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes(*c))
            .collect();
        return String::from_utf16_lossy(&units);
    }
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    String::from_utf8_lossy(bytes).into_owned()
}

/// Runs `powercfg /batteryreport /xml` into the LaptopCare folder and parses it.
///
/// The report file is overwritten on every run and never deleted.
#[cfg(windows)]
pub fn collect() -> BatteryInfo {
    use super::powershell::{run, DEFAULT_TIMEOUT};
    use std::process::Command;

    let Ok(dir) = crate::paths::app_data_dir() else {
        return BatteryInfo::default();
    };
    let path = dir.join("battery-report.xml");
    let mut cmd = Command::new("powercfg.exe");
    cmd.arg("/batteryreport")
        .arg("/xml")
        .arg("/output")
        .arg(&path);
    if run(cmd, DEFAULT_TIMEOUT).is_none() {
        return BatteryInfo::default();
    }
    match std::fs::read(&path) {
        Ok(bytes) => parse_battery_report(&decode_report(&bytes)),
        Err(_) => BatteryInfo::default(),
    }
}

#[cfg(not(windows))]
pub fn collect() -> BatteryInfo {
    BatteryInfo::default()
}

#[cfg(test)]
mod tests {
    use super::*;

    const ONE: &str = r#"<?xml version="1.0"?><BatteryReport><Batteries>
      <Battery><Id>Primary</Id><DesignCapacity>56047</DesignCapacity>
      <FullChargeCapacity>30000</FullChargeCapacity></Battery></Batteries></BatteryReport>"#;

    #[test]
    fn parses_single_battery() {
        let b = parse_battery_report(ONE);
        assert_eq!(b.present, Some(true));
        assert_eq!(b.design_capacity_mwh, Some(56047));
        assert_eq!(b.full_charge_capacity_mwh, Some(30000));
        let wear = b.wear_percent().unwrap();
        assert!((wear - 46.47).abs() < 0.01, "{wear}");
    }

    #[test]
    fn sums_two_batteries() {
        let xml = "<Batteries><Battery><DesignCapacity>100</DesignCapacity>\
                   <FullChargeCapacity>80</FullChargeCapacity></Battery>\
                   <Battery><DesignCapacity>100</DesignCapacity>\
                   <FullChargeCapacity>60</FullChargeCapacity></Battery></Batteries>";
        let b = parse_battery_report(xml);
        assert_eq!(b.design_capacity_mwh, Some(200));
        assert_eq!(b.wear_percent(), Some(30.0));
    }

    #[test]
    fn no_battery_and_garbage() {
        assert_eq!(
            parse_battery_report("<Batteries></Batteries>").present,
            Some(false)
        );
        assert_eq!(parse_battery_report("not xml").present, None);
    }

    #[test]
    fn new_battery_wear_is_not_negative() {
        let b = BatteryInfo {
            present: Some(true),
            design_capacity_mwh: Some(100),
            full_charge_capacity_mwh: Some(105),
        };
        assert_eq!(b.wear_percent(), Some(0.0));
    }

    #[test]
    fn decodes_utf16_and_bom() {
        let mut utf16 = vec![0xFF, 0xFE];
        for u in "<a>".encode_utf16() {
            utf16.extend_from_slice(&u.to_le_bytes());
        }
        assert_eq!(decode_report(&utf16), "<a>");
        assert_eq!(decode_report(b"\xEF\xBB\xBF<a>"), "<a>");
    }
}
