use crate::config::AppConfig;
use crate::controller::CompanionController;
use crate::flasher::{
    export_firmware_bin, flash_slwf08, generate_api_key, list_serial_ports, ota_update_slwf08,
    SerialPortInfo,
};
use crate::installer::{default_install_dir, install_and_relaunch, should_prompt_install};
use crate::platform::{
    is_run_at_startup_enabled, is_service_installed, request_install_service,
    request_uninstall_service, set_run_at_startup,
};
use crate::tray::TrayHandle;
use crate::updater::{check_for_update, download_and_install_update, ReleaseInfo};
use eframe::egui;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tray_icon::menu::MenuEvent;

#[derive(PartialEq, Eq, Clone, Copy)]
enum Tab {
    Dashboard,
    SetupFlash,
    Connection,
    Power,
}

pub struct CompanionApp {
    controller: CompanionController,
    tray: Option<TrayHandle>,
    active_tab: Tab,
    draft: AppConfig,
    port_str: String,
    delay_str: String,
    idle_str: String,
    debounce_str: String,

    conn_feedback: Arc<Mutex<(String, bool)>>,
    serial_ports: Vec<SerialPortInfo>,
    selected_port_idx: usize,
    wifi_ssid: String,
    wifi_password: String,
    show_wifi_pw: bool,
    flash_hdmi_port: u8,
    api_key: String,
    flashing: Arc<Mutex<bool>>,
    flash_logs: Arc<Mutex<Vec<String>>>,
    flash_status: Arc<Mutex<(String, bool)>>,

    start_hidden: bool,
    applied_initial_visibility: bool,
    allow_quit: Arc<AtomicBool>,
    tray_thread_started: bool,
    service_installed: Arc<Mutex<bool>>,

    show_install_modal: bool,
    install_dir_input: String,
    install_error: String,

    available_update: Arc<Mutex<Option<ReleaseInfo>>>,
    update_status: Arc<Mutex<String>>,
    updating_now: Arc<Mutex<bool>>,
}

impl CompanionApp {
    pub fn new(controller: CompanionController, tray: Option<TrayHandle>, start_hidden: bool) -> Self {
        let mut draft = controller.state.lock().unwrap().config.clone();
        if is_run_at_startup_enabled() {
            draft.start_with_windows = true;
        }
        let port_str = draft.port.to_string();
        let delay_str = draft.input_switch_delay_ms.to_string();
        let idle_str = draft.idle_timeout_minutes.to_string();
        let debounce_str = draft.debounce_seconds.to_string();
        let serial_ports = list_serial_ports();
        let service_installed = Arc::new(Mutex::new(false));
        {
            let svc_flag = service_installed.clone();
            std::thread::spawn(move || {
                *svc_flag.lock().unwrap() = is_service_installed();
            });
        }

        let show_install_modal = should_prompt_install(&draft);
        let install_dir_input = default_install_dir().to_string_lossy().to_string();

        let available_update = Arc::new(Mutex::new(None));
        let update_status = Arc::new(Mutex::new(String::new()));
        {
            let upd = available_update.clone();
            let upd_st = update_status.clone();
            std::thread::spawn(move || {
                if let Ok(Some(rel)) = check_for_update() {
                    *upd_st.lock().unwrap() = format!("Update available: {}", rel.tag_name);
                    *upd.lock().unwrap() = Some(rel);
                }
            });
        }

        Self {
            controller,
            tray,
            active_tab: Tab::Dashboard,
            draft,
            port_str,
            delay_str,
            idle_str,
            debounce_str,
            conn_feedback: Arc::new(Mutex::new((String::new(), true))),
            serial_ports,
            selected_port_idx: 0,
            wifi_ssid: String::new(),
            wifi_password: String::new(),
            show_wifi_pw: false,
            flash_hdmi_port: 1,
            api_key: generate_api_key(),
            flashing: Arc::new(Mutex::new(false)),
            flash_logs: Arc::new(Mutex::new(Vec::new())),
            flash_status: Arc::new(Mutex::new((String::new(), true))),
            start_hidden,
            applied_initial_visibility: false,
            allow_quit: Arc::new(AtomicBool::new(false)),
            tray_thread_started: false,
            service_installed,
            show_install_modal,
            install_dir_input,
            install_error: String::new(),
            available_update,
            update_status,
            updating_now: Arc::new(Mutex::new(false)),
        }
    }

    fn save_draft(&mut self) {
        self.draft.port = self.port_str.trim().parse().unwrap_or(80);
        self.draft.input_switch_delay_ms = self.delay_str.trim().parse().unwrap_or(1500);
        self.draft.idle_timeout_minutes = self.idle_str.trim().parse().unwrap_or(0);
        self.draft.debounce_seconds = self.debounce_str.trim().parse().unwrap_or(2.0);

        let save_res = self.draft.save();
        self.controller.update_config(self.draft.clone());
        let startup_res = set_run_at_startup(self.draft.start_with_windows);

        let mut fb = self.conn_feedback.lock().unwrap();
        match (save_res, startup_res) {
            (Ok(path), Ok(st_msg)) => {
                *fb = (format!("Saved to {} ({st_msg})", path.display()), true);
            }
            (Err(e), _) | (_, Err(e)) => {
                *fb = (e, false);
            }
        }
        let ctrl = self.controller.clone();
        std::thread::spawn(move || {
            ctrl.refresh_status();
        });
    }

    fn start_tray_event_thread(&mut self, ctx: &egui::Context) {
        if self.tray_thread_started {
            return;
        }
        self.tray_thread_started = true;
        let Some(tray) = &self.tray else {
            return;
        };

        let open_id = tray.ids.open_id.clone();
        let wake_id = tray.ids.wake_id.clone();
        let sleep_id = tray.ids.sleep_id.clone();
        let pause_id = tray.ids.pause_id.clone();
        let refresh_id = tray.ids.refresh_id.clone();
        let exit_id = tray.ids.exit_id.clone();
        let ctrl = self.controller.clone();
        let allow_quit = self.allow_quit.clone();
        let ctx_clone = ctx.clone();

        std::thread::spawn(move || {
            let rx = MenuEvent::receiver();
            while let Ok(ev) = rx.recv() {
                if ev.id == open_id {
                    crate::platform::restore_main_window();
                    ctx_clone.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                    ctx_clone.send_viewport_cmd(egui::ViewportCommand::Focus);
                    ctx_clone.request_repaint();
                } else if ev.id == wake_id {
                    let c = ctrl.clone();
                    std::thread::spawn(move || {
                        c.wake_tv("Tray Menu", true);
                    });
                } else if ev.id == sleep_id {
                    let c = ctrl.clone();
                    std::thread::spawn(move || {
                        c.sleep_tv("Tray Menu", true);
                    });
                } else if ev.id == pause_id {
                    let next = !ctrl.is_paused();
                    ctrl.set_paused(next);
                    ctx_clone.request_repaint();
                } else if ev.id == refresh_id {
                    let c = ctrl.clone();
                    std::thread::spawn(move || {
                        c.refresh_status();
                    });
                } else if ev.id == exit_id {
                    allow_quit.store(true, Ordering::SeqCst);
                    ctx_clone.send_viewport_cmd(egui::ViewportCommand::Close);
                    ctx_clone.request_repaint();
                    std::thread::sleep(std::time::Duration::from_millis(250));
                    std::process::exit(0);
                }
            }
        });
    }
}

impl eframe::App for CompanionApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        #[cfg(target_os = "linux")]
        {
            while gtk::events_pending() {
                gtk::main_iteration_do(false);
            }
        }

        if !self.applied_initial_visibility {
            self.applied_initial_visibility = true;
            self.start_tray_event_thread(ctx);
            if self.start_hidden {
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            }
        }

        if let Some(tray) = &self.tray {
            tray.pause_item.set_text(if self.controller.is_paused() {
                "Resume Automation"
            } else {
                "Pause Automation"
            });
        }

        if ctx.input(|i| i.viewport().close_requested())
            && !self.allow_quit.load(Ordering::SeqCst)
            && self.tray.is_some()
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
        }

        egui::TopBottomPanel::top("header").show(ctx, |ui| {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.heading(format!("LG-CEC-Companion v{}", env!("CARGO_PKG_VERSION")));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let st = self.controller.state.lock().unwrap().clone();
                    let (label, color) = if st.paused {
                        ("PAUSED", egui::Color32::from_rgb(180, 140, 40))
                    } else if st.connected == Some(false) {
                        ("SLWF-08 Unreachable", egui::Color32::from_rgb(185, 65, 65))
                    } else if st.tv_is_on == Some(true) {
                        ("TV: ON", egui::Color32::from_rgb(46, 139, 87))
                    } else if st.tv_is_on == Some(false) {
                        ("TV: Standby", egui::Color32::from_rgb(45, 95, 145))
                    } else {
                        ("Status Unknown", egui::Color32::from_rgb(80, 86, 98))
                    };
                    egui::Frame::none()
                        .fill(color)
                        .rounding(6.0)
                        .inner_margin(egui::Margin::symmetric(10.0, 4.0))
                        .show(ui, |ui| {
                            ui.colored_label(egui::Color32::WHITE, label);
                        });
                });
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.selectable_value(&mut self.active_tab, Tab::Dashboard, "Dashboard & Logs");
                ui.selectable_value(&mut self.active_tab, Tab::SetupFlash, "Setup & Flash Stick");
                ui.selectable_value(&mut self.active_tab, Tab::Connection, "SLWF-08 Connection");
                ui.selectable_value(&mut self.active_tab, Tab::Power, "Power & Triggers");
            });
            ui.add_space(4.0);
        });

        egui::CentralPanel::default().show(ctx, |ui| match self.active_tab {
            Tab::Dashboard => self.ui_dashboard(ui),
            Tab::SetupFlash => self.ui_setup_flash(ui),
            Tab::Connection => self.ui_connection(ui),
            Tab::Power => self.ui_power(ui, ctx),
        });

        if self.show_install_modal {
            egui::Window::new("Install LG-CEC-Companion?")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    ui.label("You are running LG-CEC-Companion from a temporary/download folder.");
                    ui.label("Installing copies the app to a permanent folder and adds a Start Menu shortcut (recommended if you plan to use the Windows Service).");
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.label("Install Folder:");
                        ui.add(egui::TextEdit::singleline(&mut self.install_dir_input).desired_width(320.0));
                    });
                    if !self.install_error.is_empty() {
                        ui.colored_label(egui::Color32::from_rgb(224, 108, 117), &self.install_error);
                    }
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        if ui.button("Install & Add Shortcut (Recommended)").clicked() {
                            let target = PathBuf::from(self.install_dir_input.trim());
                            if let Err(err) = install_and_relaunch(&target, &mut self.draft) {
                                self.install_error = err;
                            }
                        }
                        if ui.button("Run Portable (Don't Install)").clicked() {
                            self.draft.portable_mode = true;
                            let _ = self.draft.save();
                            self.controller.update_config(self.draft.clone());
                            self.show_install_modal = false;
                        }
                    });
                });
        }
    }
}

impl CompanionApp {
    fn ui_dashboard(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if ui.button("Wake TV").clicked() {
                let ctrl = self.controller.clone();
                std::thread::spawn(move || {
                    ctrl.wake_tv("Dashboard Button", true);
                });
            }
            if ui.button("Sleep TV (Standby)").clicked() {
                let ctrl = self.controller.clone();
                std::thread::spawn(move || {
                    ctrl.sleep_tv("Dashboard Button", true);
                });
            }
            if ui.button("Poll Status").clicked() {
                let ctrl = self.controller.clone();
                std::thread::spawn(move || {
                    ctrl.refresh_status();
                });
            }
            let paused = self.controller.is_paused();
            let pause_lbl = if paused { "Resume Automation" } else { "Pause Automation" };
            if ui.button(pause_lbl).clicked() {
                self.controller.set_paused(!paused);
                if let Some(tray) = &self.tray {
                    tray.pause_item
                        .set_text(if !paused { "Resume Automation" } else { "Pause Automation" });
                }
            }
        });

        ui.add_space(8.0);
        ui.label(egui::RichText::new("Activity Log").strong());
        egui::ScrollArea::vertical()
            .stick_to_bottom(true)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for line in self.controller.get_logs() {
                    ui.monospace(line);
                }
            });
    }

    fn ui_setup_flash(&mut self, ui: &mut egui::Ui) {
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.heading("First-Time Setup: Program your SLWF-08 Stick");
            ui.label("1. Hold the 'FLH' (Flash) button on the SLWF-08 while plugging it into USB-C, then release.");
            ui.label("2. Click 'Refresh', enter your 2.4 GHz Wi-Fi details below, and click 'Program SLWF-08'.");
            ui.label("3. When done, unplug USB, move the stick to your LG TV's HDMI port + a 5V USB wall charger, and enable SIMPLINK.");
            ui.add_space(10.0);

            ui.horizontal(|ui| {
                ui.label("USB Serial Port:");
                let selected_text = self
                    .serial_ports
                    .get(self.selected_port_idx)
                    .map(|p| p.display_label())
                    .unwrap_or_else(|| "No USB serial ports found".to_string());
                egui::ComboBox::from_id_salt("usb_port_combo")
                    .selected_text(selected_text)
                    .width(280.0)
                    .show_ui(ui, |ui| {
                        for (idx, p) in self.serial_ports.iter().enumerate() {
                            ui.selectable_value(&mut self.selected_port_idx, idx, p.display_label());
                        }
                    });
                if ui.button("Refresh").clicked() {
                    self.serial_ports = list_serial_ports();
                    self.selected_port_idx = 0;
                }
                #[cfg(target_os = "linux")]
                if let Some(port) = self.serial_ports.get(self.selected_port_idx).cloned() {
                    if ui.button("Fix USB Permission").clicked() {
                        let st = self.flash_status.clone();
                        std::thread::spawn(move || {
                            let res = std::process::Command::new("pkexec")
                                .args(["chmod", "0666", &port.device])
                                .status();
                            match res {
                                Ok(s) if s.success() => {
                                    *st.lock().unwrap() = (format!("Granted permission on {}! Click Program SLWF-08.", port.device), true);
                                }
                                _ => {
                                    *st.lock().unwrap() = (format!("Could not grant permission. Run: sudo chmod 666 {}", port.device), false);
                                }
                            }
                        });
                    }
                }
            });

            ui.horizontal(|ui| {
                ui.label("Wi-Fi Name (SSID):");
                ui.text_edit_singleline(&mut self.wifi_ssid);
            });
            ui.horizontal(|ui| {
                ui.label("Wi-Fi Password:    ");
                ui.add(egui::TextEdit::singleline(&mut self.wifi_password).password(!self.show_wifi_pw));
                ui.checkbox(&mut self.show_wifi_pw, "Show");
            });
            ui.horizontal(|ui| {
                ui.label("PC's HDMI Input (Switch on Wake):");
                let hdmi_label = if self.flash_hdmi_port == 0 {
                    "Don't switch".to_string()
                } else {
                    format!("HDMI {}", self.flash_hdmi_port)
                };
                egui::ComboBox::from_id_salt("flash_hdmi_combo")
                    .selected_text(hdmi_label)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.flash_hdmi_port, 0, "Don't switch");
                        for p in 1..=4u8 {
                            ui.selectable_value(&mut self.flash_hdmi_port, p, format!("HDMI {p}"));
                        }
                    });
                ui.weak("(port your PC is plugged into)");
            });
            ui.horizontal(|ui| {
                ui.label("API Key (optional):");
                ui.text_edit_singleline(&mut self.api_key);
                if ui.button("New Key").clicked() {
                    self.api_key = generate_api_key();
                }
            });

            ui.add_space(8.0);
            let is_flashing = *self.flashing.lock().unwrap();
            ui.horizontal(|ui| {
                if ui.add_enabled(!is_flashing, egui::Button::new("Program SLWF-08")).clicked() {
                    if let Some(port) = self.serial_ports.get(self.selected_port_idx).cloned() {
                        let ssid = self.wifi_ssid.clone();
                        let pw = self.wifi_password.clone();
                        let hdmi = self.flash_hdmi_port;
                        let flashing = self.flashing.clone();
                        let logs = self.flash_logs.clone();
                        let status = self.flash_status.clone();
                        let ctrl = self.controller.clone();

                        *flashing.lock().unwrap() = true;
                        logs.lock().unwrap().clear();
                        *status.lock().unwrap() = ("Programming stick... please wait.".into(), true);

                        std::thread::spawn(move || {
                            let res = flash_slwf08(&port.device, &ssid, &pw, |line| {
                                logs.lock().unwrap().push(line.to_string());
                            });
                            match res {
                                Ok((msg, detected_host)) => {
                                    *status.lock().unwrap() = (msg, true);
                                    let mut cfg = ctrl.state.lock().unwrap().config.clone();
                                    if let Some(ip) = detected_host {
                                        cfg.host = ip;
                                    }
                                    cfg.pc_hdmi_input = hdmi;
                                    let _ = cfg.save();
                                    ctrl.update_config(cfg);
                                }
                                Err(err) => {
                                    *status.lock().unwrap() = (err, false);
                                }
                            }
                            *flashing.lock().unwrap() = false;
                        });
                    } else {
                        *self.flash_status.lock().unwrap() =
                            ("Plug in SLWF-08 and click Refresh first.".into(), false);
                    }
                }
                let (st_text, st_ok) = self.flash_status.lock().unwrap().clone();
                if !st_text.is_empty() {
                    let col = if st_ok {
                        egui::Color32::from_rgb(103, 213, 152)
                    } else {
                        egui::Color32::from_rgb(224, 108, 117)
                    };
                    ui.colored_label(col, st_text);
                }
            });

            ui.add_space(6.0);
            egui::ScrollArea::vertical()
                .max_height(180.0)
                .stick_to_bottom(true)
                .show(ui, |ui| {
                    for line in self.flash_logs.lock().unwrap().iter() {
                        ui.monospace(line);
                    }
                });
        });
    }

    fn ui_connection(&mut self, ui: &mut egui::Ui) {
        egui::ScrollArea::vertical().show(ui, |ui| {
            egui::Grid::new("conn_grid").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
                ui.label("SLWF-08 Host / IP:");
                ui.text_edit_singleline(&mut self.draft.host);
                ui.end_row();

                ui.label("HTTP Port:");
                ui.text_edit_singleline(&mut self.port_str);
                ui.end_row();

                ui.label("HTTP Username (optional):");
                ui.text_edit_singleline(&mut self.draft.username);
                ui.end_row();

                ui.label("HTTP Password (optional):");
                ui.add(egui::TextEdit::singleline(&mut self.draft.password).password(true));
                ui.end_row();

                ui.label("Switch TV Input on Wake:");
                let inp_label = if self.draft.pc_hdmi_input == 0 {
                    "Disabled".to_string()
                } else {
                    format!("HDMI {}", self.draft.pc_hdmi_input)
                };
                egui::ComboBox::from_id_salt("conn_hdmi_combo")
                    .selected_text(inp_label)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.draft.pc_hdmi_input, 0, "Disabled");
                        for p in 1..=4u8 {
                            ui.selectable_value(&mut self.draft.pc_hdmi_input, p, format!("HDMI {p}"));
                        }
                    });
                ui.end_row();

                ui.label("Input Switch Delay (ms):");
                ui.text_edit_singleline(&mut self.delay_str);
                ui.end_row();

                ui.label("Wake Button ID:");
                ui.text_edit_singleline(&mut self.draft.wake_button_id);
                ui.end_row();

                ui.label("Standby Button ID:");
                ui.text_edit_singleline(&mut self.draft.standby_button_id);
                ui.end_row();

                ui.label("Power Sensor ID:");
                ui.text_edit_singleline(&mut self.draft.power_sensor_id);
                ui.end_row();
            });

            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if ui.button("Test Connection").clicked() {
                    self.save_draft();
                    let ctrl = self.controller.clone();
                    let fb = self.conn_feedback.clone();
                    *fb.lock().unwrap() = ("Testing connection...".into(), true);
                    std::thread::spawn(move || {
                        let res = ctrl.test_connection();
                        *fb.lock().unwrap() = (res.message, res.ok);
                    });
                }
                if ui.button("Save Settings").clicked() {
                    self.save_draft();
                }
                if ui.button("Update Stick Firmware (OTA)").clicked() {
                    self.save_draft();
                    let cfg = self.draft.clone();
                    let fb = self.conn_feedback.clone();
                    *fb.lock().unwrap() = ("Uploading firmware OTA to SLWF-08...".into(), true);
                    std::thread::spawn(move || match ota_update_slwf08(&cfg) {
                        Ok(m) => *fb.lock().unwrap() = (m, true),
                        Err(e) => *fb.lock().unwrap() = (e, false),
                    });
                }
                if ui.button("Export Firmware (.bin)").clicked() {
                    let mut fb = self.conn_feedback.lock().unwrap();
                    match export_firmware_bin() {
                        Ok(path) => *fb = (format!("Exported firmware to {}", path.display()), true),
                        Err(e) => *fb = (e, false),
                    }
                }
            });

            let (msg, ok) = self.conn_feedback.lock().unwrap().clone();
            if !msg.is_empty() {
                let col = if ok {
                    egui::Color32::from_rgb(103, 213, 152)
                } else {
                    egui::Color32::from_rgb(224, 108, 117)
                };
                ui.colored_label(col, msg);
            }
        });
    }

    fn ui_power(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.checkbox(&mut self.draft.wake_on_boot, "Wake TV on PC Boot / App Start");
            ui.checkbox(&mut self.draft.wake_on_resume, "Wake TV on PC Resume from Sleep");
            ui.checkbox(&mut self.draft.wake_on_display_on, "Wake TV when OS turns Display On");
            ui.checkbox(&mut self.draft.sleep_on_display_off, "Sleep TV when OS turns Display Off (Monitor Sleep)");
            ui.checkbox(&mut self.draft.sleep_on_suspend, "Sleep TV when PC goes to Sleep / Hibernate");
            ui.checkbox(&mut self.draft.sleep_on_shutdown, "Sleep TV when PC Shuts Down / Logs Off");
            ui.checkbox(&mut self.draft.sleep_on_lock, "Sleep TV when Session is Locked");
            #[cfg(target_os = "windows")]
            ui.checkbox(
                &mut self.draft.sleep_displays_on_lock,
                "Put Windows displays to sleep when Session is Locked (2s delay, keeps Display On/Off in sync)",
            );
            ui.checkbox(&mut self.draft.wake_on_unlock, "Wake TV when Session is Unlocked");

            ui.add_space(10.0);
            ui.horizontal(|ui| {
                ui.label("Custom Idle Timeout (minutes, 0=off):");
                ui.text_edit_singleline(&mut self.idle_str);
            });
            ui.horizontal(|ui| {
                ui.label("Event Debounce (seconds):           ");
                ui.text_edit_singleline(&mut self.debounce_str);
            });

            ui.checkbox(&mut self.draft.check_state_before_send, "Check TV power state before sending Wake/Standby");
            ui.checkbox(&mut self.draft.start_with_windows, "Start Tray UI on OS Login");
            ui.checkbox(&mut self.draft.start_minimized, "Start minimized to system tray");

            #[cfg(any(target_os = "windows", target_os = "linux"))]
            {
                ui.add_space(10.0);
                ui.separator();
                ui.add_space(6.0);
                ui.label(egui::RichText::new("System Service (Wakes TV at Login Screen)").strong());
                let svc_installed = *self.service_installed.lock().unwrap();
                ui.horizontal(|ui| {
                    if svc_installed {
                        ui.colored_label(egui::Color32::from_rgb(103, 213, 152), "Service Status: Installed");
                        if ui.button("Uninstall Service").clicked() {
                            let fb = self.conn_feedback.clone();
                            let svc_flag = self.service_installed.clone();
                            std::thread::spawn(move || {
                                let res = request_uninstall_service();
                                match res {
                                    Ok(m) => *fb.lock().unwrap() = (m, true),
                                    Err(e) => *fb.lock().unwrap() = (e, false),
                                }
                                for _ in 0..10 {
                                    std::thread::sleep(std::time::Duration::from_millis(500));
                                    let installed = is_service_installed();
                                    *svc_flag.lock().unwrap() = installed;
                                    if !installed {
                                        *fb.lock().unwrap() = ("Windows Service uninstalled.".into(), true);
                                        break;
                                    }
                                }
                            });
                        }
                    } else {
                        ui.colored_label(egui::Color32::from_rgb(224, 168, 75), "Service Status: Not Installed");
                        if ui.button("Install & Start Service (Recommended)").clicked() {
                            self.save_draft();
                            let fb = self.conn_feedback.clone();
                            let svc_flag = self.service_installed.clone();
                            std::thread::spawn(move || {
                                let res = request_install_service();
                                match res {
                                    Ok(m) => *fb.lock().unwrap() = (m, true),
                                    Err(e) => *fb.lock().unwrap() = (e, false),
                                }
                                for _ in 0..10 {
                                    std::thread::sleep(std::time::Duration::from_millis(500));
                                    let installed = is_service_installed();
                                    *svc_flag.lock().unwrap() = installed;
                                    if installed {
                                        *fb.lock().unwrap() = ("Windows Service installed and started!".into(), true);
                                        break;
                                    }
                                }
                            });
                        }
                    }
                });
                let (msg, ok) = self.conn_feedback.lock().unwrap().clone();
                if !msg.is_empty() {
                    let col = if ok {
                        egui::Color32::from_rgb(103, 213, 152)
                    } else {
                        egui::Color32::from_rgb(224, 108, 117)
                    };
                    ui.colored_label(col, msg);
                }
            }

            ui.add_space(10.0);
            ui.separator();
            ui.add_space(6.0);
            ui.label(egui::RichText::new(format!("App Updates (Current: v{})", env!("CARGO_PKG_VERSION"))).strong());
            let upd_rel = self.available_update.lock().unwrap().clone();
            let upd_st = self.update_status.lock().unwrap().clone();
            let is_updating = *self.updating_now.lock().unwrap();
            ui.horizontal(|ui| {
                if ui.add_enabled(!is_updating, egui::Button::new("Check for Updates")).clicked() {
                    let upd = self.available_update.clone();
                    let st = self.update_status.clone();
                    *st.lock().unwrap() = "Checking GitHub Releases...".into();
                    std::thread::spawn(move || match check_for_update() {
                        Ok(Some(rel)) => {
                            *st.lock().unwrap() = format!("Update available: {}", rel.tag_name);
                            *upd.lock().unwrap() = Some(rel);
                        }
                        Ok(None) => {
                            *st.lock().unwrap() = "You are on the latest version.".into();
                            *upd.lock().unwrap() = None;
                        }
                        Err(e) => {
                            *st.lock().unwrap() = e;
                        }
                    });
                }
                if let Some(rel) = upd_rel {
                    if ui
                        .add_enabled(!is_updating, egui::Button::new(format!("Download & Install {}", rel.tag_name)))
                        .clicked()
                    {
                        let st = self.update_status.clone();
                        let flag = self.updating_now.clone();
                        *flag.lock().unwrap() = true;
                        *st.lock().unwrap() = format!("Downloading {}...", rel.tag_name);
                        std::thread::spawn(move || {
                            if let Err(e) = download_and_install_update(&rel) {
                                *st.lock().unwrap() = e;
                                *flag.lock().unwrap() = false;
                            }
                        });
                    }
                }
            });
            if !upd_st.is_empty() {
                ui.label(upd_st);
            }

            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if ui.button("Save Settings").clicked() {
                    self.save_draft();
                }
                if ui.button("Quit Application").clicked() {
                    self.allow_quit.store(true, Ordering::SeqCst);
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
        });
    }
}
