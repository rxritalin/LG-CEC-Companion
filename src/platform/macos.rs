use crate::controller::{CompanionController, PowerEvent};
use std::fs::{File, OpenOptions};
use std::os::unix::io::AsRawFd;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

pub struct LockHandle(File);

impl Drop for LockHandle {
    fn drop(&mut self) {
        unsafe {
            libc::flock(self.0.as_raw_fd(), libc::LOCK_UN);
        }
    }
}

pub fn acquire_lock() -> Option<LockHandle> {
    let path = std::env::temp_dir().join("lg-cec-companion.lock");
    let file = OpenOptions::new().create(true).write(true).open(path).ok()?;
    let rc = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
    if rc == 0 {
        Some(LockHandle(file))
    } else {
        None
    }
}

pub fn get_idle_seconds() -> f64 {
    if let Ok(out) = Command::new("ioreg").args(["-c", "IOHIDSystem", "-d", "4"]).output() {
        let text = String::from_utf8_lossy(&out.stdout);
        for line in text.lines() {
            if line.contains("HIDIdleTime") {
                if let Some(val) = line.split('=').nth(1) {
                    let digits: String = val.chars().filter(|c| c.is_ascii_digit()).collect();
                    if let Ok(ns) = digits.parse::<u64>() {
                        return ns as f64 / 1_000_000_000.0;
                    }
                }
            }
        }
    }
    0.0
}

fn launch_agent_path() -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_default();
    PathBuf::from(home)
        .join("Library")
        .join("LaunchAgents")
        .join("com.lgceccompanion.agent.plist")
}

pub fn set_run_at_startup(enabled: bool) -> Result<String, String> {
    let target = launch_agent_path();
    if enabled {
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let plist = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>com.lgceccompanion.agent</string>
    <key>ProgramArguments</key>
    <array>
        <string>{}</string>
        <string>--tray</string>
    </array>
    <key>RunAtLoad</key>
    <true/>
</dict>
</plist>
"#,
            exe.display()
        );
        std::fs::write(&target, plist).map_err(|e| e.to_string())?;
        Ok(format!("Enabled LaunchAgent ({})", target.display()))
    } else {
        if target.exists() {
            std::fs::remove_file(&target).map_err(|e| e.to_string())?;
        }
        Ok("Disabled macOS LaunchAgent".into())
    }
}

pub fn is_run_at_startup_enabled() -> bool {
    launch_agent_path().exists()
}

pub fn restore_main_window() {}

pub struct ListenerHandle {
    stop: Arc<AtomicBool>,
}

impl Drop for ListenerHandle {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

fn is_display_awake_ioreg() -> Option<bool> {
    let out = Command::new("ioreg")
        .args(["-n", "IODisplayWrangler", "-r", "-d", "1"])
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    for line in text.lines() {
        if line.contains("CurrentPowerState") {
            if let Some(val) = line.split('=').nth(1) {
                let digits: String = val.chars().filter(|c| c.is_ascii_digit()).collect();
                if let Ok(state) = digits.parse::<u32>() {
                    return Some(state >= 4);
                }
            }
        }
    }
    None
}

pub fn start_listener(controller: CompanionController) -> ListenerHandle {
    let stop = Arc::new(AtomicBool::new(false));
    let stop_clone = stop.clone();

    std::thread::spawn(move || {
        let mut last_display_on: Option<bool> = None;
        while !stop_clone.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_secs(2));
            if let Some(awake) = is_display_awake_ioreg() {
                if let Some(prev) = last_display_on {
                    if awake != prev {
                        if awake {
                            controller.log("macOS event: Display Awake");
                            controller.handle_event(PowerEvent::DisplayOn);
                        } else {
                            controller.log("macOS event: Display Asleep");
                            controller.handle_event(PowerEvent::DisplayOff);
                        }
                    }
                }
                last_display_on = Some(awake);
            }
        }
    });

    ListenerHandle { stop }
}
