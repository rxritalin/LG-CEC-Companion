use serde::Deserialize;
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::Command;

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

const GITHUB_RELEASES_URL: &str = "https://api.github.com/repos/rxritalin/LG-CEC-Companion/releases";

#[derive(Debug, Clone)]
pub struct ReleaseInfo {
    pub tag_name: String,
    pub download_url: String,
    pub asset_name: String,
}

#[derive(Debug, Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
}

#[derive(Debug, Deserialize)]
struct GhRelease {
    tag_name: String,
    draft: bool,
    assets: Vec<GhAsset>,
}

fn expected_asset_name() -> &'static str {
    #[cfg(target_os = "windows")]
    {
        "LG-CEC-Companion-Windows-x64.exe"
    }
    #[cfg(target_os = "linux")]
    {
        if is_linux_deb_install() {
            "LG-CEC-Companion-Linux-x86_64.deb"
        } else {
            "LG-CEC-Companion-Linux-x86_64.AppImage"
        }
    }
    #[cfg(target_os = "macos")]
    {
        "LG-CEC-Companion-macOS-arm64"
    }
}

#[cfg(target_os = "linux")]
fn is_linux_deb_install() -> bool {
    if std::env::var_os("APPIMAGE").is_some() {
        return false;
    }
    std::env::current_exe()
        .map(|p| p.starts_with("/usr/"))
        .unwrap_or(false)
}

fn parse_version(raw: &str) -> ((u32, u32, u32), bool, u32) {
    let trimmed = raw.trim().trim_start_matches('v');
    let mut parts = trimmed.splitn(2, '-');
    let core_str = parts.next().unwrap_or("0.0.0");
    let pre_str = parts.next();

    let mut nums = core_str.split('.').map(|s| s.parse::<u32>().unwrap_or(0));
    let major = nums.next().unwrap_or(0);
    let minor = nums.next().unwrap_or(0);
    let patch = nums.next().unwrap_or(0);

    match pre_str {
        None => ((major, minor, patch), true, 0), // stable > prerelease
        Some(pre) => {
            let pre_num = pre
                .split('.')
                .next_back()
                .and_then(|s| s.parse::<u32>().ok())
                .unwrap_or(0);
            ((major, minor, patch), false, pre_num)
        }
    }
}

pub fn is_newer_version(latest_tag: &str, current_version: &str) -> bool {
    parse_version(latest_tag) > parse_version(current_version)
}

pub fn check_for_update() -> Result<Option<ReleaseInfo>, String> {
    let client = reqwest::blocking::Client::builder()
        .timeout(std::time::Duration::from_secs(10))
        .user_agent(format!("LG-CEC-Companion/{}", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| format!("HTTP client error: {e}"))?;

    let releases: Vec<GhRelease> = client
        .get(GITHUB_RELEASES_URL)
        .send()
        .map_err(|e| format!("Failed to reach GitHub: {e}"))?
        .error_for_status()
        .map_err(|e| format!("GitHub API error: {e}"))?
        .json()
        .map_err(|e| format!("Invalid GitHub response: {e}"))?;

    let want_asset = expected_asset_name();
    let current = env!("CARGO_PKG_VERSION");

    for rel in releases.into_iter().filter(|r| !r.draft) {
        if let Some(asset) = rel.assets.into_iter().find(|a| a.name == want_asset) {
            if is_newer_version(&rel.tag_name, current) {
                return Ok(Some(ReleaseInfo {
                    tag_name: rel.tag_name,
                    download_url: asset.browser_download_url,
                    asset_name: asset.name,
                }));
            }
            return Ok(None);
        }
    }
    Ok(None)
}

pub fn download_and_install_update(release: &ReleaseInfo) -> Result<(), String> {
    let current_exe = std::env::current_exe().map_err(|e| format!("Cannot locate current exe: {e}"))?;
    let exe_dir = current_exe.parent().ok_or("Invalid exe path")?;

    let client = reqwest::blocking::Client::builder()
        .timeout(std::time::Duration::from_secs(120))
        .user_agent(format!("LG-CEC-Companion/{}", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| format!("HTTP client error: {e}"))?;

    let bytes = client
        .get(&release.download_url)
        .send()
        .map_err(|e| format!("Download failed: {e}"))?
        .error_for_status()
        .map_err(|e| format!("Download HTTP error: {e}"))?
        .bytes()
        .map_err(|e| format!("Failed reading download: {e}"))?;

    #[cfg(target_os = "windows")]
    let staged_path = exe_dir.join(format!("{}.update", release.asset_name));
    #[cfg(not(target_os = "windows"))]
    let staged_path = std::env::temp_dir().join(&release.asset_name);

    {
        let mut f = fs::File::create(&staged_path).map_err(|e| format!("Cannot write update file: {e}"))?;
        f.write_all(&bytes).map_err(|e| format!("Write error: {e}"))?;
    }

    #[cfg(target_os = "windows")]
    {
        let svc_installed = crate::platform::is_service_installed();
        let bat_path = std::env::temp_dir().join("lg_cec_companion_update.bat");
        let cur_str = current_exe.to_string_lossy();
        let stg_str = staged_path.to_string_lossy();

        let svc_stop = if svc_installed {
            "sc stop LGCECCompanionService >nul 2>&1\r\ntimeout /t 2 /nobreak >nul\r\n"
        } else {
            ""
        };
        let svc_start = if svc_installed {
            "sc start LGCECCompanionService >nul 2>&1\r\n"
        } else {
            ""
        };

        let bat_content = format!(
            "@echo off\r\n\
             timeout /t 2 /nobreak >nul\r\n\
             {svc_stop}\
             move /y \"{stg_str}\" \"{cur_str}\" >nul\r\n\
             {svc_start}\
             start \"\" \"{cur_str}\" --show\r\n\
             del \"%~f0\"\r\n"
        );
        fs::write(&bat_path, bat_content).map_err(|e| format!("Failed to write updater script: {e}"))?;

        Command::new("cmd.exe")
            .args(["/C", &bat_path.to_string_lossy()])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(|e| format!("Failed to launch updater: {e}"))?;

        std::process::exit(0);
    }

    #[cfg(target_os = "linux")]
    {
        if is_linux_deb_install() {
            let status = Command::new("pkexec")
                .args(["dpkg", "-i", &staged_path.to_string_lossy()])
                .status()
                .map_err(|e| format!("Failed to launch pkexec dpkg: {e}"))?;
            if !status.success() {
                return Err("Package update cancelled or failed.".into());
            }
            let _ = fs::remove_file(&staged_path);
            let _ = Command::new("/usr/bin/lg-cec-companion").arg("--show").spawn();
            std::process::exit(0);
        }

        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&staged_path, fs::Permissions::from_mode(0o755));
        let target_bin = std::env::var_os("APPIMAGE")
            .map(PathBuf::from)
            .unwrap_or_else(|| current_exe.clone());
        fs::copy(&staged_path, &target_bin)
            .map_err(|e| format!("Failed to replace binary ({}): {e}", target_bin.display()))?;
        let _ = fs::remove_file(&staged_path);
        let _ = Command::new(&target_bin).arg("--show").spawn();
        std::process::exit(0);
    }

    #[cfg(target_os = "macos")]
    {
        let _ = fs::rename(&staged_path, PathBuf::from(&current_exe))
            .map_err(|e| format!("Failed to replace binary: {e}"))?;
        let _ = Command::new(&current_exe).arg("--show").spawn();
        std::process::exit(0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_version_comparison() {
        assert!(is_newer_version("v0.1.0-beta.2", "0.1.0-beta.1"));
        assert!(is_newer_version("v0.1.0", "0.1.0-beta.5"));
        assert!(is_newer_version("v0.2.0", "0.1.0"));
        assert!(!is_newer_version("v0.1.0-beta.1", "0.1.0-beta.1"));
        assert!(!is_newer_version("v0.1.0-beta.1", "0.1.0"));
    }
}
