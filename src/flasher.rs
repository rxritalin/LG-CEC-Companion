use crate::config::AppConfig;
use crate::esp8266_flash::flash_esp8266;
use crate::improv::send_improv_wifi;
use base64::Engine;
use directories::UserDirs;
use rand::RngCore;
use std::path::PathBuf;

#[derive(Debug, Clone)]
pub struct SerialPortInfo {
    pub device: String,
    pub description: String,
    pub is_likely_esp: bool,
}

impl SerialPortInfo {
    pub fn display_label(&self) -> String {
        if self.description.is_empty() {
            self.device.clone()
        } else {
            format!("{} — {}", self.device, self.description)
        }
    }
}

pub fn generate_api_key() -> String {
    let mut bytes = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut bytes);
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

fn is_likely_esp(text: &str) -> bool {
    let upper = text.to_uppercase();
    ["CH340", "CH341", "CP210", "FTDI", "USB-SERIAL", "USB SERIAL", "UART", "JTAG"]
        .iter()
        .any(|tok| upper.contains(tok))
}

pub fn list_serial_ports() -> Vec<SerialPortInfo> {
    let mut result = Vec::new();
    if let Ok(ports) = serialport::available_ports() {
        for p in ports {
            let desc = match p.port_type {
                serialport::SerialPortType::UsbPort(info) => {
                    info.product.unwrap_or_else(|| info.manufacturer.unwrap_or_else(|| "USB Serial".into()))
                }
                _ => String::new(),
            };
            let likely = is_likely_esp(&desc) || is_likely_esp(&p.port_name);
            result.push(SerialPortInfo {
                device: p.port_name,
                description: desc,
                is_likely_esp: likely,
            });
        }
    }
    result.sort_by(|a, b| (!a.is_likely_esp, &a.device).cmp(&(!b.is_likely_esp, &b.device)));
    result
}

const EMBEDDED_FIRMWARE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/embedded_firmware.bin"));

pub fn find_firmware_bin() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("firmware").join("slwf-08-universal.bin"));
            candidates.push(dir.join("slwf-08-universal.bin"));
            #[cfg(target_os = "macos")]
            if let Some(contents) = dir.parent() {
                candidates.push(contents.join("Resources").join("firmware").join("slwf-08-universal.bin"));
            }
        }
    }
    candidates.push(PathBuf::from("firmware").join("slwf-08-universal.bin"));
    candidates.into_iter().find(|p| p.is_file())
}

pub fn get_firmware_bytes() -> Result<(Vec<u8>, String), String> {
    if let Some(bin_path) = find_firmware_bin() {
        let data = std::fs::read(&bin_path).map_err(|e| format!("Failed to read firmware bin: {e}"))?;
        Ok((data, bin_path.display().to_string()))
    } else if !EMBEDDED_FIRMWARE.is_empty() {
        Ok((EMBEDDED_FIRMWARE.to_vec(), "embedded slwf-08-universal.bin".to_string()))
    } else {
        Err("Pre-compiled firmware/slwf-08-universal.bin not found.".to_string())
    }
}

pub fn export_firmware_bin() -> Result<PathBuf, String> {
    let (data, _) = get_firmware_bytes()?;
    let target_dir = UserDirs::new()
        .and_then(|u| u.download_dir().map(|p| p.to_path_buf()))
        .unwrap_or_else(|| std::env::temp_dir());
    std::fs::create_dir_all(&target_dir).map_err(|e| e.to_string())?;
    let out_path = target_dir.join("slwf-08-universal.bin");
    std::fs::write(&out_path, &data).map_err(|e| format!("Failed to write firmware file: {e}"))?;
    Ok(out_path)
}

pub fn ota_update_slwf08(config: &AppConfig) -> Result<String, String> {
    let (data, _label) = get_firmware_bytes()?;
    let url = format!("{}/update", config.base_url());

    let client = reqwest::blocking::Client::builder()
        .timeout(std::time::Duration::from_secs(60))
        .build()
        .map_err(|e| format!("HTTP client error: {e}"))?;

    let part = reqwest::blocking::multipart::Part::bytes(data)
        .file_name("slwf-08-universal.bin")
        .mime_str("application/octet-stream")
        .map_err(|e| e.to_string())?;
    let form = reqwest::blocking::multipart::Form::new().part("update", part);

    let mut req = client.post(&url).multipart(form);
    if !config.username.is_empty() || !config.password.is_empty() {
        req = req.basic_auth(&config.username, Some(&config.password));
    }

    let resp = req.send().map_err(|e| format!("OTA upload failed ({url}): {e}"))?;
    if resp.status().is_success() {
        Ok("OTA update uploaded! SLWF-08 is rebooting (~15s).".into())
    } else {
        Err(format!("SLWF-08 returned HTTP {} during OTA update", resp.status().as_u16()))
    }
}

pub fn flash_slwf08<F>(
    port_name: &str,
    wifi_ssid: &str,
    wifi_password: &str,
    mut on_output: F,
) -> Result<(String, Option<String>), String>
where
    F: FnMut(&str),
{
    if wifi_ssid.trim().is_empty() {
        return Err("Wi-Fi SSID cannot be empty.".into());
    }

    let (bin_data, source_label) = get_firmware_bytes()?;

    flash_bin_native(&bin_data, &source_label, port_name, &mut on_output)?;
    let (_improv_msg, detected_host) = send_improv_wifi(port_name, wifi_ssid.trim(), wifi_password, &mut on_output)?;

    let msg = if let Some(ref ip) = detected_host {
        format!("SLWF-08 flashed and connected at {ip}! Move it to your TV + 5V USB wall charger.")
    } else {
        "SLWF-08 flashed and Wi-Fi configured! Move it to your TV + 5V USB wall charger.".to_string()
    };
    on_output(&msg);
    Ok((msg, detected_host))
}

fn flash_bin_native<F>(bin_data: &[u8], source_label: &str, port_name: &str, on_output: &mut F) -> Result<(), String>
where
    F: FnMut(&str),
{
    on_output(&format!("Opening {port_name} to flash {source_label}..."));
    flash_esp8266(port_name, bin_data, |line| on_output(line))
}
