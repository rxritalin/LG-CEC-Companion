#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod config;
mod controller;
mod esp8266_flash;
mod esphome_client;
mod flasher;
mod improv;
mod installer;
mod platform;
mod tray;
mod ui;
mod updater;

use clap::Parser;
use config::AppConfig;
use controller::CompanionController;
use esphome_client::ESPHomeClient;
use std::time::Duration;

#[derive(Parser, Debug)]
#[command(name = "lg-cec-companion", about = "LG-CEC-Companion for SMLIGHT SLWF-08")]
struct Cli {
    #[arg(long, help = "Send CEC Wake to the TV and exit")]
    wake: bool,
    #[arg(long, help = "Send CEC Standby to the TV and exit")]
    sleep: bool,
    #[arg(long, help = "Query TV power state and exit")]
    status: bool,
    #[arg(long, value_parser = clap::value_parser!(u8).range(1..=4), help = "Switch TV to HDMI 1-4 and exit")]
    input: Option<u8>,
    #[arg(long, help = "Start minimized in system tray")]
    tray: bool,
    #[arg(long, help = "Show settings window on startup")]
    show: bool,
    #[arg(long, hide = true)]
    service: bool,
    #[arg(long, help = "Install and start the Windows Service (pre-login boot wake)")]
    install_service: bool,
    #[arg(long, help = "Stop and uninstall the Windows Service")]
    uninstall_service: bool,
}

fn run_cli(cli: &Cli, config: &AppConfig) -> i32 {
    let client = ESPHomeClient::new(config.clone());
    if cli.wake {
        let res = client.wake_tv();
        println!("{}", res.message);
        if res.ok && (1..=4).contains(&config.pc_hdmi_input) {
            let inp = client.switch_hdmi_input(config.pc_hdmi_input);
            println!("{}", inp.message);
        }
        return if res.ok { 0 } else { 1 };
    }
    if cli.sleep {
        let res = client.standby_tv();
        println!("{}", res.message);
        return if res.ok { 0 } else { 1 };
    }
    if let Some(port) = cli.input {
        let res = client.switch_hdmi_input(port);
        println!("{}", res.message);
        return if res.ok { 0 } else { 1 };
    }
    if cli.status {
        let (state, msg) = client.get_tv_power_state();
        println!("LG TV Power: {msg}");
        return if state.is_some() { 0 } else { 1 };
    }
    0
}

fn main() -> eframe::Result<()> {
    let cli = Cli::parse();

    if cli.service {
        if let Err(e) = platform::run_system_service() {
            eprintln!("{e}");
            std::process::exit(1);
        }
        return Ok(());
    }
    if cli.install_service {
        match platform::install_service_direct() {
            Ok(msg) => {
                println!("{msg}");
                std::process::exit(0);
            }
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
    }
    if cli.uninstall_service {
        match platform::uninstall_service_direct() {
            Ok(msg) => {
                println!("{msg}");
                std::process::exit(0);
            }
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
    }

    let config = AppConfig::load();

    if cli.wake || cli.sleep || cli.status || cli.input.is_some() {
        std::process::exit(run_cli(&cli, &config));
    }

    let _lock = match platform::acquire_single_instance_lock() {
        Some(guard) => guard,
        None => {
            eprintln!("LG-CEC-Companion is already running in the system tray.");
            return Ok(());
        }
    };

    let is_first_run = !AppConfig::default_path().exists();
    let needs_install_prompt = installer::should_prompt_install(&config);
    let start_hidden = if cli.tray {
        true
    } else if cli.show || is_first_run || needs_install_prompt {
        false
    } else {
        config.start_minimized
    };

    let controller = CompanionController::new(config.clone());
    let service_active = platform::is_service_running();
    if service_active {
        controller.log("System service is running — service handles boot/sleep/wake events.");
    } else {
        controller.log(&format!("Started LG-CEC-Companion (target: {})", config.base_url()));
    }

    // On Linux, the user-session listener still handles Display DPMS & Lock Screen even when the systemd service is running.
    let _power_listener = if cfg!(target_os = "linux") || !service_active {
        Some(platform::start_power_listener(controller.clone()))
    } else {
        None
    };

    // Background idle watcher + initial boot wake (skipped if Windows Service handles it)
    if !service_active {
        let ctrl = controller.clone();
        std::thread::spawn(move || {
            ctrl.refresh_status();
            if config.wake_on_boot {
                ctrl.wake_tv("PC Boot / App Start", false);
            }
            loop {
                std::thread::sleep(Duration::from_secs(10));
                let (paused, idle_min, idle_sleeping) = {
                    let st = ctrl.state.lock().unwrap();
                    (st.paused, st.config.idle_timeout_minutes, st.idle_sleeping)
                };
                if paused || idle_min == 0 {
                    continue;
                }
                let threshold = (idle_min as f64) * 60.0;
                let idle_sec = platform::get_idle_seconds();
                if idle_sec >= threshold && !idle_sleeping {
                    ctrl.state.lock().unwrap().idle_sleeping = true;
                    ctrl.sleep_tv(&format!("User Idle ({idle_min}m)"), false);
                } else if idle_sec < 5.0 && idle_sleeping {
                    ctrl.state.lock().unwrap().idle_sleeping = false;
                    ctrl.wake_tv("User Activity Resumed", false);
                }
            }
        });
    } else {
        let ctrl = controller.clone();
        std::thread::spawn(move || {
            ctrl.refresh_status();
        });
    }

    let tray = tray::create_tray().ok();
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_inner_size([760.0, 620.0])
            .with_min_inner_size([660.0, 520.0])
            .with_icon(tray::create_egui_icon()),
        ..Default::default()
    };

    eframe::run_native(
        "LG-CEC-Companion",
        options,
        Box::new(move |_cc| Ok(Box::new(ui::CompanionApp::new(controller, tray, start_hidden)))),
    )
}
