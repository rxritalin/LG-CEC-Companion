use crate::controller::CompanionController;

#[cfg(target_os = "windows")]
mod windows;
#[cfg(target_os = "windows")]
mod windows_service;
#[cfg(target_os = "windows")]
use windows as imp;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
mod linux_service;
#[cfg(target_os = "linux")]
use linux as imp;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
use macos as imp;

pub struct SingleInstanceGuard(#[allow(dead_code)] imp::LockHandle);

pub fn acquire_single_instance_lock() -> Option<SingleInstanceGuard> {
    imp::acquire_lock().map(SingleInstanceGuard)
}

pub fn get_idle_seconds() -> f64 {
    imp::get_idle_seconds()
}

pub fn set_run_at_startup(enabled: bool) -> Result<String, String> {
    imp::set_run_at_startup(enabled)
}

pub fn is_run_at_startup_enabled() -> bool {
    imp::is_run_at_startup_enabled()
}

pub fn restore_main_window() {
    imp::restore_main_window();
}

pub fn start_power_listener(controller: CompanionController, service_handles_cec: bool) -> PowerListenerHandle {
    #[cfg(target_os = "windows")]
    {
        PowerListenerHandle(imp::start_listener(controller, service_handles_cec))
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = service_handles_cec;
        PowerListenerHandle(imp::start_listener(controller))
    }
}

pub struct PowerListenerHandle(#[allow(dead_code)] imp::ListenerHandle);

#[cfg(target_os = "windows")]
pub use windows_service::{
    install_service_direct, is_service_installed, is_service_running, request_install_service,
    request_uninstall_service, run_windows_service as run_system_service, uninstall_service_direct,
};

#[cfg(target_os = "linux")]
pub use linux_service::{
    install_service_direct, is_service_installed, is_service_running, request_install_service,
    request_uninstall_service, run_system_service, uninstall_service_direct,
};

#[cfg(not(any(target_os = "windows", target_os = "linux")))]
pub fn is_service_installed() -> bool {
    false
}
#[cfg(not(any(target_os = "windows", target_os = "linux")))]
pub fn is_service_running() -> bool {
    false
}
#[cfg(not(any(target_os = "windows", target_os = "linux")))]
pub fn request_install_service() -> Result<String, String> {
    Err("System service is currently supported on Windows and Linux.".into())
}
#[cfg(not(any(target_os = "windows", target_os = "linux")))]
pub fn request_uninstall_service() -> Result<String, String> {
    Err("System service is currently supported on Windows and Linux.".into())
}
#[cfg(not(any(target_os = "windows", target_os = "linux")))]
pub fn run_system_service() -> Result<(), String> {
    Err("System service is currently supported on Windows and Linux.".into())
}
#[cfg(not(any(target_os = "windows", target_os = "linux")))]
pub fn install_service_direct() -> Result<String, String> {
    Err("System service is currently supported on Windows and Linux.".into())
}
#[cfg(not(any(target_os = "windows", target_os = "linux")))]
pub fn uninstall_service_direct() -> Result<String, String> {
    Err("System service is currently supported on Windows and Linux.".into())
}
