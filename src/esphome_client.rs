use crate::config::AppConfig;
use reqwest::blocking::Client;
use serde::Deserialize;
use std::time::Duration;

#[derive(Debug, Clone)]
pub struct ClientResult {
    pub ok: bool,
    pub message: String,
}

#[derive(Debug, Deserialize)]
struct BinarySensorState {
    value: Option<bool>,
    state: Option<String>,
}

pub struct ESPHomeClient {
    http: Client,
    config: AppConfig,
}

impl ESPHomeClient {
    pub fn new(config: AppConfig) -> Self {
        let timeout = Duration::from_secs(config.request_timeout_sec.max(1));
        let http = Client::builder()
            .timeout(timeout)
            .build()
            .unwrap_or_else(|_| Client::new());
        Self { http, config }
    }

    pub fn update_config(&mut self, config: AppConfig) {
        let timeout = Duration::from_secs(config.request_timeout_sec.max(1));
        if let Ok(http) = Client::builder().timeout(timeout).build() {
            self.http = http;
        }
        self.config = config;
    }

    fn url(&self, path: &str) -> String {
        let clean = if path.starts_with('/') {
            path.to_string()
        } else {
            format!("/{path}")
        };
        format!("{}{clean}", self.config.base_url())
    }

    fn apply_auth(&self, req: reqwest::blocking::RequestBuilder) -> reqwest::blocking::RequestBuilder {
        if !self.config.username.is_empty() || !self.config.password.is_empty() {
            req.basic_auth(&self.config.username, Some(&self.config.password))
        } else {
            req
        }
    }

    fn encode_entity_id(id: &str) -> String {
        id.trim().replace(' ', "%20")
    }

    pub fn press_button(&self, button_id: &str) -> ClientResult {
        let encoded = Self::encode_entity_id(button_id);
        let url = self.url(&format!("/button/{encoded}/press"));
        let req = self.apply_auth(self.http.post(&url));
        match req.send() {
            Ok(resp) if resp.status().is_success() => ClientResult {
                ok: true,
                message: format!("Triggered {button_id}"),
            },
            Ok(resp) => ClientResult {
                ok: false,
                message: format!("SLWF-08 returned HTTP {} for {button_id}", resp.status().as_u16()),
            },
            Err(err) => ClientResult {
                ok: false,
                message: format!("Connection error ({url}): {err}"),
            },
        }
    }

    pub fn wake_tv(&self) -> ClientResult {
        self.press_button(&self.config.wake_button_id)
    }

    pub fn standby_tv(&self) -> ClientResult {
        self.press_button(&self.config.standby_button_id)
    }

    pub fn poll_tv_power(&self) -> ClientResult {
        self.press_button(&self.config.poll_button_id)
    }

    pub fn switch_hdmi_input(&self, hdmi_port: u8) -> ClientResult {
        if !(1..=4).contains(&hdmi_port) {
            return ClientResult {
                ok: false,
                message: format!("Invalid HDMI port: {hdmi_port} (must be 1-4)"),
            };
        }
        self.press_button(&format!("TV Input HDMI {hdmi_port}"))
    }

    pub fn get_tv_power_state(&self) -> (Option<bool>, String) {
        let encoded = Self::encode_entity_id(&self.config.power_sensor_id);
        let url = self.url(&format!("/binary_sensor/{encoded}"));
        let req = self.apply_auth(self.http.get(&url));
        match req.send() {
            Ok(resp) if resp.status().is_success() => match resp.json::<BinarySensorState>() {
                Ok(data) => {
                    if let Some(v) = data.value {
                        return (Some(v), if v { "ON".into() } else { "OFF".into() });
                    }
                    let state_str = data.state.unwrap_or_default().to_uppercase();
                    match state_str.as_str() {
                        "ON" => (Some(true), "ON".into()),
                        "OFF" => (Some(false), "OFF".into()),
                        _ => (None, format!("Unknown state: {state_str}")),
                    }
                }
                Err(err) => (None, format!("Error parsing JSON: {err}")),
            },
            Ok(resp) => (None, format!("HTTP {}", resp.status().as_u16())),
            Err(err) => (None, format!("Error: {err}")),
        }
    }

    pub fn test_connection(&self) -> ClientResult {
        let encoded = Self::encode_entity_id(&self.config.power_sensor_id);
        let url = self.url(&format!("/binary_sensor/{encoded}"));
        let req = self.apply_auth(self.http.get(&url));
        match req.send() {
            Ok(resp) if resp.status().is_success() => {
                if let Ok(data) = resp.json::<BinarySensorState>() {
                    let st = data.state.unwrap_or_else(|| "unknown".into());
                    return ClientResult {
                        ok: true,
                        message: format!("Connected! LG TV state: {st}"),
                    };
                }
                ClientResult {
                    ok: true,
                    message: "Connected to SLWF-08!".into(),
                }
            }
            Ok(resp) if resp.status().as_u16() == 401 => ClientResult {
                ok: false,
                message: "Authentication failed (HTTP 401)".into(),
            },
            Ok(resp) => ClientResult {
                ok: false,
                message: format!("HTTP {}", resp.status().as_u16()),
            },
            Err(err) => ClientResult {
                ok: false,
                message: format!("Unreachable: {err}"),
            },
        }
    }
}
