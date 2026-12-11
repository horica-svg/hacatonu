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
    pub scoring: Scoring,
    pub reminder: Reminder,
}

/// Reboot reminder settings (`reminder.rs`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Reminder {
    /// Minimum hours between two reminders (snooze is always 2 hours).
    pub interval_hours: i64,
}

impl Default for Reminder {
    fn default() -> Self {
        Self { interval_hours: 4 }
    }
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
    /// How many days of the System event log are examined.
    pub event_window_days: u32,
    /// Blue screens in the window from which a warning is raised.
    pub bsod_warning_count: u32,
    /// Blue screens in the window from which the finding becomes critical.
    pub bsod_critical_count: u32,
    /// Unexpected shutdowns in the window from which a warning is raised.
    pub unexpected_shutdown_warning_count: u32,
    /// Hottest thermal zone (°C) from which a warning is raised. Modern
    /// laptop CPUs routinely reach ~90 °C under moderate load without
    /// throttling, so the default is 95 °C; active thermal limiting is
    /// always reported regardless of this value.
    pub temperature_warning_celsius: f64,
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
            event_window_days: 30,
            bsod_warning_count: 1,
            bsod_critical_count: 3,
            unexpected_shutdown_warning_count: 3,
            temperature_warning_celsius: 95.0,
        }
    }
}

/// Extensions that are never cleaned, whatever the configuration says:
/// user documents, archives, mailboxes, password vaults and databases.
pub const ALWAYS_EXCLUDED_EXTENSIONS: &[&str] = &[
    ".docx", ".doc", ".docm", ".xlsx", ".xls", ".xlsm", ".csv", ".pptx", ".ppt", ".pdf", ".odt",
    ".ods", ".odp", ".rtf", ".vsdx", ".one", ".msg", ".eml", ".pst", ".ost", ".kdbx", ".kdb",
    ".psd", ".ai", ".zip", ".7z", ".rar", ".tar", ".gz", ".accdb", ".mdb", ".sqlite", ".db",
];

/// Weights and limits of the cleanup safety score (`cleanup/scoring.rs`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Scoring {
    /// File is in a known cache or temp location.
    pub known_location: u32,
    /// Extension typical of temporary files.
    pub temp_extension: u32,
    /// Last modified more than `old_after_days` ago.
    pub old_file: u32,
    /// File name looks generated (entropy above `entropy_threshold`).
    pub generated_name: u32,
    pub old_after_days: i64,
    /// Bits per character.
    pub entropy_threshold: f64,
    /// Minimum score for "safe" (the only class that is ever deleted).
    pub safe_min: u32,
    /// Minimum score for "review".
    pub review_min: u32,
    pub temp_extensions: Vec<String>,
    /// Added to [`ALWAYS_EXCLUDED_EXTENSIONS`]; the built-in list cannot be reduced.
    pub extra_excluded_extensions: Vec<String>,
}

impl Default for Scoring {
    fn default() -> Self {
        Self {
            known_location: 40,
            temp_extension: 20,
            old_file: 15,
            generated_name: 10,
            old_after_days: 90,
            entropy_threshold: 3.5,
            safe_min: 75,
            review_min: 50,
            temp_extensions: [".tmp", ".log", ".etl", ".cache", ".dmp"]
                .map(String::from)
                .to_vec(),
            extra_excluded_extensions: Vec::new(),
        }
    }
}

impl Scoring {
    /// True if files with this extension (lower-case, with dot) must be excluded.
    pub fn is_excluded_extension(&self, ext: &str) -> bool {
        ALWAYS_EXCLUDED_EXTENSIONS.contains(&ext)
            || self
                .extra_excluded_extensions
                .iter()
                .any(|e| e.eq_ignore_ascii_case(ext))
    }

    pub fn is_temp_extension(&self, ext: &str) -> bool {
        self.temp_extensions
            .iter()
            .any(|e| e.eq_ignore_ascii_case(ext))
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
        if !(1..=365).contains(&t.event_window_days) {
            bail!("thresholds.event_window_days trebuie să fie între 1 și 365");
        }
        if t.bsod_warning_count == 0 || t.unexpected_shutdown_warning_count == 0 {
            bail!("pragurile pentru blue screen și opriri neașteptate trebuie să fie cel puțin 1");
        }
        if t.bsod_critical_count < t.bsod_warning_count {
            bail!("thresholds.bsod_critical_count nu poate fi mai mic decât bsod_warning_count");
        }
        if !(30.0..=150.0).contains(&t.temperature_warning_celsius) {
            bail!("thresholds.temperature_warning_celsius trebuie să fie între 30 și 150");
        }
        let s = &self.scoring;
        for (name, value) in [
            ("known_location", s.known_location),
            ("temp_extension", s.temp_extension),
            ("old_file", s.old_file),
            ("generated_name", s.generated_name),
            ("safe_min", s.safe_min),
            ("review_min", s.review_min),
        ] {
            if value > 100 {
                bail!("scoring.{name} trebuie să fie între 0 și 100 (valoare: {value})");
            }
        }
        if s.review_min >= s.safe_min {
            bail!("scoring.review_min trebuie să fie mai mic decât scoring.safe_min");
        }
        if s.old_after_days < 1 {
            bail!("scoring.old_after_days trebuie să fie cel puțin 1");
        }
        if !(0.0..=32.0).contains(&s.entropy_threshold) {
            bail!("scoring.entropy_threshold trebuie să fie între 0 și 32");
        }
        for ext in s.temp_extensions.iter().chain(&s.extra_excluded_extensions) {
            if !ext.starts_with('.') || ext.len() < 2 {
                bail!("extensia „{ext}” trebuie să înceapă cu punct, de exemplu „.tmp”");
            }
        }
        if !(1..=168).contains(&self.reminder.interval_hours) {
            bail!("reminder.interval_hours trebuie să fie între 1 și 168");
        }
        // A temp extension must not override the built-in exclusions.
        if let Some(ext) = s
            .temp_extensions
            .iter()
            .find(|e| s.is_excluded_extension(&e.to_lowercase()))
        {
            bail!("extensia „{ext}” este protejată și nu poate fi considerată temporară");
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
    fn scoring_defaults_match_the_brief() {
        let s = Scoring::default();
        assert_eq!(
            (
                s.known_location,
                s.temp_extension,
                s.old_file,
                s.generated_name
            ),
            (40, 20, 15, 10)
        );
        assert_eq!((s.safe_min, s.review_min, s.old_after_days), (75, 50, 90));
        assert!(s.is_temp_extension(".ETL"));
        assert!(s.is_excluded_extension(".kdbx"));
    }

    #[test]
    fn scoring_weights_are_configurable() {
        let text = "[scoring]\nknown_location = 50\ntemp_extensions = [\".tmp\", \".bak\"]\n";
        let config = Config::from_toml_str(text).unwrap();
        assert_eq!(config.scoring.known_location, 50);
        assert!(config.scoring.is_temp_extension(".bak"));
        assert!(!config.scoring.is_temp_extension(".log"));
        assert_eq!(config.scoring.safe_min, 75);
    }

    #[test]
    fn extra_exclusions_add_to_builtin_list() {
        let config =
            Config::from_toml_str("[scoring]\nextra_excluded_extensions = [\".dwg\"]\n").unwrap();
        assert!(config.scoring.is_excluded_extension(".dwg"));
        assert!(config.scoring.is_excluded_extension(".docx"));
    }

    #[test]
    fn invalid_scoring_is_rejected() {
        for text in [
            "[scoring]\nsafe_min = 40\nreview_min = 50\n",
            "[scoring]\nknown_location = 101\n",
            "[scoring]\ntemp_extensions = [\"tmp\"]\n",
            "[scoring]\ntemp_extensions = [\".zip\"]\n",
            "[scoring]\nold_after_days = 0\n",
        ] {
            assert!(Config::from_toml_str(text).is_err(), "accepted: {text}");
        }
    }

    #[test]
    fn reminder_interval() {
        assert_eq!(Config::default().reminder.interval_hours, 4);
        let c = Config::from_toml_str("[reminder]\ninterval_hours = 8\n").unwrap();
        assert_eq!(c.reminder.interval_hours, 8);
        assert!(Config::from_toml_str("[reminder]\ninterval_hours = 0\n").is_err());
    }

    #[test]
    fn example_file_matches_defaults() {
        let text = include_str!("../config.example.toml");
        assert_eq!(Config::from_toml_str(text).unwrap(), Config::default());
    }

    #[test]
    fn health_event_thresholds() {
        let t = Config::default().thresholds;
        assert_eq!(
            (
                t.event_window_days,
                t.bsod_warning_count,
                t.bsod_critical_count
            ),
            (30, 1, 3)
        );
        assert!(Config::from_toml_str("[thresholds]\nbsod_warning_count = 0\n").is_err());
        assert!(Config::from_toml_str("[thresholds]\nbsod_critical_count = 0\n").is_err());
        assert!(Config::from_toml_str("[thresholds]\nevent_window_days = 0\n").is_err());
        assert!(
            Config::from_toml_str("[thresholds]\ntemperature_warning_celsius = 200\n").is_err()
        );
    }

    #[test]
    fn explicit_missing_file_is_an_error() {
        assert!(load(Some(Path::new("definitely-missing-laptopcare.toml"))).is_err());
    }
}
