use crate::config::AppConfig;
use crate::esphome_client::{ClientResult, ESPHomeClient};
use chrono::Local;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub struct SharedState {
    pub config: AppConfig,
    pub paused: bool,
    pub tv_is_on: Option<bool>,
    pub connected: Option<bool>,
    pub logs: VecDeque<String>,
    last_action: Option<String>,
    last_action_time: Option<Instant>,
    pub idle_sleeping: bool,
}

impl SharedState {
    pub fn new(config: AppConfig) -> Self {
        Self {
            config,
            paused: false,
            tv_is_on: None,
            connected: None,
            logs: VecDeque::with_capacity(500),
            last_action: None,
            last_action_time: None,
            idle_sleeping: false,
        }
    }
}

#[derive(Clone)]
pub struct CompanionController {
    pub state: Arc<Mutex<SharedState>>,
    client: Arc<Mutex<ESPHomeClient>>,
}

impl CompanionController {
    pub fn new(config: AppConfig) -> Self {
        let client = ESPHomeClient::new(config.clone());
        Self {
            state: Arc::new(Mutex::new(SharedState::new(config))),
            client: Arc::new(Mutex::new(client)),
        }
    }

    pub fn log(&self, message: &str) {
        let stamp = Local::now().format("%H:%M:%S");
        let line = format!("[{stamp}] {message}");
        if let Ok(mut st) = self.state.lock() {
            if st.logs.len() >= 500 {
                st.logs.pop_front();
            }
            st.logs.push_back(line);
        }
    }

    pub fn get_logs(&self) -> Vec<String> {
        self.state
            .lock()
            .map(|s| s.logs.iter().cloned().collect())
            .unwrap_or_default()
    }

    pub fn update_config(&self, config: AppConfig) {
        if let Ok(mut st) = self.state.lock() {
            st.config = config.clone();
        }
        if let Ok(mut cl) = self.client.lock() {
            cl.update_config(config);
        }
        self.log("Configuration updated");
    }

    pub fn set_paused(&self, paused: bool) {
        if let Ok(mut st) = self.state.lock() {
            st.paused = paused;
        }
        self.log(if paused { "Automation PAUSED" } else { "Automation RESUMED" });
    }

    pub fn is_paused(&self) -> bool {
        self.state.lock().map(|s| s.paused).unwrap_or(false)
    }

    pub fn refresh_status(&self) -> (Option<bool>, String) {
        let (tv_state, msg) = {
            let cl = self.client.lock().unwrap();
            cl.get_tv_power_state()
        };
        if let Ok(mut st) = self.state.lock() {
            st.connected = Some(tv_state.is_some() || !msg.starts_with("Error:"));
            if tv_state.is_some() {
                st.tv_is_on = tv_state;
            }
        }
        (tv_state, msg)
    }

    pub fn test_connection(&self) -> ClientResult {
        let cl = self.client.lock().unwrap();
        cl.test_connection()
    }

    pub fn switch_hdmi_input(&self, port: u8) -> ClientResult {
        let cl = self.client.lock().unwrap();
        cl.switch_hdmi_input(port)
    }

    fn is_debounced(&self, action: &str) -> bool {
        if let Ok(mut st) = self.state.lock() {
            let now = Instant::now();
            if st.last_action.as_deref() == Some(action) {
                if let Some(prev) = st.last_action_time {
                    if now.duration_since(prev).as_secs_f64() < st.config.debounce_seconds {
                        return true;
                    }
                }
            }
            st.last_action = Some(action.to_string());
            st.last_action_time = Some(now);
        }
        false
    }

    pub fn wake_tv(&self, reason: &str, force: bool) -> ClientResult {
        if !force && self.is_debounced("wake") {
            self.log(&format!("Wake skipped (debounced): {reason}"));
            return ClientResult { ok: true, message: "Debounced".into() };
        }

        let (check_state, hdmi_input, switch_delay_ms) = {
            let st = self.state.lock().unwrap();
            (st.config.check_state_before_send, st.config.pc_hdmi_input, st.config.input_switch_delay_ms)
        };

        if !force && check_state {
            let (tv_on, _) = self.client.lock().unwrap().get_tv_power_state();
            if tv_on == Some(true) {
                if let Ok(mut st) = self.state.lock() {
                    st.tv_is_on = Some(true);
                    st.connected = Some(true);
                }
                self.log(&format!("Wake skipped (TV already ON): {reason}"));
                return ClientResult { ok: true, message: "TV already ON".into() };
            }
        }

        self.log(&format!("Sending TV Wake ({reason})..."));
        let mut res = self.client.lock().unwrap().wake_tv();
        if !res.ok {
            // Brief retry in case network interface is still coming up after sleep/resume
            std::thread::sleep(Duration::from_millis(1500));
            res = self.client.lock().unwrap().wake_tv();
        }
        if let Ok(mut st) = self.state.lock() {
            st.connected = Some(res.ok);
            if res.ok {
                st.tv_is_on = Some(true);
                st.idle_sleeping = false;
            }
        }
        if res.ok {
            self.log("TV Wake sent successfully");
            if (1..=4).contains(&hdmi_input) {
                std::thread::sleep(Duration::from_millis(switch_delay_ms));
                let inp_res = self.client.lock().unwrap().switch_hdmi_input(hdmi_input);
                if inp_res.ok {
                    self.log(&format!("Switched TV input to HDMI {hdmi_input}"));
                } else {
                    self.log(&format!("HDMI input switch failed: {}", inp_res.message));
                }
            }
        } else {
            self.log(&format!("TV Wake failed: {}", res.message));
        }
        res
    }

    pub fn sleep_tv(&self, reason: &str, force: bool) -> ClientResult {
        if !force && self.is_debounced("sleep") {
            self.log(&format!("Sleep skipped (debounced): {reason}"));
            return ClientResult { ok: true, message: "Debounced".into() };
        }

        let check_state = self.state.lock().unwrap().config.check_state_before_send;
        if !force && check_state {
            let (tv_on, _) = self.client.lock().unwrap().get_tv_power_state();
            if tv_on == Some(false) {
                if let Ok(mut st) = self.state.lock() {
                    st.tv_is_on = Some(false);
                    st.connected = Some(true);
                }
                self.log(&format!("Sleep skipped (TV already in Standby): {reason}"));
                return ClientResult { ok: true, message: "TV already OFF".into() };
            }
        }

        self.log(&format!("Sending TV Standby ({reason})..."));
        let res = self.client.lock().unwrap().standby_tv();
        if let Ok(mut st) = self.state.lock() {
            st.connected = Some(res.ok);
            if res.ok {
                st.tv_is_on = Some(false);
            }
        }
        if res.ok {
            self.log("TV Standby sent successfully");
        } else {
            self.log(&format!("TV Standby failed: {}", res.message));
        }
        res
    }

    pub fn handle_event(&self, event: PowerEvent) {
        let (paused, cfg) = {
            let st = self.state.lock().unwrap();
            (st.paused, st.config.clone())
        };
        if paused {
            return;
        }
        match event {
            PowerEvent::DisplayOn if cfg.wake_on_display_on => {
                // Always send Wake on DisplayOn in case tv_power sensor lagged behind deep standby
                self.wake_tv("OS Display On", true);
            }
            PowerEvent::DisplayOff if cfg.sleep_on_display_off => {
                self.sleep_tv("OS Display Off", false);
            }
            PowerEvent::Suspend if cfg.sleep_on_suspend => {
                self.sleep_tv("PC Suspend / Sleep", false);
            }
            PowerEvent::Resume if cfg.wake_on_resume => {
                self.wake_tv("PC Resume", true);
            }
            PowerEvent::Shutdown if cfg.sleep_on_shutdown => {
                self.sleep_tv("PC Shutdown / Logoff", true);
            }
            PowerEvent::SessionLock if cfg.sleep_on_lock => {
                self.sleep_tv("Session Locked", false);
            }
            PowerEvent::SessionUnlock if cfg.wake_on_unlock => {
                self.wake_tv("Session Unlocked", false);
            }
            _ => {}
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub enum PowerEvent {
    DisplayOn,
    DisplayOff,
    Suspend,
    Resume,
    Shutdown,
    SessionLock,
    SessionUnlock,
}
