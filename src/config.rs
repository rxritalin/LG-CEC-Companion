use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub host: String,
    pub port: u16,
    pub username: String,
    pub password: String,
    pub request_timeout_sec: u64,

    pub wake_button_id: String,
    pub standby_button_id: String,
    pub poll_button_id: String,
    pub power_sensor_id: String,

    pub pc_hdmi_input: u8,
    pub input_switch_delay_ms: u64,

    pub wake_on_boot: bool,
    pub wake_on_resume: bool,
    pub wake_on_display_on: bool,
    pub sleep_on_display_off: bool,
    pub sleep_on_suspend: bool,
    pub sleep_on_shutdown: bool,
    pub sleep_on_lock: bool,
    pub sleep_displays_on_lock: bool,
    pub wake_on_unlock: bool,

    pub idle_timeout_minutes: u32,
    pub debounce_seconds: f64,
    pub check_state_before_send: bool,
    pub start_with_windows: bool,
    pub start_minimized: bool,
    pub portable_mode: bool,
    pub install_dir: String,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            host: "esp-cec.local".to_string(),
            port: 80,
            username: String::new(),
            password: String::new(),
            request_timeout_sec: 3,
            wake_button_id: "TV Power On".to_string(),
            standby_button_id: "TV Standby".to_string(),
            poll_button_id: "Poll TV Power".to_string(),
            power_sensor_id: "LG TV Power".to_string(),
            pc_hdmi_input: 0,
            input_switch_delay_ms: 1500,
            wake_on_boot: true,
            wake_on_resume: true,
            wake_on_display_on: true,
            sleep_on_display_off: true,
            sleep_on_suspend: true,
            sleep_on_shutdown: true,
            sleep_on_lock: false,
            sleep_displays_on_lock: false,
            wake_on_unlock: false,
            idle_timeout_minutes: 0,
            debounce_seconds: 2.0,
            check_state_before_send: true,
            start_with_windows: false,
            start_minimized: false,
            portable_mode: false,
            install_dir: String::new(),
        }
    }
}

impl AppConfig {
    pub fn default_path() -> PathBuf {
        if let Some(dirs) = ProjectDirs::from("", "", "LG-CEC-Companion") {
            dirs.config_dir().join("config.json")
        } else {
            PathBuf::from("config.json")
        }
    }

    pub fn base_url(&self) -> String {
        let clean = self.host.trim().trim_end_matches('/');
        if clean.starts_with("http://") || clean.starts_with("https://") {
            let after_scheme = clean.split("//").nth(1).unwrap_or("");
            if after_scheme.contains(':') {
                clean.to_string()
            } else {
                format!("{clean}:{}", self.port)
            }
        } else {
            format!("http://{clean}:{}", self.port)
        }
    }

    pub fn load_from(path: &Path) -> Self {
        if let Ok(raw) = fs::read_to_string(path) {
            if let Ok(mut cfg) = serde_json::from_str::<AppConfig>(&raw) {
                // Migrate legacy snake_case defaults to ESPHome 2026+ name-based IDs
                if cfg.wake_button_id == "tv_power_on" {
                    cfg.wake_button_id = "TV Power On".into();
                }
                if cfg.standby_button_id == "tv_standby" {
                    cfg.standby_button_id = "TV Standby".into();
                }
                if cfg.poll_button_id == "poll_tv_power" {
                    cfg.poll_button_id = "Poll TV Power".into();
                }
                if cfg.power_sensor_id == "lg_tv_power" {
                    cfg.power_sensor_id = "LG TV Power".into();
                }
                return cfg;
            }
        }
        Self::default()
    }

    pub fn load() -> Self {
        Self::load_from(&Self::default_path())
    }

    pub fn save_to(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("Failed to create config dir: {e}"))?;
        }
        let json = serde_json::to_string_pretty(self).map_err(|e| format!("Serialize error: {e}"))?;
        fs::write(path, json).map_err(|e| format!("Failed to write config: {e}"))
    }

    pub fn service_config_path() -> PathBuf {
        #[cfg(target_os = "windows")]
        {
            if let Some(pd) = std::env::var_os("PROGRAMDATA") {
                return PathBuf::from(pd).join("LG-CEC-Companion").join("config.json");
            }
        }
        #[cfg(target_os = "linux")]
        {
            return PathBuf::from("/etc/lg-cec-companion/config.json");
        }
        Self::default_path()
    }

    pub fn load_for_service() -> Self {
        let svc_path = Self::service_config_path();
        if svc_path.is_file() {
            return Self::load_from(&svc_path);
        }
        Self::load()
    }

    pub fn save(&self) -> Result<PathBuf, String> {
        let path = Self::default_path();
        self.save_to(&path)?;
        // Best-effort mirror to ProgramData so the SYSTEM Windows Service sees updates
        let svc_path = Self::service_config_path();
        if svc_path != path {
            let _ = self.save_to(&svc_path);
        }
        Ok(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_base_url_formats() {
        let mut cfg = AppConfig::default();
        cfg.host = "192.168.1.50".into();
        cfg.port = 80;
        assert_eq!(cfg.base_url(), "http://192.168.1.50:80");

        cfg.host = "slwf-08.local/".into();
        cfg.port = 8080;
        assert_eq!(cfg.base_url(), "http://slwf-08.local:8080");

        cfg.host = "http://192.168.1.50:8123".into();
        assert_eq!(cfg.base_url(), "http://192.168.1.50:8123");
    }

    #[test]
    fn test_save_and_load_roundtrip() {
        let dir = std::env::temp_dir().join("lg_cec_test_cfg");
        let path = dir.join("config.json");
        let mut cfg = AppConfig::default();
        cfg.host = "10.0.0.42".into();
        cfg.pc_hdmi_input = 2;
        cfg.sleep_on_lock = true;
        cfg.save_to(&path).unwrap();

        let loaded = AppConfig::load_from(&path);
        assert_eq!(loaded.host, "10.0.0.42");
        assert_eq!(loaded.pc_hdmi_input, 2);
        assert!(loaded.sleep_on_lock);
        let _ = fs::remove_dir_all(&dir);
    }
}
