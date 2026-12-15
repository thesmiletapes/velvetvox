use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::params::DspParams;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    /// Preferred capture device name substring or exact name.
    pub input_device: Option<String>,
    /// 0 = Channel 1 (XLR Mic on Scarlett Solo), 1 = Channel 2.
    pub input_channel: u8,
    /// Preferred virtual output device name substring or exact name.
    pub output_device: Option<String>,
    /// Preferred headphone/speaker monitor device for Sound Check.
    pub monitor_device: Option<String>,
    /// Launch automatically with Windows (HKCU\...\Run), false by default.
    pub autostart: bool,
    /// Remembered DSP flow parameters.
    pub dsp: DspParams,
}

impl AppConfig {
    /// Returns `%APPDATA%\velvetvox\config.toml` on Windows or `$XDG_CONFIG_HOME/velvetvox/config.toml`.
    pub fn default_path() -> PathBuf {
        if let Some(appdata) = std::env::var_os("APPDATA") {
            return PathBuf::from(appdata).join("velvetvox").join("config.toml");
        }
        if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME") {
            return PathBuf::from(xdg).join("velvetvox").join("config.toml");
        }
        if let Some(home) = std::env::var_os("HOME") {
            return PathBuf::from(home)
                .join(".config")
                .join("velvetvox")
                .join("config.toml");
        }
        PathBuf::from("config.toml")
    }

    pub fn load_from(path: &Path) -> Self {
        let Ok(raw) = fs::read_to_string(path) else {
            return Self::default();
        };
        toml::from_str(&raw).unwrap_or_default()
    }

    pub fn save_to(&self, path: &Path) -> io::Result<()> {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)?;
        }
        let body = toml::to_string_pretty(self).map_err(io::Error::other)?;
        let tmp = path.with_extension("toml.tmp");
        fs::write(&tmp, body)?;
        fs::rename(&tmp, path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_config_file() {
        let dir = std::env::temp_dir().join(format!("velvetvox_cfg_{}", std::process::id()));
        let path = dir.join("config.toml");
        let mut cfg = AppConfig::default();
        cfg.dsp.hpf_hz = 95.0;

        cfg.save_to(&path).expect("save config");
        let loaded = AppConfig::load_from(&path);
        assert_eq!(cfg, loaded);

        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn missing_file_returns_defaults() {
        let path = std::env::temp_dir().join("velvetvox_nonexistent_12345.toml");
        let loaded = AppConfig::load_from(&path);
        assert_eq!(loaded, AppConfig::default());
        assert!(!loaded.autostart);
    }
}
