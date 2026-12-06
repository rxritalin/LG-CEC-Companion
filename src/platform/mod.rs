use crate::controller::CompanionController;

#[cfg(target_os = "windows")]
mod windows;
#[cfg(target_os = "windows")]
use windows as imp;

#[cfg(target_os = "linux")]
mod linux;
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

pub fn start_power_listener(controller: CompanionController) -> PowerListenerHandle {
    PowerListenerHandle(imp::start_listener(controller))
}

pub struct PowerListenerHandle(#[allow(dead_code)] imp::ListenerHandle);
