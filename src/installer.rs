use crate::config::AppConfig;
use std::path::{Path, PathBuf};
use std::process::Command;

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub fn default_install_dir() -> PathBuf {
    #[cfg(target_os = "windows")]
    {
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            return PathBuf::from(local).join("Programs").join("LG-CEC-Companion");
        }
        PathBuf::from(r"C:\Program Files\LG-CEC-Companion")
    }
    #[cfg(target_os = "macos")]
    {
        let home = std::env::var("HOME").unwrap_or_default();
        PathBuf::from(home).join("Applications").join("LG-CEC-Companion")
    }
    #[cfg(target_os = "linux")]
    {
        let home = std::env::var("HOME").unwrap_or_default();
        PathBuf::from(home).join(".local").join("bin")
    }
}

pub fn installed_exe_name() -> &'static str {
    #[cfg(target_os = "windows")]
    {
        "lg-cec-companion.exe"
    }
    #[cfg(not(target_os = "windows"))]
    {
        "lg-cec-companion"
    }
}

pub fn is_running_from_installed_location(config: &AppConfig) -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let Some(parent) = exe.parent() else {
        return false;
    };
    let def_dir = default_install_dir();
    if parent == def_dir {
        return true;
    }
    if !config.install_dir.is_empty() && parent == Path::new(&config.install_dir) {
        return true;
    }
    false
}

pub fn should_prompt_install(config: &AppConfig) -> bool {
    #[cfg(target_os = "windows")]
    {
        !config.portable_mode && !is_running_from_installed_location(config)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = config;
        false
    }
}

pub fn install_and_relaunch(target_dir: &Path, config: &mut AppConfig) -> Result<(), String> {
    let src_exe = std::env::current_exe().map_err(|e| format!("Cannot locate current exe: {e}"))?;
    std::fs::create_dir_all(target_dir).map_err(|e| format!("Cannot create install folder: {e}"))?;

    let dest_exe = target_dir.join(installed_exe_name());
    if src_exe != dest_exe {
        std::fs::copy(&src_exe, &dest_exe).map_err(|e| format!("Failed to copy executable: {e}"))?;
    }

    #[cfg(target_os = "windows")]
    {
        // Clear Mark of the Web if present
        let zone_stream = format!("{}:Zone.Identifier", dest_exe.display());
        let _ = std::fs::remove_file(zone_stream);
        let _ = create_start_menu_shortcut(&dest_exe);
    }

    config.install_dir = target_dir.to_string_lossy().to_string();
    config.portable_mode = false;
    let _ = config.save();

    // Launch installed executable and exit current one
    Command::new(&dest_exe)
        .arg("--show")
        .spawn()
        .map_err(|e| format!("Installed, but failed to relaunch: {e}"))?;
    std::process::exit(0);
}

#[cfg(target_os = "windows")]
fn create_start_menu_shortcut(target_exe: &Path) -> Result<(), String> {
    let appdata = std::env::var_os("APPDATA").ok_or("APPDATA not set")?;
    let programs_dir = PathBuf::from(appdata)
        .join("Microsoft")
        .join("Windows")
        .join("Start Menu")
        .join("Programs");
    std::fs::create_dir_all(&programs_dir).map_err(|e| e.to_string())?;
    let lnk_path = programs_dir.join("LG-CEC-Companion.lnk");

    let exe_str = target_exe.to_string_lossy().replace('\'', "''");
    let lnk_str = lnk_path.to_string_lossy().replace('\'', "''");
    let work_dir = target_exe
        .parent()
        .map(|p| p.to_string_lossy().replace('\'', "''"))
        .unwrap_or_default();

    let ps_script = format!(
        "$ws = New-Object -ComObject WScript.Shell; \
         $s = $ws.CreateShortcut('{lnk_str}'); \
         $s.TargetPath = '{exe_str}'; \
         $s.WorkingDirectory = '{work_dir}'; \
         $s.IconLocation = '{exe_str},0'; \
         $s.Description = 'Control LG/CEC TV power over HDMI-CEC via SLWF-08'; \
         $s.Save()"
    );

    let status = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", &ps_script])
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .map_err(|e| e.to_string())?;

    if status.success() {
        Ok(())
    } else {
        Err("Failed to create Start Menu shortcut".into())
    }
}
