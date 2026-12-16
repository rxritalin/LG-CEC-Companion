use std::io::{Read, Write};
use std::time::{Duration, Instant};

pub const IMPROV_HEADER: &[u8; 6] = b"IMPROV";
pub const IMPROV_VERSION: u8 = 0x01;

pub const TYPE_CURRENT_STATE: u8 = 0x01;
pub const TYPE_ERROR_STATE: u8 = 0x02;
pub const TYPE_RPC_COMMAND: u8 = 0x03;
pub const TYPE_RPC_RESULT: u8 = 0x04;

pub const CMD_WIFI_SETTINGS: u8 = 0x01;
pub const STATE_PROVISIONED: u8 = 0x04;

pub fn build_improv_packet(packet_type: u8, data: &[u8]) -> Result<Vec<u8>, String> {
    if data.len() > 255 {
        return Err("Improv payload exceeds 255 bytes".into());
    }
    let mut pkt = Vec::with_capacity(10 + data.len());
    pkt.extend_from_slice(IMPROV_HEADER);
    pkt.push(IMPROV_VERSION);
    pkt.push(packet_type);
    pkt.push(data.len() as u8);
    pkt.extend_from_slice(data);
    let checksum: u8 = pkt.iter().fold(0u8, |acc, &b| acc.wrapping_add(b));
    pkt.push(checksum);
    Ok(pkt)
}

pub fn build_wifi_settings_packet(ssid: &str, password: &str) -> Result<Vec<u8>, String> {
    let ssid_b = ssid.as_bytes();
    let pw_b = password.as_bytes();
    let inner_len = 1 + ssid_b.len() + 1 + pw_b.len();
    if ssid_b.len() > 255 || pw_b.len() > 255 || inner_len + 2 > 255 {
        return Err("SSID or password too long for Improv packet".into());
    }
    let mut payload = Vec::with_capacity(2 + inner_len);
    payload.push(CMD_WIFI_SETTINGS);
    payload.push(inner_len as u8);
    payload.push(ssid_b.len() as u8);
    payload.extend_from_slice(ssid_b);
    payload.push(pw_b.len() as u8);
    payload.extend_from_slice(pw_b);
    build_improv_packet(TYPE_RPC_COMMAND, &payload)
}

pub fn parse_improv_packets(buffer: &mut Vec<u8>) -> Vec<(u8, Vec<u8>)> {
    let mut packets = Vec::new();
    loop {
        let pos = buffer.windows(6).position(|w| w == IMPROV_HEADER);
        let Some(idx) = pos else {
            if buffer.len() > 5 {
                let keep_from = buffer.len() - 5;
                buffer.drain(..keep_from);
            }
            break;
        };
        if idx > 0 {
            buffer.drain(..idx);
        }
        if buffer.len() < 9 {
            break;
        }
        let len = buffer[8] as usize;
        let total = 9 + len + 1;
        if buffer.len() < total {
            break;
        }
        let raw: Vec<u8> = buffer.drain(..total).collect();
        let expected_sum: u8 = raw[..total - 1].iter().fold(0u8, |acc, &b| acc.wrapping_add(b));
        if expected_sum == raw[total - 1] {
            packets.push((raw[7], raw[9..total - 1].to_vec()));
        }
    }
    packets
}

pub fn extract_host_from_rpc_result(data: &[u8]) -> Option<String> {
    // RPC_RESULT payload: [command_id, total_len, str1_len, str1_bytes..., ...]
    if data.len() < 3 {
        return None;
    }
    let mut pos = 2;
    while pos < data.len() {
        let slen = data[pos] as usize;
        pos += 1;
        if pos + slen > data.len() {
            break;
        }
        if let Ok(url) = std::str::from_utf8(&data[pos..pos + slen]) {
            if let Some(rest) = url.strip_prefix("http://").or_else(|| url.strip_prefix("https://")) {
                let host_port = rest.split('/').next().unwrap_or("");
                let host = host_port.split(':').next().unwrap_or("");
                if !host.is_empty() {
                    return Some(host.to_string());
                }
            }
        }
        pos += slen;
    }
    None
}

pub fn send_improv_wifi<F>(
    port_name: &str,
    ssid: &str,
    password: &str,
    mut on_output: F,
) -> Result<(String, Option<String>), String>
where
    F: FnMut(&str),
{
    let packet = build_wifi_settings_packet(ssid, password)?;
    on_output(&format!("Sending Wi-Fi credentials for '{ssid}' via Improv Serial on {port_name}..."));

    let mut port = serialport::new(port_name, 115_200)
        .timeout(Duration::from_millis(400))
        .open()
        .map_err(|e| format!("Failed to open {port_name}: {e}"))?;

    std::thread::sleep(Duration::from_millis(1500));
    port.write_all(&packet).map_err(|e| format!("Serial write error: {e}"))?;
    port.flush().map_err(|e| format!("Serial flush error: {e}"))?;

    let mut buf = Vec::new();
    let mut chunk = [0u8; 256];
    let deadline = Instant::now() + Duration::from_secs(20);
    let mut provisioned = false;

    while Instant::now() < deadline {
        if let Ok(n) = port.read(&mut chunk) {
            if n > 0 {
                buf.extend_from_slice(&chunk[..n]);
                for (pkt_type, data) in parse_improv_packets(&mut buf) {
                    if pkt_type == TYPE_CURRENT_STATE && data.first() == Some(&STATE_PROVISIONED) {
                        on_output("Device connected to Wi-Fi and provisioned!");
                        provisioned = true;
                    } else if pkt_type == TYPE_ERROR_STATE {
                        if let Some(&err) = data.first() {
                            if err != 0x00 {
                                let desc = match err {
                                    0x01 => "Invalid RPC packet",
                                    0x02 => "Unknown RPC command",
                                    0x03 => "Unable to connect to Wi-Fi (check SSID & password)",
                                    0x04 => "Not authorized",
                                    _ => "Provisioning failed",
                                };
                                return Err(format!("Improv error 0x{err:02X}: {desc}"));
                            }
                        }
                    } else if pkt_type == TYPE_RPC_RESULT {
                        let detected_host = extract_host_from_rpc_result(&data);
                        if let Some(ref h) = detected_host {
                            on_output(&format!("SLWF-08 connected on IP: {h}"));
                        } else {
                            on_output("Wi-Fi provisioning accepted by SLWF-08!");
                        }
                        return Ok(("Provisioned and connected to Wi-Fi!".into(), detected_host));
                    }
                }
            }
        }
    }
    if provisioned {
        Ok(("Provisioned and connected to Wi-Fi!".into(), None))
    } else {
        Ok(("Wi-Fi credentials sent (device may still be connecting).".into(), None))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_improv_packet_and_checksum() {
        let pkt = build_wifi_settings_packet("HomeNet", "secret123").unwrap();
        assert_eq!(&pkt[..6], IMPROV_HEADER);
        assert_eq!(pkt[6], IMPROV_VERSION);
        assert_eq!(pkt[7], TYPE_RPC_COMMAND);
        let sum: u8 = pkt[..pkt.len() - 1].iter().fold(0u8, |a, &b| a.wrapping_add(b));
        assert_eq!(sum, pkt[pkt.len() - 1]);
    }

    #[test]
    fn test_parse_improv_stream() {
        let p1 = build_improv_packet(TYPE_CURRENT_STATE, &[STATE_PROVISIONED]).unwrap();
        let p2 = build_wifi_settings_packet("Net", "Pass").unwrap();
        let mut stream = b"boot noise...".to_vec();
        stream.extend_from_slice(&p1);
        stream.extend_from_slice(&p2);

        let parsed = parse_improv_packets(&mut stream);
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0], (TYPE_CURRENT_STATE, vec![STATE_PROVISIONED]));
        assert_eq!(parsed[1].0, TYPE_RPC_COMMAND);
        assert!(stream.is_empty());
    }

    #[test]
    fn test_extract_host_from_rpc_result() {
        let url = b"http://192.168.86.105:80";
        let mut data = vec![CMD_WIFI_SETTINGS, (url.len() + 1) as u8, url.len() as u8];
        data.extend_from_slice(url);
        assert_eq!(extract_host_from_rpc_result(&data), Some("192.168.86.105".to_string()));
    }
}
