//! Pure-Rust ESP8266 ROM serial bootloader flasher (SLIP protocol).

use serialport::SerialPort;
use std::time::{Duration, Instant};

const CMD_FLASH_BEGIN: u8 = 0x02;
const CMD_FLASH_DATA: u8 = 0x03;
const CMD_FLASH_END: u8 = 0x04;
const CMD_SYNC: u8 = 0x08;

const FLASH_BLOCK_SIZE: usize = 1024;
const SLIP_END: u8 = 0xC0;
const SLIP_ESC: u8 = 0xDB;
const SLIP_ESC_END: u8 = 0xDC;
const SLIP_ESC_ESC: u8 = 0xDD;

fn slip_encode(payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(payload.len() + 16);
    out.push(SLIP_END);
    for &b in payload {
        match b {
            SLIP_END => {
                out.push(SLIP_ESC);
                out.push(SLIP_ESC_END);
            }
            SLIP_ESC => {
                out.push(SLIP_ESC);
                out.push(SLIP_ESC_ESC);
            }
            _ => out.push(b),
        }
    }
    out.push(SLIP_END);
    out
}

fn read_slip_frame(port: &mut dyn SerialPort, timeout: Duration) -> Result<Vec<u8>, String> {
    let deadline = Instant::now() + timeout;
    let mut in_frame = false;
    let mut escaped = false;
    let mut frame = Vec::new();
    let mut byte = [0u8; 1];

    while Instant::now() < deadline {
        match port.read(&mut byte) {
            Ok(1) => {
                let b = byte[0];
                if !in_frame {
                    if b == SLIP_END {
                        in_frame = true;
                        frame.clear();
                    }
                    continue;
                }
                if b == SLIP_END {
                    if !frame.is_empty() {
                        return Ok(frame);
                    }
                    continue;
                }
                if escaped {
                    escaped = false;
                    match b {
                        SLIP_ESC_END => frame.push(SLIP_END),
                        SLIP_ESC_ESC => frame.push(SLIP_ESC),
                        other => frame.push(other),
                    }
                } else if b == SLIP_ESC {
                    escaped = true;
                } else {
                    frame.push(b);
                }
            }
            Ok(_) => {}
            Err(ref e) if e.kind() == std::io::ErrorKind::TimedOut => {}
            Err(e) => return Err(format!("Serial read error: {e}")),
        }
    }
    Err("Timed out waiting for ESP8266 response".into())
}

fn send_cmd(
    port: &mut dyn SerialPort,
    cmd: u8,
    payload: &[u8],
    checksum: u32,
    timeout: Duration,
) -> Result<(), String> {
    let mut pkt = Vec::with_capacity(8 + payload.len());
    pkt.push(0x00); // direction = request
    pkt.push(cmd);
    pkt.extend_from_slice(&(payload.len() as u16).to_le_bytes());
    pkt.extend_from_slice(&checksum.to_le_bytes());
    pkt.extend_from_slice(payload);

    let encoded = slip_encode(&pkt);
    port.write_all(&encoded)
        .map_err(|e| format!("Serial write error: {e}"))?;
    port.flush().map_err(|e| format!("Serial flush error: {e}"))?;

    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        let resp = read_slip_frame(port, timeout)?;
        if resp.len() >= 10 && resp[0] == 0x01 && resp[1] == cmd {
            // ESP8266 ROM returns 2 status bytes at end of response data
            let status = resp[resp.len() - 2];
            let err_code = resp[resp.len() - 1];
            if status == 0 {
                return Ok(());
            }
            return Err(format!("ESP8266 bootloader error (cmd=0x{cmd:02X}, status={status}, err=0x{err_code:02X})"));
        }
    }
    Err(format!("No valid response for command 0x{cmd:02X}"))
}

fn enter_bootloader_reset(port: &mut dyn SerialPort) {
    // Classic ESP8266 DTR/RTS auto-reset sequence (same as esptool)
    let _ = port.write_data_terminal_ready(false);
    let _ = port.write_request_to_send(true);
    std::thread::sleep(Duration::from_millis(100));
    let _ = port.write_data_terminal_ready(true);
    let _ = port.write_request_to_send(false);
    std::thread::sleep(Duration::from_millis(50));
    let _ = port.write_data_terminal_ready(false);
}

fn sync_bootloader(port: &mut dyn SerialPort) -> Result<(), String> {
    let mut sync_payload = vec![0x07, 0x07, 0x12, 0x20];
    sync_payload.extend(std::iter::repeat_n(0x55u8, 32));

    for attempt in 0..8 {
        if attempt % 4 == 0 {
            enter_bootloader_reset(port);
        }
        let _ = port.clear(serialport::ClearBuffer::Input);
        if send_cmd(port, CMD_SYNC, &sync_payload, 0, Duration::from_millis(400)).is_ok() {
            // Drain any extra sync echoes
            for _ in 0..3 {
                let _ = read_slip_frame(port, Duration::from_millis(60));
            }
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Err("Could not sync with ESP8266 bootloader. Try holding the FLH button while plugging in USB-C.".into())
}

pub fn flash_esp8266<F>(port_name: &str, firmware: &[u8], mut on_output: F) -> Result<(), String>
where
    F: FnMut(&str),
{
    let mut port = serialport::new(port_name, 115_200)
        .timeout(Duration::from_millis(250))
        .open()
        .map_err(|e| {
            #[cfg(target_os = "linux")]
            if e.to_string().to_lowercase().contains("permission") {
                return format!(
                    "Permission denied opening {port_name}. Click 'Fix USB Permission' or run: sudo chmod 666 {port_name}"
                );
            }
            format!("Failed to open {port_name}: {e}")
        })?;

    on_output("Connecting to ESP8266 bootloader...");
    sync_bootloader(port.as_mut())?;
    on_output("Connected! Erasing and writing firmware...");

    let total_size = firmware.len();
    let num_blocks = total_size.div_ceil(FLASH_BLOCK_SIZE);
    let erase_size = total_size.div_ceil(4096) * 4096;

    let mut begin_payload = Vec::with_capacity(16);
    begin_payload.extend_from_slice(&(erase_size as u32).to_le_bytes());
    begin_payload.extend_from_slice(&(num_blocks as u32).to_le_bytes());
    begin_payload.extend_from_slice(&(FLASH_BLOCK_SIZE as u32).to_le_bytes());
    begin_payload.extend_from_slice(&0u32.to_le_bytes()); // offset 0x0

    send_cmd(port.as_mut(), CMD_FLASH_BEGIN, &begin_payload, 0, Duration::from_secs(15))?;

    for seq in 0..num_blocks {
        let start = seq * FLASH_BLOCK_SIZE;
        let end = (start + FLASH_BLOCK_SIZE).min(total_size);
        let mut block = [0xFFu8; FLASH_BLOCK_SIZE];
        block[..(end - start)].copy_from_slice(&firmware[start..end]);

        let checksum = block.iter().fold(0xEFu32, |acc, &b| acc ^ (b as u32));
        let mut data_payload = Vec::with_capacity(16 + FLASH_BLOCK_SIZE);
        data_payload.extend_from_slice(&(FLASH_BLOCK_SIZE as u32).to_le_bytes());
        data_payload.extend_from_slice(&(seq as u32).to_le_bytes());
        data_payload.extend_from_slice(&0u32.to_le_bytes());
        data_payload.extend_from_slice(&0u32.to_le_bytes());
        data_payload.extend_from_slice(&block);

        send_cmd(port.as_mut(), CMD_FLASH_DATA, &data_payload, checksum, Duration::from_secs(5))?;

        if (seq + 1) % 50 == 0 || seq + 1 == num_blocks {
            let pct = ((seq + 1) * 100) / num_blocks;
            on_output(&format!("Flashing... {pct}% ({}/{num_blocks} blocks)", seq + 1));
        }
    }

    let end_payload = 0u32.to_le_bytes(); // 0 = reboot into new firmware
    let _ = send_cmd(port.as_mut(), CMD_FLASH_END, &end_payload, 0, Duration::from_secs(3));

    // Hard reset via RTS so the ESP8266 boots cleanly into Improv
    let _ = port.write_request_to_send(true);
    std::thread::sleep(Duration::from_millis(100));
    let _ = port.write_request_to_send(false);

    on_output("Firmware flashed! Rebooting SLWF-08...");
    Ok(())
}
