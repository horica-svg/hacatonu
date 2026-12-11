//! Configuration: `config.toml` with built-in defaults.
//!
//! Every field has a default, so a missing file, a missing section or a
//! missing key all fall back to the values in code. Unknown keys are rejected
//! so that typos are reported instead of silently ignored.

use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};

/// File name looked up next to the executable when `--config` is not given.
pub const CONFIG_FILE_NAME: &str = "config.toml";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub thresholds: Thresholds,
}

/// Limits used by the rules engine (`rules.rs`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Thresholds {
    /// RAM usage (percent) above which a warning is raised.
    pub ram_warning_percent: f64,
    /// Free disk space (percent) below which a warning is raised.
    pub disk_warning_free_percent: f64,
    /// Free disk space (percent) below which the finding becomes critical.
    pub disk_critical_free_percent: f64,
    /// Uptime (days) above which a restart is recommended.
    pub uptime_warning_days: u64,
    /// Number of enabled startup items above which an info finding is raised.
    pub startup_items_info_count: usize,
    /// Battery wear (percent) above which an info finding is raised.
    pub battery_wear_info_percent: f64,
}

impl Default for Thresholds {
    fn default() -> Self {
        Self {
            ram_warning_percent: 85.0,
            disk_warning_free_percent: 10.0,
            disk_critical_free_percent: 5.0,
            uptime_warning_days: 7,
            startup_items_info_count: 5,
            battery_wear_info_percent: 40.0,
        }
    }
}

impl Config {
    /// Parses and validates configuration text.
    pub fn from_toml_str(text: &str) -> Result<Self> {
        let config: Config = toml::from_str(text).context("config.toml invalid")?;
        config.validate()?;
        Ok(config)
    }

    /// Checks that values are within sensible ranges.
    pub fn validate(&self) -> Result<()> {
        let t = &self.thresholds;
        for (name, value) in [
            ("ram_warning_percent", t.ram_warning_percent),
            ("disk_warning_free_percent", t.disk_warning_free_percent),
            ("disk_critical_free_percent", t.disk_critical_free_percent),
            ("battery_wear_info_percent", t.battery_wear_info_percent),
        ] {
            if !(0.0..=100.0).contains(&value) {
                bail!("thresholds.{name} trebuie să fie între 0 și 100 (valoare: {value})");
            }
        }
        if t.disk_critical_free_percent > t.disk_warning_free_percent {
            bail!("thresholds.disk_critical_free_percent nu poate fi mai mare decât disk_warning_free_percent");
        }
        Ok(())
    }
}

/// Where the configuration came from, for display.
#[derive(Debug, Clone, PartialEq)]
pub enum ConfigSource {
    File(PathBuf),
    Defaults,
    /// The file existed but could not be used; defaults were applied.
    InvalidFileUsedDefaults(PathBuf, String),
}

/// Loads the configuration.
///
/// * An explicit `--config` path must exist and be valid (error otherwise),
///   because the user asked for that file specifically.
/// * Otherwise `config.toml` next to the executable is used if present. If it
///   is invalid, defaults are used and the problem is reported, so that a
///   broken file never prevents an employee from running the tool.
/// * Otherwise built-in defaults are used.
pub fn load(explicit: Option<&Path>) -> Result<(Config, ConfigSource)> {
    if let Some(path) = explicit {
        let text = std::fs::read_to_string(path)
            .with_context(|| format!("nu pot citi fișierul de configurare {}", path.display()))?;
        let config = Config::from_toml_str(&text)
            .with_context(|| format!("fișierul de configurare {} este invalid", path.display()))?;
        return Ok((config, ConfigSource::File(path.to_path_buf())));
    }

    let Some(path) = default_config_path().filter(|p| p.is_file()) else {
        return Ok((Config::default(), ConfigSource::Defaults));
    };
    let parsed = std::fs::read_to_string(&path)
        .map_err(anyhow::Error::from)
        .and_then(|text| Config::from_toml_str(&text));
    Ok(match parsed {
        Ok(config) => (config, ConfigSource::File(path)),
        Err(err) => (
            Config::default(),
            ConfigSource::InvalidFileUsedDefaults(path, format!("{err:#}")),
        ),
    })
}

/// `config.toml` in the same folder as the running executable.
pub fn default_config_path() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join(CONFIG_FILE_NAME)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_file_gives_defaults() {
        assert_eq!(Config::from_toml_str("").unwrap(), Config::default());
    }

    #[test]
    fn partial_section_keeps_other_defaults() {
        let config = Config::from_toml_str("[thresholds]\nram_warning_percent = 90\n").unwrap();
        assert_eq!(config.thresholds.ram_warning_percent, 90.0);
        assert_eq!(config.thresholds.uptime_warning_days, 7);
    }

    #[test]
    fn unknown_key_is_rejected() {
        assert!(Config::from_toml_str("[thresholds]\nram_warnign_percent = 90\n").is_err());
    }

    #[test]
    fn out_of_range_percent_is_rejected() {
        assert!(Config::from_toml_str("[thresholds]\nram_warning_percent = 150\n").is_err());
    }

    #[test]
    fn critical_above_warning_is_rejected() {
        let text = "[thresholds]\ndisk_warning_free_percent = 5\ndisk_critical_free_percent = 10\n";
        assert!(Config::from_toml_str(text).is_err());
    }

    #[test]
    fn explicit_missing_file_is_an_error() {
        assert!(load(Some(Path::new("definitely-missing-laptopcare.toml"))).is_err());
    }
}
