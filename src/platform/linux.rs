use crate::controller::{CompanionController, PowerEvent};
use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader};
use std::os::unix::io::AsRawFd;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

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
    if let Ok(out) = Command::new("gdbus")
        .args([
            "call",
            "--session",
            "--dest",
            "org.gnome.Mutter.IdleMonitor",
            "--object-path",
            "/org/gnome/Mutter/IdleMonitor/Core",
            "--method",
            "org.gnome.Mutter.IdleMonitor.GetIdletime",
        ])
        .output()
    {
        let text = String::from_utf8_lossy(&out.stdout);
        let digits: String = text.chars().filter(|c| c.is_ascii_digit()).collect();
        if let Ok(ms) = digits.parse::<u64>() {
            return ms as f64 / 1000.0;
        }
    }
    0.0
}

fn autostart_path() -> PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(".config"));
    base.join("autostart").join("lg-cec-companion.desktop")
}

pub fn set_run_at_startup(enabled: bool) -> Result<String, String> {
    let target = autostart_path();
    if enabled {
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let content = format!(
            "[Desktop Entry]\nType=Application\nName=LG-CEC-Companion\nExec=\"{}\" --tray\nTerminal=false\nX-GNOME-Autostart-enabled=true\n",
            exe.display()
        );
        std::fs::write(&target, content).map_err(|e| e.to_string())?;
        Ok(format!("Enabled autostart ({})", target.display()))
    } else {
        if target.exists() {
            std::fs::remove_file(&target).map_err(|e| e.to_string())?;
        }
        Ok("Disabled Linux autostart".into())
    }
}

pub fn is_run_at_startup_enabled() -> bool {
    autostart_path().exists()
}

pub fn restore_main_window() {}

pub struct ListenerHandle {
    stop: Arc<AtomicBool>,
    children: Arc<std::sync::Mutex<Vec<Child>>>,
}

impl Drop for ListenerHandle {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Ok(mut list) = self.children.lock() {
            for child in list.iter_mut() {
                let _ = child.kill();
            }
        }
    }
}

pub fn start_listener(controller: CompanionController) -> ListenerHandle {
    let stop = Arc::new(AtomicBool::new(false));
    let children = Arc::new(std::sync::Mutex::new(Vec::new()));

    // Only monitor logind in user session if the system systemd service is not already handling it
    if !crate::platform::is_service_running() {
        spawn_monitor(
            &[
                "monitor",
                "--system",
                "--dest",
                "org.freedesktop.login1",
                "--object-path",
                "/org/freedesktop/login1",
            ],
            stop.clone(),
            children.clone(),
            controller.clone(),
            |ctrl, line| {
                if line.contains("PrepareForSleep") {
                    if line.contains("(true,)") {
                        ctrl.log("Linux event: PrepareForSleep(true)");
                        ctrl.handle_event(PowerEvent::Suspend);
                    } else if line.contains("(false,)") {
                        ctrl.log("Linux event: PrepareForSleep(false)");
                        ctrl.handle_event(PowerEvent::Resume);
                    }
                } else if line.contains("PrepareForShutdown") && line.contains("(true,)") {
                    ctrl.log("Linux event: PrepareForShutdown(true)");
                    ctrl.handle_event(PowerEvent::Shutdown);
                }
            },
        );
    }

    // GNOME / Zorin OS Display DPMS PowerSaveMode (fires on mouse move / key tap even on Lock Screen!)
    spawn_monitor(
        &[
            "monitor",
            "--session",
            "--dest",
            "org.gnome.Mutter.DisplayConfig",
            "--object-path",
            "/org/gnome/Mutter/DisplayConfig",
        ],
        stop.clone(),
        children.clone(),
        controller.clone(),
        |ctrl, line| {
            if line.contains("PowerSaveMode") {
                if line.contains("<int32 0>") || line.contains("<0>") {
                    ctrl.log("Linux event: Mutter DisplayConfig PowerSaveMode=0 (Display ON)");
                    ctrl.handle_event(PowerEvent::DisplayOn);
                } else if line.contains("<int32 1>")
                    || line.contains("<int32 2>")
                    || line.contains("<int32 3>")
                    || line.contains("<1>")
                    || line.contains("<2>")
                    || line.contains("<3>")
                {
                    ctrl.log("Linux event: Mutter DisplayConfig PowerSaveMode>0 (Display OFF)");
                    ctrl.handle_event(PowerEvent::DisplayOff);
                }
            }
        },
    );

    // GNOME ScreenSaver (Session Lock / Unlock)
    spawn_monitor(
        &[
            "monitor",
            "--session",
            "--dest",
            "org.gnome.ScreenSaver",
            "--object-path",
            "/org/gnome/ScreenSaver",
        ],
        stop.clone(),
        children.clone(),
        controller.clone(),
        |ctrl, line| {
            if line.contains("ActiveChanged") {
                if line.contains("(true,)") {
                    ctrl.log("Linux event: GNOME ScreenSaver Locked");
                    ctrl.handle_event(PowerEvent::SessionLock);
                } else if line.contains("(false,)") {
                    ctrl.log("Linux event: GNOME ScreenSaver Unlocked");
                    ctrl.handle_event(PowerEvent::SessionUnlock);
                }
            }
        },
    );

    // Freedesktop ScreenSaver (KDE Plasma / XFCE / Cinnamon / Arch fallback)
    spawn_monitor(
        &[
            "monitor",
            "--session",
            "--dest",
            "org.freedesktop.ScreenSaver",
            "--object-path",
            "/org/freedesktop/ScreenSaver",
        ],
        stop.clone(),
        children.clone(),
        controller,
        |ctrl, line| {
            if line.contains("ActiveChanged") {
                if line.contains("(true,)") {
                    ctrl.log("Linux event: Freedesktop ScreenSaver Active");
                    ctrl.handle_event(PowerEvent::SessionLock);
                } else if line.contains("(false,)") {
                    ctrl.log("Linux event: Freedesktop ScreenSaver Inactive");
                    ctrl.handle_event(PowerEvent::SessionUnlock);
                }
            }
        },
    );

    ListenerHandle { stop, children }
}

fn spawn_monitor<F>(
    args: &[&str],
    stop: Arc<AtomicBool>,
    children: Arc<std::sync::Mutex<Vec<Child>>>,
    controller: CompanionController,
    handler: F,
) where
    F: Fn(&CompanionController, &str) + Send + 'static,
{
    let args_owned: Vec<String> = args.iter().map(|s| s.to_string()).collect();
    std::thread::spawn(move || {
        let Ok(mut child) = Command::new("gdbus")
            .args(&args_owned)
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
        else {
            return;
        };
        let stdout = child.stdout.take();
        if let Ok(mut list) = children.lock() {
            list.push(child);
        }
        if let Some(out) = stdout {
            let reader = BufReader::new(out);
            for line in reader.lines().flatten() {
                if stop.load(Ordering::SeqCst) {
                    break;
                }
                handler(&controller, &line);
            }
        }
    });
}
