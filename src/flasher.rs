use crate::improv::send_improv_wifi;
use base64::Engine;
use rand::RngCore;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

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

    let bin_path = find_firmware_bin().ok_or_else(|| {
        "Pre-compiled firmware/slwf-08-universal.bin not found next to the executable.".to_string()
    })?;

    flash_bin_native(&bin_path, port_name, &mut on_output)?;
    send_improv_wifi(port_name, wifi_ssid.trim(), wifi_password, &mut on_output)?;

    let msg = "SLWF-08 flashed and Wi-Fi configured! Unplug it from your PC and plug it into your LG TV + 5V USB wall charger.";
    on_output(msg);
    Ok(msg.into())
}

fn flash_bin_native<F>(bin_path: &Path, port_name: &str, on_output: &mut F) -> Result<(), String>
where
    F: FnMut(&str),
{
    on_output(&format!("Opening {} to flash {}...", port_name, bin_path.display()));
    let bin_data = std::fs::read(bin_path).map_err(|e| format!("Failed to read firmware bin: {e}"))?;

    // Try native espflash library first
    let serial = serialport::new(port_name, 115_200)
        .timeout(std::time::Duration::from_secs(3))
        .open_native()
        .map_err(|e| format!("Failed to open serial port {port_name}: {e}"))?;

    let port_info = serialport::available_ports()
        .ok()
        .and_then(|list| list.into_iter().find(|p| p.port_name == port_name));

    let usb_info = match port_info.map(|p| p.port_type) {
        Some(serialport::SerialPortType::UsbPort(u)) => u,
        _ => serialport::UsbPortInfo {
            vid: 0x1A86,
            pid: 0x7523,
            serial_number: None,
            manufacturer: None,
            product: None,
        },
    };

    let flasher = espflash::flasher::Flasher::connect(
        serial,
        usb_info,
        Some(460_800),
        true,
        false,
        false,
        None,
        Default::default(),
        Default::default(),
    )
    .map_err(|e| format!("espflash connect failed: {e}"));

    match flasher {
        Ok(mut f) => {
            on_output("Connected to ESP8266! Writing firmware to flash...");
            f.write_bin_to_flash(0x0, &bin_data, None)
                .map_err(|e| format!("Flash write error: {e}"))?;
            on_output("Flash write complete! Rebooting SLWF-08...");
            Ok(())
        }
        Err(native_err) => {
            // Optional fallback if user has esptool on PATH
            if let Ok(status) = Command::new("esptool")
                .args(["--chip", "esp8266", "--port", port_name, "--baud", "460800", "write_flash", "0x0"])
                .arg(bin_path)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
            {
                if status.success() {
                    return Ok(());
                }
            }
            Err(native_err)
        }
    }
}
