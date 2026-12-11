//! Well-known locations used by LaptopCare.

use std::env;
use std::path::PathBuf;

/// Name of the per-user application folder under `%LOCALAPPDATA%`.
pub const APP_DIR_NAME: &str = "LaptopCare";

/// Returns `%LOCALAPPDATA%\LaptopCare`, creating it if needed.
///
/// Falls back to the system temp directory when `%LOCALAPPDATA%` is not set
/// (for example when tests run on a non-Windows machine).
pub fn app_data_dir() -> std::io::Result<PathBuf> {
    let base = env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(env::temp_dir);
    let dir = base.join(APP_DIR_NAME);
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}
