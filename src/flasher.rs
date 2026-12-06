use crate::esp8266_flash::flash_esp8266;
use crate::improv::send_improv_wifi;
use base64::Engine;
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

pub fn flash_slwf08<F>(
    port_name: &str,
    wifi_ssid: &str,
    wifi_password: &str,
    mut on_output: F,
) -> Result<String, String>
where
    F: FnMut(&str),
{
    if wifi_ssid.trim().is_empty() {
        return Err("Wi-Fi SSID cannot be empty.".into());
    }

    let (bin_data, source_label) = if let Some(bin_path) = find_firmware_bin() {
        let data = std::fs::read(&bin_path).map_err(|e| format!("Failed to read firmware bin: {e}"))?;
        (data, bin_path.display().to_string())
    } else if !EMBEDDED_FIRMWARE.is_empty() {
        (EMBEDDED_FIRMWARE.to_vec(), "embedded slwf-08-universal.bin".to_string())
    } else {
        return Err("Pre-compiled firmware/slwf-08-universal.bin not found.".to_string());
    };

    flash_bin_native(&bin_data, &source_label, port_name, &mut on_output)?;
    send_improv_wifi(port_name, wifi_ssid.trim(), wifi_password, &mut on_output)?;

    let msg = "SLWF-08 flashed and Wi-Fi configured! Unplug it from your PC and plug it into your LG TV + 5V USB wall charger.";
    on_output(msg);
    Ok(msg.into())
}

fn flash_bin_native<F>(bin_data: &[u8], source_label: &str, port_name: &str, on_output: &mut F) -> Result<(), String>
where
    F: FnMut(&str),
{
    on_output(&format!("Opening {port_name} to flash {source_label}..."));
    flash_esp8266(port_name, bin_data, |line| on_output(line))
}
