use crate::config::AppConfig;
use crate::controller::{CompanionController, PowerEvent};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

pub const SERVICE_UNIT_NAME: &str = "lg-cec-companion.service";
pub const SERVICE_UNIT_PATH: &str = "/etc/systemd/system/lg-cec-companion.service";

pub fn is_service_installed() -> bool {
    Path::new(SERVICE_UNIT_PATH).is_file()
}

pub fn is_service_running() -> bool {
    Command::new("systemctl")
        .args(["is-active", "--quiet", SERVICE_UNIT_NAME])
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

fn target_service_exe() -> Result<PathBuf, String> {
    if let Some(appimage) = std::env::var_os("APPIMAGE") {
        return Ok(PathBuf::from(appimage));
    }
    std::env::current_exe().map_err(|e| e.to_string())
}

pub fn run_system_service() -> Result<(), String> {
    let config = AppConfig::load_for_service();
    let controller = CompanionController::new(config.clone());

    if config.wake_on_boot {
        let c = controller.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(2));
            c.wake_tv("Linux Boot (systemd service)", true);
        });
    }

    // Periodic config reload in case user updates settings in the GUI
    {
        let c = controller.clone();
        std::thread::spawn(move || loop {
            std::thread::sleep(Duration::from_secs(5));
            let latest = AppConfig::load_for_service();
            c.update_config(latest);
        });
    }

    // Monitor systemd-logind on the system bus for Suspend / Resume / Shutdown
    let mut child = Command::new("gdbus")
        .args([
            "monitor",
            "--system",
            "--dest",
            "org.freedesktop.login1",
            "--object-path",
            "/org/freedesktop/login1",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("Failed to spawn gdbus monitor: {e}"))?;

    if let Some(out) = child.stdout.take() {
        let reader = BufReader::new(out);
        for line in reader.lines().flatten() {
            if line.contains("PrepareForSleep") {
                if line.contains("(true,)") {
                    let c = controller.clone();
                    std::thread::spawn(move || c.handle_event(PowerEvent::Suspend));
                } else if line.contains("(false,)") {
                    let c = controller.clone();
                    std::thread::spawn(move || c.handle_event(PowerEvent::Resume));
                }
            } else if line.contains("PrepareForShutdown") && line.contains("(true,)") {
                controller.handle_event(PowerEvent::Shutdown);
            }
        }
    }
    let _ = child.wait();
    Ok(())
}

pub fn install_service_direct() -> Result<String, String> {
    let exe = target_service_exe()?;
    let svc_cfg = AppConfig::service_config_path();
    if let Some(dir) = svc_cfg.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("Cannot create {}: {e}", dir.display()))?;
    }
    if !svc_cfg.is_file() {
        let cfg = AppConfig::load();
        let _ = cfg.save_to(&svc_cfg);
    }
    // Allow normal desktop user to update shared config from GUI
    use std::os::unix::fs::PermissionsExt;
    if let Some(dir) = svc_cfg.parent() {
        let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o777));
    }
    if svc_cfg.is_file() {
        let _ = std::fs::set_permissions(&svc_cfg, std::fs::Permissions::from_mode(0o666));
    }

    let unit = format!(
        "[Unit]\n\
         Description=LG-CEC-Companion Pre-Login & Power Sync Service\n\
         After=network-online.target\n\
         Wants=network-online.target\n\n\
         [Service]\n\
         Type=simple\n\
         ExecStart=\"{}\" --service\n\
         Restart=on-failure\n\
         RestartSec=5\n\n\
         [Install]\n\
         WantedBy=multi-user.target\n",
        exe.display()
    );
    std::fs::write(SERVICE_UNIT_PATH, unit)
        .map_err(|e| format!("Failed to write {SERVICE_UNIT_PATH}: {e}"))?;

    let _ = Command::new("systemctl").args(["daemon-reload"]).status();
    let st = Command::new("systemctl")
        .args(["enable", "--now", SERVICE_UNIT_NAME])
        .status()
        .map_err(|e| format!("systemctl failed: {e}"))?;
    if st.success() {
        Ok("Linux systemd service installed and started!".into())
    } else {
        Err("Failed to enable/start lg-cec-companion.service".into())
    }
}

pub fn uninstall_service_direct() -> Result<String, String> {
    let _ = Command::new("systemctl")
        .args(["disable", "--now", SERVICE_UNIT_NAME])
        .status();
    if Path::new(SERVICE_UNIT_PATH).exists() {
        std::fs::remove_file(SERVICE_UNIT_PATH)
            .map_err(|e| format!("Failed to remove {SERVICE_UNIT_PATH}: {e}"))?;
    }
    let _ = Command::new("systemctl").args(["daemon-reload"]).status();
    Ok("Linux systemd service uninstalled.".into())
}

pub fn request_install_service() -> Result<String, String> {
    // Save current user config to /tmp first so root installer can seed /etc/lg-cec-companion/config.json
    let cfg = AppConfig::load();
    let _ = cfg.save_to(&AppConfig::service_config_path());
    if install_service_direct().is_ok() {
        return Ok("Linux systemd service installed and started!".into());
    }
    let exe = target_service_exe()?;
    let st = Command::new("pkexec")
        .args([exe.to_string_lossy().as_ref(), "--install-service"])
        .status()
        .map_err(|e| format!("pkexec error: {e}"))?;
    if st.success() {
        // Mirror user config now that /etc/lg-cec-companion is writable
        let _ = cfg.save_to(&AppConfig::service_config_path());
        Ok("Linux systemd service installed and started!".into())
    } else {
        Err("Administrator authorization cancelled or failed.".into())
    }
}

pub fn request_uninstall_service() -> Result<String, String> {
    if uninstall_service_direct().is_ok() {
        return Ok("Linux systemd service uninstalled.".into());
    }
    let exe = target_service_exe()?;
    let st = Command::new("pkexec")
        .args([exe.to_string_lossy().as_ref(), "--uninstall-service"])
        .status()
        .map_err(|e| format!("pkexec error: {e}"))?;
    if st.success() {
        Ok("Linux systemd service uninstalled.".into())
    } else {
        Err("Administrator authorization cancelled or failed.".into())
    }
}
