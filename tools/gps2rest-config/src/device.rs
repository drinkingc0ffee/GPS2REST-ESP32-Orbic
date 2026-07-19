use std::collections::HashMap;
use std::io::{Read, Write};
use std::time::{Duration, Instant};

use serialport::{SerialPort, SerialPortType};
use thiserror::Error;

/// Espressif USB VID (ESP32-C3 SuperMini CDC / JTAG serial).
const ESPRESSIF_VID: u16 = 0x303A;

#[derive(Debug, Error)]
pub enum DeviceError {
    #[error("{0}")]
    Message(String),
    #[error(transparent)]
    Serial(#[from] serialport::Error),
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

#[derive(Debug, Clone, Default)]
pub struct DeviceStatus {
    pub wifi_ssid: String,
    pub wifi_pass_set: bool,
    pub wifi_connected: bool,
    pub wifi_status: String,
    pub wifi_ip: String,
    pub ip_mode: String,
    pub static_ip: String,
    pub static_gateway: String,
    pub static_netmask: String,
    pub static_dns: String,
    pub push: bool,
    pub pull: bool,
    pub gps_url: String,
    pub frequency_s: u32,
    pub rayhunter_time_sync: bool,
    pub rayhunter_time_url: String,
    pub rayhunter_time_url_effective: String,
    pub rayhunter_time_cache_s: u32,
    pub rayhunter_time_margin_s: u32,
    pub rayhunter_time_last_ok: bool,
    pub rayhunter_time_last_unix: u32,
    pub rayhunter_time_last_source: String,
    pub privacy_mode: String,
    pub truncation_precision: i32,
    pub noise_radius_m: f64,
    pub push_jwt_enabled: bool,
    pub pull_jwt_enabled: bool,
    pub push_jwt_pin_configured: bool,
    pub pull_jwt_pin_configured: bool,
    pub push_jwt_secret_ready: bool,
    pub pull_jwt_secret_ready: bool,
    pub gps_fix_valid: bool,
    pub gps_lat: f64,
    pub gps_lon: f64,
    pub gps_sats: u32,
    pub gps_alt_valid: bool,
    pub gps_alt_m: f64,
    pub gps_speed_valid: bool,
    pub gps_speed_kmh: f64,
    pub gps_course_valid: bool,
    pub gps_course_deg: f64,
    pub gps_hdop_valid: bool,
    pub gps_hdop: f64,
    pub gps_age_ms: u32,
    pub gps_shared_valid: bool,
    pub gps_shared_lat: f64,
    pub gps_shared_lon: f64,
    pub last_push_ok: Option<bool>,
    pub last_push_http: i32,
    pub last_push_lat: f64,
    pub last_push_lon: f64,
    pub last_push_age_s: i64,
    pub last_push_detail: String,
    pub dashboard_port: u16,
    #[allow(dead_code)]
    pub raw_lines: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct WifiNetwork {
    pub ssid: String,
    pub rssi: i32,
    pub secure: bool,
    pub auth: String,
    pub channel: i32,
}

/// One serial port with ranking metadata for the UI.
#[derive(Debug, Clone)]
pub struct PortCandidate {
    pub path: String,
    /// Short human label for the combo box.
    pub label: String,
    /// Extra detail (VID/PID, product).
    pub detail: String,
    pub score: i32,
    pub likely_gps2rest: bool,
    /// Some(true) if STATUS probe succeeded.
    pub probed_ok: Option<bool>,
}

impl PortCandidate {
    pub fn display(&self) -> String {
        if self.detail.is_empty() {
            self.label.clone()
        } else {
            format!("{} - {}", self.label, self.detail)
        }
    }
}

pub struct DeviceLink {
    port: Box<dyn SerialPort>,
    buf: Vec<u8>,
}

impl DeviceLink {
    /// Discover ports, rank USB/Espressif candidates, and probe likely ones.
    pub fn discover_ports(probe: bool) -> Vec<PortCandidate> {
        let infos = serialport::available_ports().unwrap_or_default();
        let mut candidates: Vec<PortCandidate> = infos
            .into_iter()
            .filter(|info| keep_port_name(&info.port_name))
            .map(|info| rank_port(&info.port_name, &info.port_type))
            .collect();

        candidates.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.path.cmp(&b.path)));

        if probe {
            // Probe only the top USB-ish candidates so Bluetooth/audio stays untouched.
            let probe_paths: Vec<String> = candidates
                .iter()
                .filter(|c| c.score >= 100)
                .take(6)
                .map(|c| c.path.clone())
                .collect();

            for path in probe_paths {
                let ok = probe_gps2rest(&path);
                if let Some(c) = candidates.iter_mut().find(|c| c.path == path) {
                    c.probed_ok = Some(ok);
                    if ok {
                        c.score += 10_000;
                        c.likely_gps2rest = true;
                        c.label = format!("GPS2REST - {}", short_name(&c.path));
                    }
                }
            }
            candidates.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.path.cmp(&b.path)));
        }

        candidates
    }

    pub fn best_port(ports: &[PortCandidate]) -> String {
        ports
            .iter()
            .find(|c| c.probed_ok == Some(true))
            .or_else(|| ports.iter().find(|c| c.likely_gps2rest))
            .or_else(|| ports.iter().find(|c| c.score >= 100))
            .map(|c| c.path.clone())
            .unwrap_or_default()
    }

    pub fn open(path: &str) -> Result<Self, DeviceError> {
        Self::open_with_settle(path, Duration::from_millis(400))
    }

    fn open_with_settle(path: &str, settle: Duration) -> Result<Self, DeviceError> {
        let port = serialport::new(path, 115_200)
            .timeout(Duration::from_millis(50))
            .open()?;
        let mut link = Self {
            port,
            buf: Vec::new(),
        };
        std::thread::sleep(settle);
        let _ = link.read_available();
        Ok(link)
    }

    fn read_available(&mut self) -> Result<String, DeviceError> {
        let mut tmp = [0u8; 512];
        loop {
            match self.port.read(&mut tmp) {
                Ok(0) => break,
                Ok(n) => self.buf.extend_from_slice(&tmp[..n]),
                Err(e) if e.kind() == std::io::ErrorKind::TimedOut => break,
                Err(e) => return Err(e.into()),
            }
        }
        let text = String::from_utf8_lossy(&self.buf).to_string();
        self.buf.clear();
        Ok(text)
    }

    pub fn send_line(&mut self, line: &str) -> Result<String, DeviceError> {
        let timeout = command_timeout(line);
        self.send_line_timeout(line, timeout)
    }

    pub fn send_line_with_progress<F>(
        &mut self,
        line: &str,
        mut on_progress: F,
    ) -> Result<String, DeviceError>
    where
        F: FnMut(Duration /*elapsed*/, &str /*latest device line*/),
    {
        let timeout = command_timeout(line);
        self.send_line_timeout_with_progress(line, timeout, &mut on_progress)
    }

    fn send_line_timeout(&mut self, line: &str, timeout: Duration) -> Result<String, DeviceError> {
        self.send_line_timeout_with_progress(line, timeout, &mut |_, _| {})
    }

    fn send_line_timeout_with_progress<F>(
        &mut self,
        line: &str,
        timeout: Duration,
        on_progress: &mut F,
    ) -> Result<String, DeviceError>
    where
        F: FnMut(Duration, &str),
    {
        let mut cmd = line.trim().to_string();
        cmd.push('\n');
        self.port.write_all(cmd.as_bytes())?;
        self.port.flush()?;

        let started = Instant::now();
        let deadline = started + timeout;
        let mut collected = String::new();
        let mut last_tick = Instant::now();
        let mut last_line = String::new();
        while Instant::now() < deadline {
            let chunk = self.read_available()?;
            if !chunk.is_empty() {
                collected.push_str(&chunk);
                if let Some(l) = collected.lines().rev().find(|l| !l.trim().is_empty()) {
                    last_line = l.trim().to_string();
                }
                if response_complete(line, &collected) {
                    std::thread::sleep(Duration::from_millis(120));
                    collected.push_str(&self.read_available()?);
                    break;
                }
            }
            if last_tick.elapsed() >= Duration::from_secs(2) {
                on_progress(started.elapsed(), &last_line);
                last_tick = Instant::now();
            }
            std::thread::sleep(Duration::from_millis(40));
        }
        if collected.is_empty() {
            return Err(DeviceError::Message(
                "No response from device (is GPS2REST firmware running?)".into(),
            ));
        }
        if !response_complete(line, &collected) {
            return Err(DeviceError::Message(format!(
                "Timed out waiting for device after {}s. Last output:\n{}",
                timeout.as_secs(),
                collected.trim()
            )));
        }
        Ok(collected)
    }

    pub fn query_status(&mut self) -> Result<DeviceStatus, DeviceError> {
        let raw = self.send_line("STATUS")?;
        parse_status(&raw)
    }

    pub fn scan_wifi(&mut self) -> Result<Vec<WifiNetwork>, DeviceError> {
        // Full-channel scan with retries can take a while on the device.
        let raw = self.send_line_timeout("WIFI_SCAN", Duration::from_secs(45))?;
        parse_wifi_scan(&raw)
    }

    pub fn scan_wifi_ssid(&mut self, ssid: &str) -> Result<Vec<WifiNetwork>, DeviceError> {
        let cmd = format!("WIFI_SCAN_SSID {}", ssid.trim());
        let raw = self.send_line_timeout(&cmd, Duration::from_secs(45))?;
        parse_wifi_scan(&raw)
    }

    pub fn wifi_reconnect(&mut self) -> Result<(), DeviceError> {
        let resp = self.send_line("WIFI_RECONNECT")?;
        if resp.contains("ERR ") {
            return Err(DeviceError::Message(resp));
        }
        Ok(())
    }

    pub fn apply_commands(&mut self, cmds: &[String]) -> Result<Vec<String>, DeviceError> {
        self.apply_commands_with_progress(cmds, &mut |_, _| {})
    }

    pub fn apply_commands_with_progress<F>(
        &mut self,
        cmds: &[String],
        on_progress: &mut F,
    ) -> Result<Vec<String>, DeviceError>
    where
        F: FnMut(Duration, &str),
    {
        let mut logs = Vec::new();
        for cmd in cmds {
            let upper = cmd.trim().to_ascii_uppercase();
            let resp = if upper.starts_with("SET_JWT_PIN")
                || upper.starts_with("SET_PUSH_JWT_PIN")
                || upper.starts_with("SET_PULL_JWT_PIN")
            {
                // Legacy on-device PBKDF2 path only.
                self.send_line_with_progress(cmd, |elapsed, line| on_progress(elapsed, line))?
            } else {
                self.send_line(cmd)?
            };
            logs.push(format!("> {cmd}"));
            for line in resp.lines() {
                let t = line.trim();
                if !t.is_empty() {
                    logs.push(t.to_string());
                }
            }
            if resp.contains("ERR ") {
                return Err(DeviceError::Message(format!(
                    "Device error while running: {cmd}\n{resp}"
                )));
            }
        }
        Ok(logs)
    }
}

fn parse_wifi_scan(raw: &str) -> Result<Vec<WifiNetwork>, DeviceError> {
    let mut networks = Vec::new();
    let mut in_block = false;
    for line in raw.lines() {
        let line = line.trim();
        if line == "BEGIN_WIFI_SCAN" {
            in_block = true;
            continue;
        }
        if line == "END_WIFI_SCAN" {
            break;
        }
        if !in_block || !line.starts_with("idx=") {
            continue;
        }
        let mut ssid = String::new();
        let mut rssi = 0i32;
        let mut secure = false;
        let mut auth = String::new();
        let mut channel = 0i32;
        for part in line.split(';') {
            if let Some(v) = part.strip_prefix("ssid=") {
                ssid = v.to_string();
            } else if let Some(v) = part.strip_prefix("rssi=") {
                rssi = v.parse().unwrap_or(0);
            } else if let Some(v) = part.strip_prefix("secure=") {
                secure = v == "1";
            } else if let Some(v) = part.strip_prefix("auth=") {
                auth = v.to_string();
            } else if let Some(v) = part.strip_prefix("ch=") {
                channel = v.parse().unwrap_or(0);
            }
        }
        if !ssid.is_empty() {
            networks.push(WifiNetwork {
                ssid,
                rssi,
                secure,
                auth,
                channel,
            });
        }
    }
    // Strongest signal first; de-dupe SSID keeping best RSSI.
    networks.sort_by(|a, b| b.rssi.cmp(&a.rssi).then_with(|| a.ssid.cmp(&b.ssid)));
    let mut seen = std::collections::HashSet::new();
    networks.retain(|n| seen.insert(n.ssid.clone()));
    Ok(networks)
}

fn command_timeout(cmd: &str) -> Duration {
    let upper = cmd.trim().to_ascii_uppercase();
    // Legacy on-device PBKDF2 only. Preferred SET_JWT_SECRET is a fast NVS write.
    if upper.starts_with("SET_JWT_PIN")
        || upper.starts_with("SET_PUSH_JWT_PIN")
        || upper.starts_with("SET_PULL_JWT_PIN")
    {
        Duration::from_secs(300)
    } else if upper.starts_with("SET_JWT_SECRET")
        || upper.starts_with("SET_PUSH_JWT_SECRET")
        || upper.starts_with("SET_PULL_JWT_SECRET")
    {
        Duration::from_secs(15)
    } else if upper.starts_with("WIFI_SCAN") {
        Duration::from_secs(45)
    } else {
        Duration::from_secs(12)
    }
}

fn is_final_ok_or_err(line: &str) -> bool {
    let t = line.trim();
    if t.starts_with("ERR ") {
        return true;
    }
    if !t.starts_with("OK ") {
        return false;
    }
    // Older firmware printed "OK deriving..." before PBKDF2 finished — ignore that.
    let lower = t.to_ascii_lowercase();
    !lower.contains("deriving")
}

fn response_complete(cmd: &str, collected: &str) -> bool {
    if collected.contains("END_STATUS") || collected.contains("END_WIFI_SCAN") {
        return true;
    }
    let upper = cmd.trim().to_ascii_uppercase();
    if upper.starts_with("SET_JWT_SECRET")
        || upper.starts_with("SET_PUSH_JWT_SECRET")
        || upper.starts_with("SET_PULL_JWT_SECRET")
    {
        return collected.lines().any(|l| {
            let t = l.trim();
            t.starts_with("ERR ")
                || t.starts_with("OK JWT secret")
                || t.contains("secret stored")
                || t.contains("secret begin")
                || t.contains("secret append")
        });
    }
    if upper.starts_with("SET_JWT_PIN")
        || upper.starts_with("SET_PUSH_JWT_PIN")
        || upper.starts_with("SET_PULL_JWT_PIN")
    {
        // Prefer the post-derivation success line when present.
        if collected.lines().any(|l| {
            let t = l.trim();
            t.starts_with("ERR ")
                || t.contains("secret ready")
                || t.starts_with("OK JWT PIN")
        }) {
            return true;
        }
        return false;
    }
    collected.lines().any(is_final_ok_or_err)
}

fn probe_gps2rest(path: &str) -> bool {
    let Ok(mut link) = DeviceLink::open_with_settle(path, Duration::from_millis(200)) else {
        return false;
    };
    match link.send_line_timeout("STATUS", Duration::from_millis(1800)) {
        Ok(raw) => raw.contains("BEGIN_STATUS") && raw.contains("END_STATUS"),
        Err(_) => false,
    }
}

fn keep_port_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    // On macOS prefer cu.* callout devices; tty.* duplicates the same USB interface.
    if cfg!(target_os = "macos") && lower.contains("/tty.") {
        return false;
    }
    true
}

fn short_name(path: &str) -> String {
    path.rsplit('/').next().unwrap_or(path).to_string()
}

fn looks_like_bluetooth(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    n.contains("bluetooth")
        || n.contains("blth")
        || n.contains("incoming-port")
        || n.contains("soundcore")
        || n.contains("airpods")
        || n.contains("headset")
        || n.contains("hands-free")
        || n.contains("bose")
        || n.contains("sony")
}

fn rank_port(path: &str, port_type: &SerialPortType) -> PortCandidate {
    let short = short_name(path);
    let lower = path.to_ascii_lowercase();
    let mut score = 0i32;
    let mut detail = String::new();
    let mut label = short.clone();
    let mut likely = false;

    match port_type {
        SerialPortType::UsbPort(usb) => {
            score += 200;
            let product = usb.product.clone().unwrap_or_default();
            let mfg = usb.manufacturer.clone().unwrap_or_default();
            detail = format!("{:04X}:{:04X}", usb.vid, usb.pid);
            if !product.is_empty() {
                detail = format!("{detail} - {product}");
            } else if !mfg.is_empty() {
                detail = format!("{detail} - {mfg}");
            }

            if usb.vid == ESPRESSIF_VID {
                score += 800;
                likely = true;
                label = format!("ESP32 - {short}");
            } else if product.to_ascii_lowercase().contains("jtag")
                || product.to_ascii_lowercase().contains("serial")
                || mfg.to_ascii_lowercase().contains("espressif")
            {
                score += 400;
                likely = true;
                label = format!("USB serial - {short}");
            } else {
                label = format!("USB - {short}");
            }
        }
        SerialPortType::BluetoothPort => {
            score -= 1000;
            label = format!("Bluetooth - {short}");
            detail = "not a GPS2REST device".into();
        }
        SerialPortType::PciPort => {
            score += 20;
            label = format!("Built-in - {short}");
        }
        SerialPortType::Unknown => {
            if looks_like_bluetooth(&lower) {
                score -= 1000;
                label = format!("Bluetooth - {short}");
                detail = "not a GPS2REST device".into();
            } else {
                score += 10;
            }
        }
    }

    // Name heuristics (portable across macOS / Linux / Windows).
    if lower.contains("usbmodem")
        || lower.contains("ttyacm")
        || lower.contains("ttyusb")
        || lower.contains("wchusbserial")
        || lower.contains("usbserial")
        || lower.contains("slab_usbtouart")
        || lower.contains("cp210")
        || lower.contains("ch34")
    {
        score += 300;
        likely = true;
        if !label.starts_with("ESP32") && !label.starts_with("GPS2REST") {
            label = format!("USB modem - {short}");
        }
    }

    // Windows COMx without USB metadata still beats Bluetooth.
    if cfg!(windows) && lower.contains("com") && score >= 0 {
        score += 50;
    }

    if looks_like_bluetooth(&lower) {
        score = score.min(-500);
        likely = false;
    }

    PortCandidate {
        path: path.to_string(),
        label,
        detail,
        score,
        likely_gps2rest: likely,
        probed_ok: None,
    }
}

fn parse_status(raw: &str) -> Result<DeviceStatus, DeviceError> {
    let mut map = HashMap::new();
    let mut in_block = false;
    let mut raw_lines = Vec::new();
    for line in raw.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        raw_lines.push(line.to_string());
        if line == "BEGIN_STATUS" {
            in_block = true;
            continue;
        }
        if line == "END_STATUS" {
            break;
        }
        if in_block {
            if let Some((k, v)) = line.split_once('=') {
                map.insert(k.to_string(), v.to_string());
            }
        }
    }
    if map.is_empty() {
        return Err(DeviceError::Message(
            "Could not parse STATUS block (flash GPS2REST firmware, not the smoke test)".into(),
        ));
    }

    let get = |k: &str| map.get(k).cloned().unwrap_or_default();
    let get_i = |k: &str| get(k).parse::<i64>().unwrap_or(0);
    let get_u = |k: &str| get(k).parse::<u32>().unwrap_or(0);
    let get_f = |k: &str| get(k).parse::<f64>().unwrap_or(0.0);
    let get_b = |k: &str| get(k) == "1";
    // Firmware before independent push/pull JWT reported one shared policy.
    // Treat it as both directions rather than falsely showing the new controls
    // as disabled until the firmware is upgraded.
    let has_role_jwt_status = map.contains_key("push_jwt_enabled")
        || map.contains_key("pull_jwt_enabled");
    let legacy_jwt_enabled = get_b("jwt_enabled");
    let legacy_jwt_pin_configured = get_b("jwt_pin_configured");
    let legacy_jwt_secret_ready = get_b("jwt_secret_ready");

    let last_ok = match get_i("last_push_ok") {
        -1 => None,
        0 => Some(false),
        _ => Some(true),
    };

    Ok(DeviceStatus {
        wifi_ssid: get("wifi_ssid"),
        wifi_pass_set: get_b("wifi_pass_set"),
        wifi_connected: get_b("wifi_connected"),
        wifi_status: get("wifi_status"),
        wifi_ip: get("wifi_ip"),
        ip_mode: get("ip_mode"),
        static_ip: get("static_ip"),
        static_gateway: get("static_gateway"),
        static_netmask: get("static_netmask"),
        static_dns: get("static_dns"),
        push: get_b("push"),
        pull: get_b("pull"),
        gps_url: get("gps_url"),
        frequency_s: get_u("frequency_s").max(5),
        rayhunter_time_sync: if map.contains_key("rayhunter_time_sync") {
            get_b("rayhunter_time_sync")
        } else {
            true
        },
        rayhunter_time_url: get("rayhunter_time_url"),
        rayhunter_time_url_effective: get("rayhunter_time_url_effective"),
        rayhunter_time_cache_s: {
            let v = get_u("rayhunter_time_cache_s");
            if v == 0 { 45 } else { v.clamp(5, 600) }
        },
        rayhunter_time_margin_s: get_u("rayhunter_time_margin_s").min(10),
        rayhunter_time_last_ok: get_b("rayhunter_time_last_ok"),
        rayhunter_time_last_unix: get_u("rayhunter_time_last_unix"),
        rayhunter_time_last_source: get("rayhunter_time_last_source"),
        privacy_mode: get("privacy_mode"),
        truncation_precision: get_i("truncation_precision") as i32,
        noise_radius_m: get_f("noise_radius_m"),
        push_jwt_enabled: if has_role_jwt_status {
            get_b("push_jwt_enabled")
        } else {
            legacy_jwt_enabled
        },
        pull_jwt_enabled: if has_role_jwt_status {
            get_b("pull_jwt_enabled")
        } else {
            legacy_jwt_enabled
        },
        push_jwt_pin_configured: if has_role_jwt_status {
            get_b("push_jwt_pin_configured")
        } else {
            legacy_jwt_pin_configured
        },
        pull_jwt_pin_configured: if has_role_jwt_status {
            get_b("pull_jwt_pin_configured")
        } else {
            legacy_jwt_pin_configured
        },
        push_jwt_secret_ready: if has_role_jwt_status {
            get_b("push_jwt_secret_ready")
        } else {
            legacy_jwt_secret_ready
        },
        pull_jwt_secret_ready: if has_role_jwt_status {
            get_b("pull_jwt_secret_ready")
        } else {
            legacy_jwt_secret_ready
        },
        gps_fix_valid: get_b("gps_fix_valid"),
        gps_lat: get_f("gps_lat"),
        gps_lon: get_f("gps_lon"),
        gps_sats: get_u("gps_sats"),
        gps_alt_valid: get_b("gps_alt_valid"),
        gps_alt_m: get_f("gps_alt_m"),
        gps_speed_valid: get_b("gps_speed_valid"),
        gps_speed_kmh: get_f("gps_speed_kmh"),
        gps_course_valid: get_b("gps_course_valid"),
        gps_course_deg: get_f("gps_course_deg"),
        gps_hdop_valid: get_b("gps_hdop_valid"),
        gps_hdop: get_f("gps_hdop"),
        gps_age_ms: get_u("gps_age_ms"),
        gps_shared_valid: get_b("gps_shared_valid"),
        gps_shared_lat: get_f("gps_shared_lat"),
        gps_shared_lon: get_f("gps_shared_lon"),
        last_push_ok: last_ok,
        last_push_http: get_i("last_push_http") as i32,
        last_push_lat: get_f("last_push_lat"),
        last_push_lon: get_f("last_push_lon"),
        last_push_age_s: get_i("last_push_age_s"),
        last_push_detail: get("last_push_detail"),
        dashboard_port: get_u("dashboard_port") as u16,
        raw_lines,
    })
}
