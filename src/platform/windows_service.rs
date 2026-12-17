use crate::config::AppConfig;
use crate::controller::{CompanionController, PowerEvent};
use std::ffi::OsString;
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::sync::mpsc;
use std::time::Duration;
use windows_service::service::{
    PowerBroadcastSetting, ServiceControl, ServiceControlAccept, ServiceExitCode, ServiceState,
    ServiceStatus, ServiceType, SessionChangeReason,
};
use windows_service::service_control_handler::{self, ServiceControlHandlerResult};
use windows_service::{define_windows_service, service_dispatcher};
use windows_sys::core::GUID;
use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::System::Power::{
    RegisterPowerSettingNotification, UnregisterPowerSettingNotification,
};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::SW_HIDE;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const DEVICE_NOTIFY_SERVICE_HANDLE: u32 = 0x0000_0001;
const GUID_CONSOLE_DISPLAY_STATE: GUID = GUID {
    data1: 0x6FE69556,
    data2: 0x704A,
    data3: 0x47A0,
    data4: [0x8F, 0x24, 0xC2, 0x8D, 0x93, 0x6F, 0xDA, 0x47],
};
const GUID_MONITOR_POWER_ON: GUID = GUID {
    data1: 0x02731015,
    data2: 0x4510,
    data3: 0x4526,
    data4: [0x99, 0xE6, 0xE5, 0xA1, 0x7E, 0xBD, 0x1A, 0xEA],
};

fn log_service(msg: &str) {
    use std::io::Write;
    let log_path = AppConfig::service_config_path()
        .parent()
        .map(|p| p.join("service.log"))
        .unwrap_or_else(|| std::path::PathBuf::from("service.log"));
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(log_path) {
        let stamp = chrono::Local::now().format("%Y-%m-%d %H:%M:%S");
        let _ = writeln!(f, "[{stamp}] {msg}");
    }
}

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
                        match setting {
                            PowerBroadcastSetting::ConsoleDisplayState(state) => {
                                use windows_service::service::DisplayState;
                                log_service(&format!("PowerEvent: ConsoleDisplayState({state:?})"));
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
                            PowerBroadcastSetting::MonitorPowerOn(state) => {
                                use windows_service::service::MonitorState;
                                log_service(&format!("PowerEvent: MonitorPowerOn({state:?})"));
                                match state {
                                    MonitorState::Off => {
                                        let c = ctrl_handler.clone();
                                        std::thread::spawn(move || c.handle_event(PowerEvent::DisplayOff));
                                    }
                                    MonitorState::On => {
                                        let c = ctrl_handler.clone();
                                        std::thread::spawn(move || c.handle_event(PowerEvent::DisplayOn));
                                    }
                                    _ => {}
                                }
                            }
                            _ => {}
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

    let power_notify_console = unsafe {
        RegisterPowerSettingNotification(
            handle.as_raw_handle() as HANDLE,
            &GUID_CONSOLE_DISPLAY_STATE,
            DEVICE_NOTIFY_SERVICE_HANDLE,
        )
    };
    let power_notify_monitor = unsafe {
        RegisterPowerSettingNotification(
            handle.as_raw_handle() as HANDLE,
            &GUID_MONITOR_POWER_ON,
            DEVICE_NOTIFY_SERVICE_HANDLE,
        )
    };
    log_service(&format!(
        "Service started (target={}, console_notify={}, monitor_notify={})",
        config.base_url(),
        power_notify_console != 0,
        power_notify_monitor != 0
    ));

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

    if power_notify_console != 0 {
        unsafe {
            UnregisterPowerSettingNotification(power_notify_console);
        }
    }
    if power_notify_monitor != 0 {
        unsafe {
            UnregisterPowerSettingNotification(power_notify_monitor);
        }
    }
    log_service("Service stopped");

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

pub fn is_service_running() -> bool {
    use windows_service::service::{ServiceAccess, ServiceState};
    use windows_service::service_manager::{ServiceManager, ServiceManagerAccess};
    let Ok(manager) = ServiceManager::local_computer(None::<&str>, ServiceManagerAccess::CONNECT) else {
        return false;
    };
    let Ok(svc) = manager.open_service(SERVICE_NAME, ServiceAccess::QUERY_STATUS) else {
        return false;
    };
    svc.query_status()
        .map(|s| s.current_state == ServiceState::Running)
        .unwrap_or(false)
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
    use windows_service::service::{
        ServiceAccess, ServiceErrorControl, ServiceInfo, ServiceStartType, ServiceType,
    };
    use windows_service::service_manager::{ServiceManager, ServiceManagerAccess};

    let exe = std::env::current_exe().map_err(|e| e.to_string())?;

    // Ensure shared config exists in ProgramData and is writable by standard users
    let svc_cfg_path = AppConfig::service_config_path();
    if !svc_cfg_path.is_file() {
        let cfg = AppConfig::load();
        let _ = cfg.save_to(&svc_cfg_path);
    }
    if let Some(svc_dir) = svc_cfg_path.parent() {
        let _ = std::fs::create_dir_all(svc_dir);
        let _ = std::process::Command::new("icacls.exe")
            .args([
                &svc_dir.to_string_lossy().to_string(),
                "/grant",
                "*S-1-5-32-545:(OI)(CI)M",
                "/T",
                "/Q",
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .output();
    }

    let manager = ServiceManager::local_computer(
        None::<&str>,
        ServiceManagerAccess::CONNECT | ServiceManagerAccess::CREATE_SERVICE,
    )
    .map_err(|e| format!("ServiceManager error: {e}"))?;

    // If it already exists, stop and delete it cleanly first
    if let Ok(existing) = manager.open_service(
        SERVICE_NAME,
        ServiceAccess::STOP | ServiceAccess::DELETE | ServiceAccess::QUERY_STATUS,
    ) {
        let _ = existing.stop();
        std::thread::sleep(Duration::from_millis(400));
        let _ = existing.delete();
        drop(existing);
        std::thread::sleep(Duration::from_millis(400));
    }

    let service_info = ServiceInfo {
        name: OsString::from(SERVICE_NAME),
        display_name: OsString::from("LG-CEC-Companion Service"),
        service_type: ServiceType::OWN_PROCESS,
        start_type: ServiceStartType::AutoStart,
        error_control: ServiceErrorControl::Normal,
        executable_path: exe,
        launch_arguments: vec![OsString::from("--service")],
        dependencies: vec![],
        account_name: None, // LocalSystem
        account_password: None,
    };

    let service = manager
        .create_service(&service_info, ServiceAccess::CHANGE_CONFIG | ServiceAccess::START)
        .map_err(|e| format!("CreateService failed: {e}"))?;

    let _ = service.set_description(
        "Wakes and sleeps LG/CEC TV over HDMI-CEC via SLWF-08 before and after Windows login.",
    );

    service
        .start(&[] as &[&str])
        .map_err(|e| format!("StartService failed: {e}"))?;

    Ok("Windows Service installed and started!".into())
}

pub fn uninstall_service_direct() -> Result<String, String> {
    use windows_service::service::ServiceAccess;
    use windows_service::service_manager::{ServiceManager, ServiceManagerAccess};

    let manager = ServiceManager::local_computer(None::<&str>, ServiceManagerAccess::CONNECT)
        .map_err(|e| format!("ServiceManager error: {e}"))?;

    let service = manager
        .open_service(SERVICE_NAME, ServiceAccess::STOP | ServiceAccess::DELETE)
        .map_err(|e| format!("OpenService failed: {e}"))?;

    let _ = service.stop();
    std::thread::sleep(Duration::from_millis(400));
    service.delete().map_err(|e| format!("DeleteService failed: {e}"))?;
    Ok("Windows Service uninstalled.".into())
}

pub fn request_install_service() -> Result<String, String> {
    // Save current user config to ProgramData before elevating (if writable)
    let cfg = AppConfig::load();
    let _ = cfg.save_to(&AppConfig::service_config_path());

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
