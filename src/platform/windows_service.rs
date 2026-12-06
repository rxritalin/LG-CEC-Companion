use crate::config::AppConfig;
use crate::controller::{CompanionController, PowerEvent};
use std::ffi::OsString;
use std::sync::mpsc;
use std::time::Duration;
use windows_service::service::{
    PowerBroadcastSetting, ServiceControl, ServiceControlAccept, ServiceExitCode, ServiceState,
    ServiceStatus, ServiceType, SessionChangeReason,
};
use windows_service::service_control_handler::{self, ServiceControlHandlerResult};
use windows_service::{define_windows_service, service_dispatcher};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::SW_HIDE;

pub const SERVICE_NAME: &str = "LGCECCompanionService";

define_windows_service!(ffi_service_main, service_main);

pub fn run_windows_service() -> Result<(), String> {
    service_dispatcher::start(SERVICE_NAME, ffi_service_main)
        .map_err(|e| format!("Service dispatcher error: {e}"))
}

fn service_main(_arguments: Vec<OsString>) {
    let (tx, rx) = mpsc::channel::<()>();
    let config = AppConfig::load_for_service();
    let controller = CompanionController::new(config.clone());

    let ctrl_handler = controller.clone();
    let status_handle = service_control_handler::register(SERVICE_NAME, move |control_event| {
        match control_event {
            ServiceControl::Interrogate => ServiceControlHandlerResult::NoError,
            ServiceControl::Stop => {
                let _ = tx.send(());
                ServiceControlHandlerResult::NoError
            }
            ServiceControl::Shutdown | ServiceControl::Preshutdown => {
                ctrl_handler.handle_event(PowerEvent::Shutdown);
                let _ = tx.send(());
                ServiceControlHandlerResult::NoError
            }
            ServiceControl::PowerEvent(param) => {
                use windows_service::service::PowerEventParam;
                match param {
                    PowerEventParam::Suspend => {
                        let c = ctrl_handler.clone();
                        std::thread::spawn(move || c.handle_event(PowerEvent::Suspend));
                    }
                    PowerEventParam::ResumeAutomatic | PowerEventParam::ResumeSuspend => {
                        let c = ctrl_handler.clone();
                        std::thread::spawn(move || c.handle_event(PowerEvent::Resume));
                    }
                    PowerEventParam::PowerSettingChange(setting) => {
                        if let PowerBroadcastSetting::ConsoleDisplayState(state) = setting {
                            use windows_service::service::DisplayState;
                            match state {
                                DisplayState::Off => {
                                    let c = ctrl_handler.clone();
                                    std::thread::spawn(move || c.handle_event(PowerEvent::DisplayOff));
                                }
                                DisplayState::On => {
                                    let c = ctrl_handler.clone();
                                    std::thread::spawn(move || c.handle_event(PowerEvent::DisplayOn));
                                }
                                _ => {}
                            }
                        }
                    }
                    _ => {}
                }
                ServiceControlHandlerResult::NoError
            }
            ServiceControl::SessionChange(session) => {
                match session.reason {
                    SessionChangeReason::SessionLock => {
                        let c = ctrl_handler.clone();
                        std::thread::spawn(move || c.handle_event(PowerEvent::SessionLock));
                    }
                    SessionChangeReason::SessionUnlock => {
                        let c = ctrl_handler.clone();
                        std::thread::spawn(move || c.handle_event(PowerEvent::SessionUnlock));
                    }
                    _ => {}
                }
                ServiceControlHandlerResult::NoError
            }
            _ => ServiceControlHandlerResult::NotImplemented,
        }
    });

    let Ok(handle) = status_handle else {
        return;
    };

    let _ = handle.set_service_status(ServiceStatus {
        service_type: ServiceType::OWN_PROCESS,
        current_state: ServiceState::Running,
        controls_accepted: ServiceControlAccept::STOP
            | ServiceControlAccept::SHUTDOWN
            | ServiceControlAccept::PRESHUTDOWN
            | ServiceControlAccept::POWER_EVENT
            | ServiceControlAccept::SESSION_CHANGE,
        exit_code: ServiceExitCode::Win32(0),
        checkpoint: 0,
        wait_hint: Duration::default(),
        process_id: None,
    });

    if config.wake_on_boot {
        let c = controller.clone();
        std::thread::spawn(move || {
            // Brief delay on cold boot so Wi-Fi/network stack is ready
            std::thread::sleep(Duration::from_secs(2));
            c.wake_tv("Windows Boot (Service)", false);
        });
    }

    // Wait for stop/shutdown while reloading config periodically in case user edited settings in GUI
    loop {
        match rx.recv_timeout(Duration::from_secs(5)) {
            Ok(()) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                let latest = AppConfig::load_for_service();
                controller.update_config(latest);
            }
        }
    }

    let _ = handle.set_service_status(ServiceStatus {
        service_type: ServiceType::OWN_PROCESS,
        current_state: ServiceState::Stopped,
        controls_accepted: ServiceControlAccept::empty(),
        exit_code: ServiceExitCode::Win32(0),
        checkpoint: 0,
        wait_hint: Duration::default(),
        process_id: None,
    });
}

pub fn is_service_installed() -> bool {
    use windows_service::service::ServiceAccess;
    use windows_service::service_manager::{ServiceManager, ServiceManagerAccess};
    let Ok(manager) = ServiceManager::local_computer(None::<&str>, ServiceManagerAccess::CONNECT) else {
        return false;
    };
    manager.open_service(SERVICE_NAME, ServiceAccess::QUERY_STATUS).is_ok()
}

fn run_elevated_self(arg: &str) -> Result<(), String> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let to_w = |s: &str| -> Vec<u16> { OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect() };
    let verb = to_w("runas");
    let file = to_w(&exe.to_string_lossy());
    let params = to_w(arg);
    let rc = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            file.as_ptr(),
            params.as_ptr(),
            std::ptr::null(),
            SW_HIDE,
        ) as isize
    };
    if rc > 32 {
        Ok(())
    } else {
        Err(format!("UAC elevation failed or was cancelled (code {rc})"))
    }
}

pub fn install_service_direct() -> Result<String, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let bin_path = format!("\"{}\" --service", exe.display());

    // Ensure shared config exists in ProgramData for the SYSTEM service
    let cfg = AppConfig::load();
    let _ = cfg.save_to(&AppConfig::service_config_path());

    let _ = std::process::Command::new("sc.exe").args(["stop", SERVICE_NAME]).output();
    let _ = std::process::Command::new("sc.exe").args(["delete", SERVICE_NAME]).output();
    std::thread::sleep(Duration::from_millis(400));

    let out = std::process::Command::new("sc.exe")
        .args([
            "create",
            SERVICE_NAME,
            &format!("binPath= {bin_path}"),
            "start= auto",
            "DisplayName= LG-CEC-Companion Service",
        ])
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).to_string());
    }

    let _ = std::process::Command::new("sc.exe")
        .args(["description", SERVICE_NAME, "Wakes and sleeps LG OLED TV over HDMI-CEC via SLWF-08 before/after login."])
        .output();

    let start_out = std::process::Command::new("sc.exe")
        .args(["start", SERVICE_NAME])
        .output()
        .map_err(|e| e.to_string())?;
    if !start_out.status.success() {
        return Err(String::from_utf8_lossy(&start_out.stdout).to_string());
    }
    Ok("Windows Service installed and started!".into())
}

pub fn uninstall_service_direct() -> Result<String, String> {
    let _ = std::process::Command::new("sc.exe").args(["stop", SERVICE_NAME]).output();
    std::thread::sleep(Duration::from_millis(400));
    let out = std::process::Command::new("sc.exe")
        .args(["delete", SERVICE_NAME])
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok("Windows Service uninstalled.".into())
    } else {
        Err(String::from_utf8_lossy(&out.stdout).to_string())
    }
}

pub fn request_install_service() -> Result<String, String> {
    if install_service_direct().is_ok() {
        return Ok("Windows Service installed and started!".into());
    }
    run_elevated_self("--install-service")?;
    Ok("Requested administrator permission to install Windows Service.".into())
}

pub fn request_uninstall_service() -> Result<String, String> {
    if uninstall_service_direct().is_ok() {
        return Ok("Windows Service uninstalled.".into());
    }
    run_elevated_self("--uninstall-service")?;
    Ok("Requested administrator permission to uninstall Windows Service.".into())
}
