mod device;
mod flash;
mod jwt;
mod theme;
mod worker;

use std::env;
use std::process::ExitCode;
use std::time::{Duration, Instant};

use device::{DeviceLink, DeviceStatus, PortCandidate, WifiNetwork};
use eframe::egui::{
    self, Align, Color32, CornerRadius, FontId, Frame, Layout, Margin, RichText, Sense, Stroke,
    StrokeKind,
};
use flash::BoardTarget;
use worker::{DeviceCmd, DeviceEvent, DeviceWorker};

fn main() -> ExitCode {
    let mut args = env::args().skip(1);
    match args.next().as_deref() {
        Some("--self-test") => {
            let port = args.next().unwrap_or_else(|| {
                let ports = DeviceLink::discover_ports(true);
                DeviceLink::best_port(&ports)
            });
            match run_self_test(&port) {
                Ok(()) => {
                    println!("SELF_TEST_OK on {port}");
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!("SELF_TEST_FAIL: {e}");
                    ExitCode::FAILURE
                }
            }
        }
        Some("--flash") => {
            let port = args.next().unwrap_or_else(|| {
                let ports = DeviceLink::discover_ports(false);
                DeviceLink::best_port(&ports)
            });
            match run_cli_flash(&port) {
                Ok((chip, board)) => {
                    println!("FLASH_OK {board} on {chip} via {port}");
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!("FLASH_FAIL: {e}");
                    ExitCode::FAILURE
                }
            }
        }
        _ => {
            let options = eframe::NativeOptions {
                viewport: egui::ViewportBuilder::default()
                    .with_inner_size([1080.0, 760.0])
                    .with_min_inner_size([900.0, 640.0])
                    .with_title("GPS2REST Orbic"),
                ..Default::default()
            };
            match eframe::run_native(
                "GPS2REST Orbic",
                options,
                Box::new(|cc| {
                    theme::apply(&cc.egui_ctx);
                    Ok(Box::new(ConfigApp::new(cc.egui_ctx.clone())))
                }),
            ) {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => {
                    eprintln!("GUI error: {e}");
                    ExitCode::FAILURE
                }
            }
        }
    }
}

fn run_cli_flash(port: &str) -> Result<(String, String), String> {
    if port.is_empty() {
        return Err("No serial port found".into());
    }
    println!("Flashing bundled GPS2REST to {port}...");
    let ctx = egui::Context::default();
    let (tx, rx) = std::sync::mpsc::channel();
    let printer = std::thread::spawn(move || {
        while let Ok(evt) = rx.recv() {
            if let DeviceEvent::FlashProgress { message, .. } = evt {
                println!("  {message}");
            }
        }
    });
    let result = flash::flash_device(port, BoardTarget::Auto, &tx, &ctx);
    drop(tx);
    let _ = printer.join();
    result
}

fn run_self_test(port: &str) -> Result<(), String> {
    if port.is_empty() {
        return Err("No serial port found".into());
    }
    println!("Opening {port}...");
    let mut link = DeviceLink::open(port).map_err(|e| e.to_string())?;
    let st = link.query_status().map_err(|e| e.to_string())?;
    println!(
        "STATUS ok: ssid={} push={} pull={} gps_fix={} push_jwt={} pull_jwt={}",
        st.wifi_ssid,
        st.push,
        st.pull,
        st.gps_fix_valid,
        st.push_jwt_pin_configured,
        st.pull_jwt_pin_configured
    );
    let logs = link
        .apply_commands(&[
            "SET_FREQ 19".into(),
            "SET_PULL 1".into(),
            "SET_PUSH 1".into(),
        ])
        .map_err(|e| e.to_string())?;
    for l in &logs {
        println!("{l}");
    }
    let st2 = link.query_status().map_err(|e| e.to_string())?;
    if st2.frequency_s != 19 {
        return Err(format!("expected frequency_s=19 got {}", st2.frequency_s));
    }
    let _ = link.apply_commands(&["SET_FREQ 15".into()]);
    Ok(())
}

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Overview,
    Location,
    Network,
    Sharing,
    Privacy,
    Security,
    Flash,
}

struct ConfigApp {
    page: Page,
    ports: Vec<PortCandidate>,
    selected_port: String,
    show_all_ports: bool,
    worker: DeviceWorker,
    connected: bool,
    /// True while connect/save/reboot/find-device work is in flight.
    busy: bool,
    /// Last USB connect/status outcome for the connection card highlight.
    usb_state: theme::StatusKind,
    status: Option<DeviceStatus>,
    last_poll: Option<Instant>,
    banner: Option<(BannerKind, String, Option<String>)>,
    dirty: bool,

    wifi_ssid: String,
    wifi_pass: String,
    wifi_pass_dirty: bool,
    wifi_networks: Vec<WifiNetwork>,
    wifi_scanning: bool,
    ip_dhcp: bool,
    static_ip: String,
    static_gateway: String,
    static_netmask: String,
    static_dns: String,
    push: bool,
    pull: bool,
    gps_url: String,
    frequency_s: u32,
    rayhunter_time_sync: bool,
    rayhunter_time_url: String,
    rayhunter_time_cache_s: u32,
    rayhunter_time_margin_s: u32,
    /// Applied privacy settings (used by Save to device).
    privacy_mode: String,
    truncation: i32,
    noise_radius: f64,
    /// Draft selection on the Privacy page until Apply is pressed.
    privacy_mode_draft: String,
    truncation_draft: i32,
    noise_radius_draft: f64,
    push_jwt_enabled: bool,
    pull_jwt_enabled: bool,
    push_jwt_pin: String,
    pull_jwt_pin: String,

    flash_target: BoardTarget,
    flash_busy: bool,
    flash_fraction: Option<f32>,
    flash_log: Vec<String>,

    /// When a long save (PIN/JWT) started, for elapsed-time feedback.
    busy_since: Option<Instant>,
    apply_progress_detail: String,
    pending_security: Option<SecurityApply>,
}

#[derive(Clone, Copy)]
enum BannerKind {
    Info,
    Ok,
    Warn,
    Err,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum JwtRole {
    Push,
    Pull,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SecurityApply {
    Pin(JwtRole),
    ClearPin(JwtRole),
    JwtEnable(JwtRole),
}

impl ConfigApp {
    fn new(ctx: egui::Context) -> Self {
        // Fast non-blocking list first; probe for GPS2REST in the background worker.
        let ports = DeviceLink::discover_ports(false);
        let selected_port = DeviceLink::best_port(&ports);
        let worker = DeviceWorker::spawn(ctx);
        worker.send(DeviceCmd::Discover { probe: true });
        Self {
            page: Page::Overview,
            ports,
            selected_port,
            show_all_ports: false,
            worker,
            connected: false,
            busy: true,
            usb_state: theme::StatusKind::Neutral,
            status: None,
            last_poll: None,
            banner: Some((
                BannerKind::Info,
                "Looking for a GPS2REST USB device...".into(),
                Some("The window stays responsive while ports are checked in the background.".into()),
            )),
            dirty: false,
            wifi_ssid: String::new(),
            wifi_pass: String::new(),
            wifi_pass_dirty: false,
            wifi_networks: Vec::new(),
            wifi_scanning: false,
            ip_dhcp: true,
            static_ip: String::new(),
            static_gateway: String::new(),
            static_netmask: "255.255.255.0".into(),
            static_dns: String::new(),
            push: true,
            pull: true,
            gps_url: "http://192.168.1.1:8080/api/v2/gps".into(),
            frequency_s: 15,
            rayhunter_time_sync: true,
            rayhunter_time_url: String::new(),
            rayhunter_time_cache_s: 45,
            rayhunter_time_margin_s: 2,
            privacy_mode: "random_noise".into(),
            truncation: 3,
            noise_radius: 111.0,
            privacy_mode_draft: "random_noise".into(),
            truncation_draft: 3,
            noise_radius_draft: 111.0,
            push_jwt_enabled: true,
            pull_jwt_enabled: true,
            push_jwt_pin: String::new(),
            pull_jwt_pin: String::new(),
            flash_target: BoardTarget::Auto,
            flash_busy: false,
            flash_fraction: None,
            flash_log: Vec::new(),
            busy_since: None,
            apply_progress_detail: String::new(),
            pending_security: None,
        }
    }

    fn set_banner(&mut self, kind: BannerKind, msg: impl Into<String>) {
        self.banner = Some((kind, msg.into(), None));
    }

    fn set_banner_explained(&mut self, kind: BannerKind, summary: impl Into<String>, detail: &str) {
        let (msg, tip) = explain_failure(summary, detail);
        self.banner = Some((kind, msg, tip));
    }

    fn process_device_events(&mut self) {
        while let Some(evt) = self.worker.try_recv() {
            match evt {
                DeviceEvent::Ports(ports) => {
                    self.busy = false;
                    self.ports = ports;
                    let still = self.ports.iter().any(|p| p.path == self.selected_port);
                    if !still || self.selected_port.is_empty() {
                        let best = DeviceLink::best_port(&self.ports);
                        if !best.is_empty() {
                            self.selected_port = best;
                        }
                    }
                    if !self.connected {
                        self.usb_state = theme::StatusKind::Neutral;
                        self.banner = Some(discovery_banner(&self.ports, &self.selected_port));
                    }
                }
                DeviceEvent::Connected { path, status } => {
                    self.busy = false;
                    self.connected = true;
                    self.usb_state = theme::StatusKind::Ok;
                    self.selected_port = path.clone();
                    self.apply_status_to_form(&status);
                    self.status = Some(status);
                    self.last_poll = Some(Instant::now());
                    self.page = Page::Overview;
                    self.set_banner(
                        BannerKind::Ok,
                        format!("USB connected on {path}. Settings loaded from the device."),
                    );
                }
                DeviceEvent::ConnectFailed { path, error } => {
                    self.busy = false;
                    self.connected = false;
                    self.status = None;
                    self.usb_state = theme::StatusKind::Err;
                    self.set_banner_explained(
                        BannerKind::Err,
                        format!("Could not connect on {path}."),
                        &error,
                    );
                }
                DeviceEvent::Disconnected => {
                    // Flash closes the config session first; ignore so progress state stays intact.
                    if self.flash_busy {
                        self.connected = false;
                        self.status = None;
                        continue;
                    }
                    self.busy = false;
                    self.connected = false;
                    self.status = None;
                    self.usb_state = theme::StatusKind::Neutral;
                    self.set_banner(BannerKind::Info, "Disconnected from the device.");
                }
                DeviceEvent::Status { status, update_form } => {
                    self.usb_state = theme::StatusKind::Ok;
                    if update_form {
                        // Apply also emits Status before ApplyOk — keep busy until ApplyOk
                        // so PIN progress UI does not flicker off early.
                        if self.pending_security.is_none() {
                            self.busy = false;
                            self.busy_since = None;
                            self.set_banner(
                                BannerKind::Ok,
                                "Settings loaded from the device.",
                            );
                        }
                        self.apply_status_to_form(&status);
                    }
                    self.status = Some(status);
                    self.last_poll = Some(Instant::now());
                }
                DeviceEvent::StatusFailed { error, update_form } => {
                    self.usb_state = theme::StatusKind::Err;
                    if update_form {
                        self.busy = false;
                        self.connected = false;
                        self.status = None;
                        self.set_banner_explained(
                            BannerKind::Err,
                            "USB opened, but this is not a responding GPS2REST device.",
                            &error,
                        );
                    } else {
                        self.set_banner_explained(
                            BannerKind::Err,
                            "Lost contact with the device while checking status.",
                            &error,
                        );
                    }
                }
                DeviceEvent::ApplyProgress {
                    elapsed_secs,
                    detail,
                } => {
                    self.apply_progress_detail = detail.clone();
                    self.set_banner(
                        BannerKind::Info,
                        format!("Working: {detail} ({elapsed_secs}s elapsed)"),
                    );
                }
                DeviceEvent::ApplyOk { wifi_changed } => {
                    let security = self.pending_security.take();
                    self.busy = false;
                    self.busy_since = None;
                    self.apply_progress_detail.clear();
                    self.wifi_pass_dirty = false;
                    self.push_jwt_pin.clear();
                    self.pull_jwt_pin.clear();
                    self.dirty = false;
                    if wifi_changed {
                        self.set_banner(
                            BannerKind::Ok,
                            "Settings saved. Connecting to Wi-Fi now (WPA2 is supported). \
                             Watch Network / Overview for status - enter the password if it stays disconnected.",
                        );
                    } else if matches!(security, Some(SecurityApply::Pin(_))) {
                        self.set_banner(
                            BannerKind::Ok,
                            "JWT key installed on the device. PIN was not stored. No reboot needed.",
                        );
                    } else if security.is_some() {
                        self.set_banner(
                            BannerKind::Ok,
                            "Security setting saved. Takes effect immediately — no reboot needed.",
                        );
                    } else {
                        self.set_banner(BannerKind::Ok, "Settings saved successfully.");
                    }
                }
                DeviceEvent::ApplyFailed { error } => {
                    let security = self.pending_security.take();
                    self.busy = false;
                    self.busy_since = None;
                    self.apply_progress_detail.clear();
                    let summary = match security {
                        Some(SecurityApply::Pin(_)) => "Saving PIN failed.",
                        Some(SecurityApply::ClearPin(_)) => "Removing PIN failed.",
                        Some(SecurityApply::JwtEnable(_)) => "Updating signed-message setting failed.",
                        None => "Saving settings failed.",
                    };
                    self.set_banner_explained(BannerKind::Err, summary, &error);
                }
                DeviceEvent::WifiScanOk { networks, target } => {
                    self.wifi_scanning = false;
                    let n = networks.len();
                    let target = target.unwrap_or_default();
                    let found_target = !target.is_empty()
                        && networks
                            .iter()
                            .any(|net| net.ssid.eq_ignore_ascii_case(&target));
                    self.wifi_networks = networks;
                    if n == 0 {
                        self.set_banner_explained(
                            BannerKind::Warn,
                            if target.is_empty() {
                                "No 2.4 GHz Wi-Fi networks found.".into()
                            } else {
                                format!("\"{target}\" was not found on 2.4 GHz.")
                            },
                            "ESP32-C3 only sees 2.4 GHz. If RATM is 5 GHz-only in the router, enable a 2.4 GHz SSID (or band steering off / separate 2.4 name), move closer, then scan again.",
                        );
                    } else if !target.is_empty() && !found_target {
                        self.set_banner_explained(
                            BannerKind::Warn,
                            format!(
                                "Scan finished ({n} network(s)), but \"{target}\" was not among them."
                            ),
                            "Most common cause: the router is broadcasting that name on 5 GHz only. On the router, enable 2.4 GHz for RATM (or create a 2.4 GHz SSID) and scan again.",
                        );
                    } else {
                        self.set_banner(
                            BannerKind::Ok,
                            format!(
                                "Found {n} 2.4 GHz network(s). Select one, enter the password, then Save to device."
                            ),
                        );
                    }
                }
                DeviceEvent::WifiScanFailed { error } => {
                    self.wifi_scanning = false;
                    self.set_banner_explained(BannerKind::Err, "Wi-Fi scan failed.", &error);
                }
                DeviceEvent::RebootOk => {
                    self.busy = false;
                    self.connected = false;
                    self.status = None;
                    self.dirty = false;
                    self.usb_state = theme::StatusKind::Neutral;
                    self.set_banner(
                        BannerKind::Ok,
                        "Reboot started. Wait about 10 seconds, then click Find device and Connect again.",
                    );
                }
                DeviceEvent::RebootFailed { error } => {
                    self.busy = false;
                    self.set_banner_explained(BannerKind::Err, "Reboot command failed.", &error);
                }
                DeviceEvent::FlashProgress { message, fraction } => {
                    self.flash_busy = true;
                    self.busy = true;
                    self.flash_fraction = fraction;
                    self.flash_log.push(message.clone());
                    if self.flash_log.len() > 40 {
                        let n = self.flash_log.len() - 40;
                        self.flash_log.drain(0..n);
                    }
                    self.set_banner(BannerKind::Info, message);
                }
                DeviceEvent::FlashOk { chip, board } => {
                    self.flash_busy = false;
                    self.busy = false;
                    self.connected = false;
                    self.status = None;
                    self.usb_state = theme::StatusKind::Neutral;
                    self.flash_fraction = Some(1.0);
                    self.flash_log
                        .push(format!("Flash complete: {board} on {chip}"));
                    self.set_banner(
                        BannerKind::Ok,
                        format!(
                            "Flashed {board} ({chip}). Wait for first boot (JWT key derivation can take up to a minute), then Find device and Connect."
                        ),
                    );
                }
                DeviceEvent::FlashFailed { error } => {
                    self.flash_busy = false;
                    self.busy = false;
                    self.flash_fraction = None;
                    self.flash_log.push(format!("ERROR: {error}"));
                    self.set_banner_explained(BannerKind::Err, "Flashing failed.", &error);
                }
                DeviceEvent::Busy(msg) => {
                    self.set_banner(BannerKind::Info, msg);
                }
            }
        }
    }

    fn start_flash(&mut self) {
        if self.busy || self.wifi_scanning || self.flash_busy {
            return;
        }
        if self.selected_port.is_empty() {
            self.set_banner_explained(
                BannerKind::Err,
                "No USB port selected.",
                "Plug in the ESP32, click Find device, then pick the port.",
            );
            return;
        }
        // Config session cannot share the port with the flasher.
        // Mark flash busy first so a Disconnected event cannot clear progress state.
        self.flash_busy = true;
        self.busy = true;
        if self.connected {
            self.worker.send(DeviceCmd::Disconnect);
            self.connected = false;
            self.status = None;
        }
        self.flash_fraction = Some(0.0);
        self.flash_log.clear();
        self.flash_log.push(format!(
            "Flashing {} via {}...",
            self.flash_target.label(),
            self.selected_port
        ));
        self.set_banner(
            BannerKind::Info,
            "Flashing bundled GPS2REST firmware in the background...",
        );
        self.worker.send(DeviceCmd::Flash {
            port: self.selected_port.clone(),
            target: self.flash_target,
        });
    }

    fn refresh_ports(&mut self) {
        if self.busy || self.wifi_scanning || self.flash_busy {
            return;
        }
        let probe = !self.connected;
        self.busy = probe;
        if probe {
            self.set_banner(
                BannerKind::Info,
                "Finding GPS2REST USB device in the background...",
            );
        }
        self.worker.send(DeviceCmd::Discover { probe });
    }

    fn connect(&mut self) {
        if self.busy || self.wifi_scanning {
            return;
        }
        if self.selected_port.is_empty() {
            self.usb_state = theme::StatusKind::Err;
            self.set_banner_explained(BannerKind::Err, "No USB port selected.", "no port");
            return;
        }
        self.busy = true;
        self.status = None;
        self.set_banner(
            BannerKind::Info,
            format!(
                "Connecting to {} in the background...",
                self.selected_port
            ),
        );
        self.worker
            .send(DeviceCmd::Connect(self.selected_port.clone()));
    }

    fn disconnect(&mut self) {
        self.worker.send(DeviceCmd::Disconnect);
        self.connected = false;
        self.status = None;
        self.dirty = false;
        self.usb_state = theme::StatusKind::Neutral;
        self.set_banner(BannerKind::Info, "Disconnected from the device.");
    }

    fn apply_status_to_form(&mut self, st: &DeviceStatus) {
        self.wifi_ssid = st.wifi_ssid.clone();
        if !self.wifi_pass_dirty {
            self.wifi_pass.clear();
        }
        self.ip_dhcp = st.ip_mode != "static";
        self.static_ip = st.static_ip.clone();
        self.static_gateway = st.static_gateway.clone();
        self.static_netmask = if st.static_netmask.is_empty() {
            "255.255.255.0".into()
        } else {
            st.static_netmask.clone()
        };
        self.static_dns = st.static_dns.clone();
        self.push = st.push;
        self.pull = st.pull;
        self.gps_url = st.gps_url.clone();
        self.frequency_s = st.frequency_s.max(5);
        self.rayhunter_time_sync = st.rayhunter_time_sync;
        self.rayhunter_time_url = st.rayhunter_time_url.clone();
        self.rayhunter_time_cache_s = st.rayhunter_time_cache_s.clamp(5, 600);
        self.rayhunter_time_margin_s = st.rayhunter_time_margin_s.min(10);
        self.privacy_mode = st.privacy_mode.clone();
        self.truncation = st.truncation_precision.clamp(1, 6);
        self.noise_radius = st.noise_radius_m;
        self.privacy_mode_draft = self.privacy_mode.clone();
        self.truncation_draft = self.truncation;
        self.noise_radius_draft = self.noise_radius;
        self.push_jwt_enabled = st.push_jwt_enabled;
        self.pull_jwt_enabled = st.pull_jwt_enabled;
        self.push_jwt_pin.clear();
        self.pull_jwt_pin.clear();
        self.dirty = false;
    }

    fn poll_status(&mut self, update_form: bool) {
        if !self.connected || self.wifi_scanning {
            return;
        }
        if update_form {
            self.busy = true;
        }
        self.worker.send(DeviceCmd::Status { update_form });
    }

    fn build_commands(&self) -> Result<Vec<String>, String> {
        let mut cmds = Vec::new();
        cmds.push(format!("SET_WIFI_SSID {}", self.wifi_ssid.trim()));
        if self.wifi_pass_dirty {
            cmds.push(format!("SET_WIFI_PASS {}", self.wifi_pass));
        }
        if self.ip_dhcp {
            cmds.push("SET_IP_DHCP".into());
        } else {
            if self.static_ip.trim().is_empty()
                || self.static_gateway.trim().is_empty()
                || self.static_netmask.trim().is_empty()
            {
                return Err("For a fixed IP, fill in address, gateway, and subnet mask.".into());
            }
            let mut c = format!(
                "SET_IP_STATIC {} {} {}",
                self.static_ip.trim(),
                self.static_gateway.trim(),
                self.static_netmask.trim()
            );
            if !self.static_dns.trim().is_empty() {
                c.push(' ');
                c.push_str(self.static_dns.trim());
            }
            cmds.push(c);
        }
        cmds.push(format!("SET_PUSH {}", if self.push { 1 } else { 0 }));
        cmds.push(format!("SET_PULL {}", if self.pull { 1 } else { 0 }));
        cmds.push(format!("SET_GPS_URL {}", self.gps_url.trim()));
        cmds.push(format!("SET_FREQ {}", self.frequency_s.max(5)));
        cmds.push(format!(
            "RAYHUNTER_TIME_SYNC {}",
            if self.rayhunter_time_sync { 1 } else { 0 }
        ));
        let time_url = self.rayhunter_time_url.trim();
        if time_url.is_empty() {
            cmds.push("SET_RAYHUNTER_TIME_URL clear".into());
        } else {
            cmds.push(format!("SET_RAYHUNTER_TIME_URL {time_url}"));
        }
        cmds.push(format!(
            "SET_RAYHUNTER_TIME_CACHE {}",
            self.rayhunter_time_cache_s.clamp(5, 600)
        ));
        cmds.push(format!(
            "SET_RAYHUNTER_TIME_MARGIN {}",
            self.rayhunter_time_margin_s.min(10)
        ));
        cmds.push(format!("SET_PRIVACY_MODE {}", self.privacy_mode));
        cmds.push(format!("SET_TRUNCATION {}", self.truncation.clamp(1, 6)));
        cmds.push(format!("SET_NOISE_RADIUS {}", self.noise_radius));
        cmds.push(format!("JWT_PUSH_ENABLE {}", if self.push_jwt_enabled { 1 } else { 0 }));
        cmds.push(format!("JWT_PULL_ENABLE {}", if self.pull_jwt_enabled { 1 } else { 0 }));
        Ok(cmds)
    }

    fn apply_to_device(&mut self) {
        if self.busy || self.wifi_scanning {
            return;
        }
        let cmds = match self.build_commands() {
            Ok(c) => c,
            Err(e) => {
                self.set_banner_explained(BannerKind::Err, "Cannot save these settings yet.", &e);
                return;
            }
        };
        if !self.connected {
            self.set_banner_explained(BannerKind::Warn, "Nothing was saved.", "not connected");
            return;
        }
        self.busy = true;
        self.set_banner(BannerKind::Info, "Saving settings to the device...");
        self.worker.send(DeviceCmd::Apply(cmds));
    }

    fn build_security_commands(&self, mode: SecurityApply) -> Result<Vec<String>, String> {
        let mut cmds = Vec::new();
        match mode {
            SecurityApply::Pin(role) => {
                let pin = match role {
                    JwtRole::Push => &self.push_jwt_pin,
                    JwtRole::Pull => &self.pull_jwt_pin,
                };
                let secret = jwt::derive_secret_hex(pin)?;
                let prefix = match role {
                    JwtRole::Push => "SET_PUSH_JWT_SECRET",
                    JwtRole::Pull => "SET_PULL_JWT_SECRET",
                };
                // Host derives; push in short chunks (USB CDC is unreliable for 500+ char lines).
                cmds.push(format!("{prefix}_BEGIN"));
                for chunk in secret.as_bytes().chunks(128) {
                    let part = std::str::from_utf8(chunk).unwrap();
                    cmds.push(format!("{prefix}_APPEND {part}"));
                }
                cmds.push(format!("{prefix}_COMMIT"));
            }
            SecurityApply::ClearPin(role) => {
                cmds.push(
                    match role {
                        JwtRole::Push => "CLEAR_PUSH_JWT",
                        JwtRole::Pull => "CLEAR_PULL_JWT",
                    }
                    .into(),
                );
            }
            SecurityApply::JwtEnable(role) => {
                let (command, enabled) = match role {
                    JwtRole::Push => ("JWT_PUSH_ENABLE", self.push_jwt_enabled),
                    JwtRole::Pull => ("JWT_PULL_ENABLE", self.pull_jwt_enabled),
                };
                cmds.push(format!("{command} {}", if enabled { 1 } else { 0 }));
            }
        }
        Ok(cmds)
    }

    fn apply_security(&mut self, mode: SecurityApply) {
        if self.busy || self.wifi_scanning {
            return;
        }
        if !self.connected {
            self.set_banner_explained(
                BannerKind::Warn,
                "Connect over USB before changing security.",
                "not connected",
            );
            return;
        }
        let cmds = match self.build_security_commands(mode) {
            Ok(c) => c,
            Err(e) => {
                self.set_banner_explained(BannerKind::Err, "Cannot update security yet.", &e);
                return;
            }
        };
        self.busy = true;
        self.busy_since = Some(Instant::now());
        self.apply_progress_detail.clear();
        self.pending_security = Some(mode);
        let msg = match mode {
            SecurityApply::Pin(_) => {
                "Deriving JWT key on this computer, then sending only the key to the device..."
            }
            SecurityApply::ClearPin(_) => "Removing JWT credentials from the device...",
            SecurityApply::JwtEnable(_) => "Updating signed-message setting...",
        };
        self.set_banner(BannerKind::Info, msg);
        self.worker.send(DeviceCmd::Apply(cmds));
    }

    fn scan_wifi_networks(&mut self, specific_ssid: Option<String>) {
        if !self.connected {
            self.set_banner_explained(
                BannerKind::Warn,
                "Connect over USB before scanning for Wi-Fi.",
                "not connected",
            );
            return;
        }
        if self.wifi_scanning || self.busy {
            return;
        }
        let looking = specific_ssid
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string());
        self.wifi_scanning = true;
        self.set_banner(
            BannerKind::Info,
            if let Some(ssid) = looking.as_ref() {
                format!(
                    "Searching for \"{ssid}\" on 2.4 GHz in the background (UI stays responsive)..."
                )
            } else {
                "Scanning 2.4 GHz Wi-Fi in the background (ESP32-C3 cannot see 5 GHz)...".into()
            },
        );
        self.worker.send(DeviceCmd::WifiScan { ssid: looking });
    }

    fn reboot_device(&mut self) {
        if !self.connected {
            self.set_banner_explained(BannerKind::Warn, "Cannot reboot yet.", "not connected");
            return;
        }
        if self.busy || self.wifi_scanning {
            return;
        }
        self.busy = true;
        self.set_banner(BannerKind::Info, "Sending reboot command...");
        self.worker.send(DeviceCmd::Reboot);
    }
}

impl eframe::App for ConfigApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.process_device_events();

        // Quietly refresh device STATUS while connected (not firmware auto-update).
        if self.connected && !self.wifi_scanning && !self.busy {
            let due = self
                .last_poll
                .map(|t| t.elapsed() >= Duration::from_secs(3))
                .unwrap_or(true);
            if due {
                self.poll_status(false);
            }
        }

        // Left navigation
        egui::SidePanel::left("nav")
            .exact_width(220.0)
            .frame(Frame::new().fill(theme::PANEL).inner_margin(Margin::same(16)))
            .show(ctx, |ui| {
                ui.add_space(8.0);
                ui.label(
                    RichText::new("GPS2REST Orbic")
                        .size(22.0)
                        .color(theme::TEXT)
                        .strong(),
                );
                ui.label(RichText::new("Orbic / Rayhunter setup").size(13.0).color(theme::MUTED));
                ui.add_space(20.0);

                nav_item(ui, &mut self.page, Page::Overview, "Overview", "Health & connection");
                nav_item(ui, &mut self.page, Page::Location, "Location Status", "Live GPS reading");
                nav_item(ui, &mut self.page, Page::Network, "Network", "Wi-Fi and IP address");
                nav_item(ui, &mut self.page, Page::Sharing, "Sharing", "Push and pull location");
                nav_item(ui, &mut self.page, Page::Privacy, "Privacy", "How precise location is");
                nav_item(ui, &mut self.page, Page::Security, "Security", "JWT PIN and protection");
                nav_item(ui, &mut self.page, Page::Flash, "Flash Device", "Install GPS2REST firmware");

                ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
                    ui.set_max_width(ui.available_width());
                    ui.add_space(12.0);
                    let (kind, label) = if self.connected && self.usb_state == theme::StatusKind::Ok
                    {
                        (theme::StatusKind::Ok, "USB connected")
                    } else if self.usb_state == theme::StatusKind::Err {
                        (theme::StatusKind::Err, "USB failed")
                    } else {
                        (theme::StatusKind::Neutral, "No device")
                    };
                    ui.horizontal_wrapped(|ui| {
                        status_marker(ui, kind);
                        ui.add(
                            egui::Label::new(
                                RichText::new(label)
                                    .color(kind.color())
                                    .strong()
                                    .size(14.0),
                            )
                            .wrap(),
                        );
                    });
                });
            });

        // Bottom actions
        egui::TopBottomPanel::bottom("actions")
            .frame(
                Frame::new()
                    .fill(theme::PANEL)
                    .stroke(Stroke::new(1.0, theme::BORDER))
                    .inner_margin(Margin::symmetric(24, 14)),
            )
            .show(ctx, |ui| {
                ui.set_max_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    // Keep actions visibly readable before connection. Their handlers
                    // explain why they cannot run instead of rendering gray text.
                    let can = !self.busy && !self.wifi_scanning;
                    let save = ui.add_enabled(
                        can,
                        egui::Button::new(
                            RichText::new("Save to device")
                                .strong()
                                .color(theme::ON_ACCENT),
                        )
                        .fill(theme::ACCENT)
                        .min_size(egui::vec2(140.0, 36.0)),
                    );
                    if save.clicked() {
                        self.apply_to_device();
                    }
                    let reboot = ui.add_enabled(
                        can,
                        egui::Button::new("Reboot device").min_size(egui::vec2(120.0, 36.0)),
                    );
                    if reboot.clicked() {
                        self.reboot_device();
                    }
                    if self.dirty {
                        status_marker(ui, theme::StatusKind::Warn);
                        ui.label(
                            RichText::new("Unsaved changes")
                                .color(theme::WARN)
                                .size(14.0),
                        );
                    } else if can {
                        ui.label(RichText::new("All changes saved").color(theme::MUTED).size(14.0));
                    }
                });
            });

        egui::CentralPanel::default()
            .frame(Frame::new().fill(theme::BG).inner_margin(Margin::symmetric(20, 16)))
            .show(ctx, |ui| {
                // Lock to the panel width so children cannot expand the scroll area sideways.
                let content_w = ui.available_width().max(1.0);
                ui.set_max_width(content_w);
                if let Some((kind, msg, tip)) = self.banner.clone() {
                    banner(ui, kind, &msg, tip.as_deref());
                    ui.add_space(12.0);
                }

                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.set_max_width(content_w);
                        ui.set_width(content_w);
                        match self.page {
                            Page::Overview => self.ui_overview(ui),
                            Page::Location => self.ui_location(ui),
                            Page::Network => self.ui_network(ui),
                            Page::Sharing => self.ui_sharing(ui),
                            Page::Privacy => self.ui_privacy(ui),
                            Page::Security => self.ui_security(ui),
                            Page::Flash => self.ui_flash(ui),
                        }
                    });
            });

        ctx.request_repaint_after(Duration::from_millis(250));
    }
}

impl ConfigApp {
    fn ui_overview(&mut self, ui: &mut egui::Ui) {
        page_title(
            ui,
            "Overview",
            "Connect over USB and confirm the device is healthy before changing settings.",
        );

        let usb_kind = if self.connected && self.usb_state != theme::StatusKind::Err {
            theme::StatusKind::Ok
        } else {
            self.usb_state
        };
        status_card(ui, usb_kind, |ui| {
            ui.horizontal_wrapped(|ui| {
                status_marker(ui, usb_kind);
                ui.add(
                    egui::Label::new(
                        RichText::new(match usb_kind {
                            theme::StatusKind::Ok => "USB connection - Success",
                            theme::StatusKind::Err => "USB connection - Failed",
                            theme::StatusKind::Warn => "USB connection - Attention",
                            theme::StatusKind::Neutral => "USB connection",
                        })
                        .strong()
                        .size(16.0)
                        .color(usb_kind.color()),
                    )
                    .wrap(),
                );
            });
            ui.add_space(6.0);
            ui.add(
                egui::Label::new(
                    RichText::new(match usb_kind {
                        theme::StatusKind::Ok => {
                            "Device is connected over USB and answering GPS2REST commands."
                        }
                        theme::StatusKind::Err => {
                            "Connection failed. Read the red message above, then try Find device and Connect."
                        }
                        _ => "Use the USB-C cable. The device should appear as a serial port.",
                    })
                    .color(theme::MUTED)
                    .size(13.0),
                )
                .wrap(),
            );
            ui.add_space(14.0);

            let combo_w = ui.available_width().clamp(160.0, 480.0);
            ui.horizontal_wrapped(|ui| {
                let find_label = if self.connected {
                    "Refresh list"
                } else {
                    "Find device"
                };
                ui.add_enabled_ui(!self.busy && !self.wifi_scanning, |ui| {
                    if ui.button(find_label).clicked() {
                        self.refresh_ports();
                    }
                });
                let selected_label = self
                    .ports
                    .iter()
                    .find(|p| p.path == self.selected_port)
                    .map(|p| p.display())
                    .unwrap_or_else(|| {
                        if self.selected_port.is_empty() {
                            "No suitable USB port found".into()
                        } else {
                            self.selected_port.clone()
                        }
                    });
                let selected_label = ellipsize(&selected_label, 56);
                egui::ComboBox::from_id_salt("port")
                    .width(combo_w.min(ui.available_width().max(120.0)))
                    .selected_text(selected_label)
                    .show_ui(ui, |ui| {
                        let ports = self.ports.clone();
                        let primary: Vec<_> = ports
                            .iter()
                            .filter(|p| p.likely_gps2rest || p.probed_ok == Some(true) || p.score >= 100)
                            .cloned()
                            .collect();
                        let show = if self.show_all_ports || primary.is_empty() {
                            ports
                        } else {
                            primary
                        };
                        for p in show {
                            let text = ellipsize(&p.display(), 64);
                            ui.selectable_value(&mut self.selected_port, p.path.clone(), text);
                        }
                    });
                if !self.connected {
                    let b = ui.add_enabled(
                        !self.busy && !self.wifi_scanning && !self.selected_port.is_empty(),
                        egui::Button::new(
                            RichText::new(if self.busy {
                                "Connecting..."
                            } else {
                                "Connect"
                            })
                            .strong()
                            .color(theme::ON_ACCENT),
                        )
                        .fill(theme::ACCENT)
                        .min_size(egui::vec2(110.0, 32.0)),
                    );
                    if b.clicked() {
                        self.connect();
                    }
                } else {
                    if ui
                        .add_enabled(!self.busy && !self.wifi_scanning, egui::Button::new("Disconnect"))
                        .clicked()
                    {
                        self.disconnect();
                    }
                    if ui
                        .add_enabled(
                            !self.busy && !self.wifi_scanning,
                            egui::Button::new("Reload from device"),
                        )
                        .clicked()
                    {
                        self.poll_status(true);
                    }
                }
            });
            ui.add_space(8.0);
            high_contrast_checkbox(ui, &mut self.show_all_ports, "Show all serial ports");
            ui.add(
                egui::Label::new(
                    RichText::new(
                        "Likely GPS2REST ports are listed first (USB / Espressif). \
                         Bluetooth and headphone adapters are hidden unless you show all ports.",
                    )
                    .color(theme::MUTED)
                    .size(13.0),
                )
                .wrap(),
            );
        });

        ui.add_space(16.0);
        page_title(ui, "Device health", "Updated automatically while connected.");

        if let Some(st) = self.status.clone() {
            let wifi_kind = if st.wifi_connected {
                theme::StatusKind::Ok
            } else {
                theme::StatusKind::Err
            };
            let gps_kind = if st.gps_fix_valid {
                theme::StatusKind::Ok
            } else {
                theme::StatusKind::Warn
            };
            let (push_title, push_detail, push_kind) = match st.last_push_ok {
                None => (
                    "No send yet",
                    if st.push {
                        "Waiting for the first push. Confirm Wi-Fi is up and the Host URL is correct.".to_string()
                    } else {
                        "Push is off in Sharing, so the device will not send location.".to_string()
                    },
                    theme::StatusKind::Neutral,
                ),
                Some(true) => (
                    "Last send succeeded",
                    format!(
                        "HTTP {} - {:.5}, {:.5} - {}s ago",
                        st.last_push_http, st.last_push_lat, st.last_push_lon, st.last_push_age_s
                    ),
                    theme::StatusKind::Ok,
                ),
                Some(false) => (
                    "Last send failed",
                    explain_http_push(
                        st.last_push_http,
                        st.last_push_age_s,
                        &st.last_push_detail,
                    ),
                    theme::StatusKind::Err,
                ),
            };
            let sec = if !st.push_jwt_enabled {
                (
                    "JWT off",
                    "Coordinates are sent unsigned. Turn this on in Security for normal use.".into(),
                    theme::StatusKind::Warn,
                )
            } else if st.push_jwt_secret_ready {
                (
                    "JWT ready",
                    "PIN is configured; location messages can be signed.".into(),
                    theme::StatusKind::Ok,
                )
            } else {
                (
                    "JWT needs PIN",
                    "Open Security, enter the same 8-digit PIN as Rayhunter, then press Save PIN to device.".into(),
                    theme::StatusKind::Err,
                )
            };

            let tiles = [
                HealthTile {
                    label: "Wi-Fi",
                    title: if st.wifi_connected {
                        "Connected"
                    } else {
                        "Not connected"
                    },
                    detail: if st.wifi_connected {
                        format!("IP address {}", st.wifi_ip)
                    } else {
                        wifi_fail_hint(&st)
                    },
                    kind: wifi_kind,
                },
                HealthTile {
                    label: "GPS",
                    title: if st.gps_fix_valid {
                        "Location lock"
                    } else {
                        "Searching for satellites"
                    },
                    detail: if st.gps_fix_valid {
                        format!("{:.5}, {:.5}", st.gps_lat, st.gps_lon)
                    } else {
                        "No fix yet. Place the antenna near a window with a clear sky view.".into()
                    },
                    kind: gps_kind,
                },
                HealthTile {
                    label: "Location push",
                    title: push_title,
                    detail: push_detail,
                    kind: push_kind,
                },
                HealthTile {
                    label: "Security",
                    title: sec.0,
                    detail: sec.1,
                    kind: sec.2,
                },
            ];
            health_tile_grid(ui, &tiles);

            if st.wifi_connected && st.dashboard_port > 0 {
                ui.add_space(14.0);
                card(ui, |ui| {
                    ui.label(RichText::new("On-device activity page").strong());
                    ui.add(
                        egui::Label::new(
                            RichText::new(format!(
                                "http://{}:{}/",
                                st.wifi_ip, st.dashboard_port
                            ))
                            .color(theme::ACCENT)
                            .monospace(),
                        )
                        .wrap(),
                    );
                    ui.add(
                        egui::Label::new(
                            RichText::new(
                                "Optional browser view of recent sends on your local network.",
                            )
                            .color(theme::MUTED)
                            .size(13.0),
                        )
                        .wrap(),
                    );
                });
            }
        } else {
            card(ui, |ui| {
                ui.add(
                    egui::Label::new(
                        RichText::new(
                            "Connect a device to see Wi-Fi, GPS, and send health here.",
                        )
                        .color(theme::MUTED),
                    )
                    .wrap(),
                );
            });
        }
    }

    fn ui_location(&mut self, ui: &mut egui::Ui) {
        page_title(
            ui,
            "Location Status",
            "Live GPS data collected by the device. Updates automatically while connected.",
        );

        let Some(st) = self.status.clone() else {
            let kind = if self.connected {
                theme::StatusKind::Warn
            } else {
                theme::StatusKind::Neutral
            };
            status_card(ui, kind, |ui| {
                ui.add(
                    egui::Label::new(
                        RichText::new(if self.connected {
                            "Connected, but no GPS status has been received yet. Wait a moment or click Reload from device on Overview."
                        } else {
                            "Connect the device over USB on Overview to see live GPS readings here."
                        })
                        .color(theme::TEXT)
                        .size(15.0),
                    )
                    .wrap(),
                );
            });
            return;
        };

        let fix_kind = if st.gps_fix_valid {
            theme::StatusKind::Ok
        } else {
            theme::StatusKind::Warn
        };
        status_card(ui, fix_kind, |ui| {
            ui.horizontal_wrapped(|ui| {
                status_marker(ui, fix_kind);
                ui.add(
                    egui::Label::new(
                        RichText::new(if st.gps_fix_valid {
                            "GPS fix - Success"
                        } else {
                            "GPS fix - Searching"
                        })
                        .strong()
                        .size(18.0)
                        .color(fix_kind.color()),
                    )
                    .wrap(),
                );
            });
            ui.add_space(8.0);
            if st.gps_fix_valid {
                ui.add(
                    egui::Label::new(
                        RichText::new(format!("{:.6}, {:.6}", st.gps_lat, st.gps_lon))
                            .strong()
                            .size(28.0)
                            .color(theme::TEXT)
                            .monospace(),
                    )
                    .wrap(),
                );
                ui.add_space(4.0);
                hint_label(ui, "Raw coordinates from the GPS receiver (before privacy filtering).");
                if st.gps_age_ms > 0 && st.gps_age_ms < 3_600_000 {
                    ui.add_space(6.0);
                    hint_label(
                        ui,
                        &format!(
                            "Reading age: {:.1}s",
                            st.gps_age_ms as f64 / 1000.0
                        ),
                    );
                }
            } else {
                ui.add(
                    egui::Label::new(
                        RichText::new(
                            "No satellite lock yet. Place the antenna near a window with a clear sky view.",
                        )
                        .size(15.0)
                        .color(theme::TEXT),
                    )
                    .wrap(),
                );
            }
        });

        ui.add_space(14.0);
        card(ui, |ui| {
            ui.label(RichText::new("Receiver details").strong().size(16.0));
            ui.add_space(10.0);
            location_kv(ui, "Satellites", &format!("{}", st.gps_sats));
            location_kv(
                ui,
                "Altitude",
                if st.gps_alt_valid {
                    format!("{:.1} m", st.gps_alt_m)
                } else {
                    "Not available yet".into()
                },
            );
            location_kv(
                ui,
                "Speed",
                if st.gps_speed_valid {
                    format!("{:.2} km/h", st.gps_speed_kmh)
                } else {
                    "Not available yet".into()
                },
            );
            location_kv(
                ui,
                "Course",
                if st.gps_course_valid {
                    format!("{:.1} deg", st.gps_course_deg)
                } else {
                    "Not available yet".into()
                },
            );
            location_kv(
                ui,
                "HDOP (accuracy)",
                if st.gps_hdop_valid {
                    format!("{:.2} (lower is better)", st.gps_hdop)
                } else {
                    "Not available yet".into()
                },
            );
        });

        ui.add_space(14.0);
        let shared_kind = if st.gps_shared_valid {
            theme::StatusKind::Ok
        } else {
            theme::StatusKind::Neutral
        };
        status_card(ui, shared_kind, |ui| {
            ui.label(RichText::new("Shared location (after privacy)").strong().size(16.0));
            ui.add_space(6.0);
            hint_label(
                ui,
                &format!(
                    "Privacy mode: {}{}",
                    privacy_mode_label(&st.privacy_mode),
                    if st.privacy_mode == "truncate" {
                        format!(" ({} decimal places)", st.truncation_precision)
                    } else if st.privacy_mode == "random_noise" {
                        format!(" (~{:.0} m noise)", st.noise_radius_m)
                    } else {
                        String::new()
                    }
                ),
            );
            ui.add_space(8.0);
            if st.gps_shared_valid {
                ui.add(
                    egui::Label::new(
                        RichText::new(format!(
                            "{:.6}, {:.6}",
                            st.gps_shared_lat, st.gps_shared_lon
                        ))
                        .strong()
                        .size(22.0)
                        .monospace()
                        .color(theme::TEXT),
                    )
                    .wrap(),
                );
                hint_label(
                    ui,
                    "This is what the device sends when push/pull shares a location.",
                );
            } else {
                hint_label(ui, "Shared coordinates appear once a GPS fix is available.");
            }
        });

        ui.add_space(14.0);
        card(ui, |ui| {
            ui.label(RichText::new("Last location send").strong().size(16.0));
            ui.add_space(8.0);
            match st.last_push_ok {
                None => hint_label(ui, "No push has been sent yet."),
                Some(true) => {
                    location_kv(
                        ui,
                        "Result",
                        format!("Success (HTTP {})", st.last_push_http),
                    );
                    location_kv(
                        ui,
                        "Coordinates sent",
                        format!("{:.6}, {:.6}", st.last_push_lat, st.last_push_lon),
                    );
                    location_kv(ui, "When", format!("{}s ago", st.last_push_age_s));
                }
                Some(false) => {
                    location_kv(ui, "Result", format!("Failed (HTTP {})", st.last_push_http));
                    ui.add_space(4.0);
                    hint_label(
                        ui,
                        &explain_http_push(
                            st.last_push_http,
                            st.last_push_age_s,
                            &st.last_push_detail,
                        ),
                    );
                }
            }
        });
    }

    fn ui_network(&mut self, ui: &mut egui::Ui) {
        page_title(
            ui,
            "Network",
            "Scan for nearby 2.4 GHz Wi-Fi, pick your network, enter the password, then Save to device.",
        );

        status_card(ui, theme::StatusKind::Warn, |ui| {
            ui.horizontal_wrapped(|ui| {
                status_marker(ui, theme::StatusKind::Warn);
                ui.add(
                    egui::Label::new(
                        RichText::new("Important: this board only sees 2.4 GHz Wi-Fi")
                            .strong()
                            .size(15.0)
                            .color(theme::WARN),
                    )
                    .wrap(),
                );
            });
            ui.add_space(6.0);
            hint_label(
                ui,
                "The ESP32-C3 cannot detect 5 GHz networks. If RATM only appears as 5 GHz on your phone/laptop, \
                 open the router settings and enable 2.4 GHz for that SSID (or add a separate 2.4 GHz name), then scan again. WPA2 on 2.4 GHz is fine.",
            );
        });
        ui.add_space(14.0);

        if let Some(st) = self.status.clone() {
            let kind = if st.wifi_connected {
                theme::StatusKind::Ok
            } else {
                theme::StatusKind::Err
            };
            status_card(ui, kind, |ui| {
                ui.horizontal_wrapped(|ui| {
                    status_marker(ui, kind);
                    ui.add(
                        egui::Label::new(
                            RichText::new(if st.wifi_connected {
                                "Wi-Fi - Connected"
                            } else {
                                "Wi-Fi - Not connected"
                            })
                            .strong()
                            .size(16.0)
                            .color(kind.color()),
                        )
                        .wrap(),
                    );
                });
                ui.add_space(6.0);
                if st.wifi_connected {
                    location_kv(ui, "IP address", &st.wifi_ip);
                    location_kv(ui, "Network", &st.wifi_ssid);
                } else {
                    hint_label(ui, &wifi_fail_hint(&st));
                }
            });
            ui.add_space(14.0);
        }

        card(ui, |ui| {
            ui.label(RichText::new("Find a network (2.4 GHz)").strong().size(16.0));
            ui.add_space(6.0);
            hint_label(
                ui,
                "Scans from the ESP32 antenna, not your computer. WPA/WPA2 on 2.4 GHz works. \
                 Enterprise/login portals are not supported.",
            );
            ui.add_space(10.0);
            ui.horizontal_wrapped(|ui| {
                let can = !self.wifi_scanning;
                let scan = ui.add_enabled(
                    can,
                    egui::Button::new(
                        RichText::new(if self.wifi_scanning {
                            "Scanning..."
                        } else {
                            "Scan for Wi-Fi networks"
                        })
                        .strong()
                        .color(if can {
                            theme::ON_ACCENT
                        } else {
                            theme::MUTED
                        }),
                    )
                    .fill(if can {
                        theme::ACCENT
                    } else {
                        theme::PANEL_ALT
                    })
                    .min_size(egui::vec2(200.0, 36.0)),
                );
                if scan.clicked() {
                    self.scan_wifi_networks(None);
                }
                let look = ui.add_enabled(
                    can && !self.wifi_ssid.trim().is_empty(),
                    egui::Button::new("Look for typed SSID").min_size(egui::vec2(160.0, 36.0)),
                );
                if look.clicked() {
                    let ssid = self.wifi_ssid.clone();
                    self.scan_wifi_networks(Some(ssid));
                }
            });
            hint_label(
                ui,
                "Tip: type RATM in Network name below, then click Look for typed SSID to search for that exact 2.4 GHz name (including hidden).",
            );

            if !self.wifi_networks.is_empty() {
                ui.add_space(12.0);
                field_label(ui, "Available 2.4 GHz networks (tap to select)");
                egui::ScrollArea::vertical()
                    .max_height(240.0)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        ui.set_max_width(ui.available_width());
                        let networks = self.wifi_networks.clone();
                        for net in networks {
                            let selected = self.wifi_ssid == net.ssid;
                            let bars = wifi_signal_label(net.rssi);
                            let lock = if net.secure { "locked" } else { "open" };
                            let ch = if net.channel > 0 {
                                format!("ch {}", net.channel)
                            } else {
                                "ch ?".into()
                            };
                            let title =
                                format!("{}  ({bars}, {}, {}, {ch})", net.ssid, lock, net.auth);
                            let blurb = format!("Signal {} dBm · 2.4 GHz", net.rssi);
                            let accent = if selected {
                                theme::ACCENT
                            } else if net.secure {
                                theme::TEXT
                            } else {
                                theme::WARN
                            };
                            let fill = if selected {
                                theme::ACCENT_SOFT
                            } else {
                                theme::PANEL_ALT
                            };
                            if colored_choice_row(ui, selected, &title, &blurb, accent, fill, 48.0)
                                .clicked()
                            {
                                self.wifi_ssid = net.ssid;
                                self.dirty = true;
                            }
                            ui.add_space(6.0);
                        }
                    });
            }
        });

        ui.add_space(14.0);
        card(ui, |ui| {
            ui.label(RichText::new("Wi-Fi credentials").strong().size(16.0));
            ui.add_space(10.0);
            field_label(ui, "Network name (SSID)");
            if text_field(ui, &mut self.wifi_ssid, "Select from the list or type the name").changed()
            {
                self.dirty = true;
            }
            ui.add_space(10.0);
            field_label(ui, "Password");
            if password_field(
                ui,
                &mut self.wifi_pass,
                "Enter the Wi-Fi password",
                None,
                "wifi_pass",
            )
            .changed()
            {
                self.wifi_pass_dirty = true;
                self.dirty = true;
            }
            hint_label(
                ui,
                "Required for WPA/WPA2 networks. Leave blank only if you want to keep the password already stored on the device.",
            );
        });

        ui.add_space(14.0);
        card(ui, |ui| {
            ui.label(RichText::new("IP address").strong().size(16.0));
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                if ui
                    .selectable_label(self.ip_dhcp, "Automatic (recommended)")
                    .clicked()
                {
                    self.ip_dhcp = true;
                    self.dirty = true;
                }
                if ui.selectable_label(!self.ip_dhcp, "Fixed address").clicked() {
                    self.ip_dhcp = false;
                    self.dirty = true;
                }
            });
            if !self.ip_dhcp {
                ui.add_space(12.0);
                field_label(ui, "IP address");
                if text_field(ui, &mut self.static_ip, "e.g. 192.168.1.50").changed() {
                    self.dirty = true;
                }
                field_label(ui, "Gateway");
                if text_field(ui, &mut self.static_gateway, "e.g. 192.168.1.1").changed() {
                    self.dirty = true;
                }
                field_label(ui, "Subnet mask");
                if text_field(ui, &mut self.static_netmask, "e.g. 255.255.255.0").changed() {
                    self.dirty = true;
                }
                field_label(ui, "DNS (optional)");
                if text_field(ui, &mut self.static_dns, "e.g. 1.1.1.1").changed() {
                    self.dirty = true;
                }
            }
        });
    }

    fn ui_sharing(&mut self, ui: &mut egui::Ui) {
        page_title(
            ui,
            "Sharing",
            "Push sends location to Rayhunter (same wire format as GPS2REST-Android). \
             Pull is a separate local API on this device.",
        );

        card(ui, |ui| {
            ui.label(RichText::new("Modes").strong().size(16.0));
            ui.add_space(8.0);
            if high_contrast_checkbox(
                ui,
                &mut self.push,
                "Push location to Rayhunter / host (GPS2REST-Android compatible)",
            )
            .changed()
            {
                self.dirty = true;
            }
            hint_label(
                ui,
                "With JWT on: POST Host URL with Authorization Bearer token. \
                 Lat/lon are inside the JWT claims — there is no JSON body (same as Android).",
            );
            ui.add_space(8.0);
            if high_contrast_checkbox(
                ui,
                &mut self.pull,
                "Answer location requests on this device (pull / local API)",
            )
            .changed()
            {
                self.dirty = true;
            }
            hint_label(
                ui,
                "Pull is optional. Rayhunter ingest uses push only.",
            );
        });

        ui.add_space(14.0);
        card(ui, |ui| {
            ui.label(RichText::new("Pull API — share this ESP32 location").strong().size(16.0));
            ui.add_space(6.0);
            let mut pull_url = self
                .status
                .as_ref()
                .filter(|st| st.wifi_connected && !st.wifi_ip.is_empty())
                .map(|st| format!("http://{}:8765/location", st.wifi_ip))
                .unwrap_or_else(|| "http://<ESP32 Wi-Fi address>:8765/location".into());
            field_label(ui, "Pull URL for another device");
            ui.add(
                egui::TextEdit::singleline(&mut pull_url)
                    .desired_width(ui.available_width())
                    .interactive(false)
                    .font(egui::TextStyle::Monospace)
                    .background_color(theme::INPUT_BG),
            );
            hint_label(
                ui,
                "The client requests this URL. It receives the latest cached GPS fix; it does not wait for a new UART message.",
            );
            ui.add_space(10.0);
            if high_contrast_checkbox(
                ui,
                &mut self.pull_jwt_enabled,
                "Require a pull JWT PIN for this local API",
            )
            .changed()
            {
                self.dirty = true;
            }
            let can = !self.busy && !self.wifi_scanning;
            if ui
                .add_enabled(
                    can,
                    egui::Button::new("Apply pull JWT mode").min_size(egui::vec2(190.0, 32.0)),
                )
                .clicked()
            {
                self.apply_security(SecurityApply::JwtEnable(JwtRole::Pull));
            }
            ui.add_space(8.0);
            field_label(ui, "8-digit pull JWT PIN");
            if password_field(
                ui,
                &mut self.pull_jwt_pin,
                "e.g. 87654321",
                Some(8),
                "sharing_pull_jwt_pin",
            )
            .changed()
            {
                self.dirty = true;
            }
            let pull_pin_ok = self.pull_jwt_pin.len() == 8
                && self.pull_jwt_pin.chars().all(|c| c.is_ascii_digit());
            if ui
                .add_enabled(
                    can && pull_pin_ok,
                    egui::Button::new("Save pull JWT PIN")
                        .fill(theme::ACCENT)
                        .min_size(egui::vec2(170.0, 34.0)),
                )
                .clicked()
            {
                self.pull_jwt_enabled = true;
                self.apply_security(SecurityApply::Pin(JwtRole::Pull));
            }
            if !pull_pin_ok && !self.pull_jwt_pin.is_empty() {
                hint_label(ui, "The pull PIN must be exactly 8 digits.");
            }
        });

        ui.add_space(14.0);
        card(ui, |ui| {
            ui.label(RichText::new("Push destination").strong().size(16.0));
            ui.add_space(8.0);
            field_label(ui, "Host URL (Rayhunter JWT endpoint)");
            if text_field(
                ui,
                &mut self.gps_url,
                "http://192.168.1.1:8080/api/v2/gps",
            )
            .changed()
            {
                self.dirty = true;
            }
            hint_label(
                ui,
                "Use http://192.168.1.1:8080/api/v2/gps for Orbic Rayhunter. \
                 On Rayhunter, set gps_mode = 2 (API endpoint) and enable [gps_jwt] with the same PIN.",
            );
            ui.add_space(10.0);
            if high_contrast_checkbox(
                ui,
                &mut self.push_jwt_enabled,
                "Require a push JWT PIN for the remote destination",
            )
            .changed()
            {
                self.dirty = true;
            }
            let can = !self.busy && !self.wifi_scanning;
            if ui
                .add_enabled(
                    can,
                    egui::Button::new("Apply push JWT mode").min_size(egui::vec2(190.0, 32.0)),
                )
                .clicked()
            {
                self.apply_security(SecurityApply::JwtEnable(JwtRole::Push));
            }
            field_label(ui, "8-digit push JWT PIN (must match remote receiver)");
            if password_field(
                ui,
                &mut self.push_jwt_pin,
                "e.g. 12345678",
                Some(8),
                "sharing_push_jwt_pin",
            )
            .changed()
            {
                self.dirty = true;
            }
            let push_pin_ok = self.push_jwt_pin.len() == 8
                && self.push_jwt_pin.chars().all(|c| c.is_ascii_digit());
            if ui
                .add_enabled(
                    can && push_pin_ok,
                    egui::Button::new("Save push JWT PIN")
                        .fill(theme::ACCENT)
                        .min_size(egui::vec2(170.0, 34.0)),
                )
                .clicked()
            {
                self.push_jwt_enabled = true;
                self.apply_security(SecurityApply::Pin(JwtRole::Push));
            }
            if !push_pin_ok && !self.push_jwt_pin.is_empty() {
                hint_label(ui, "The push PIN must be exactly 8 digits.");
            }
            ui.add_space(12.0);
            field_label(ui, "Push send interval");
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add(
                        egui::DragValue::new(&mut self.frequency_s)
                            .range(5..=3600)
                            .prefix("Every ")
                            .suffix(" seconds"),
                    )
                    .changed()
                {
                    self.dirty = true;
                }
                ui.label(RichText::new("Type a number or use the arrows.").color(theme::MUTED));
            });

            ui.add_space(16.0);
            ui.label(RichText::new("Rayhunter time sync").strong().size(15.0));
            hint_label(
                ui,
                "Orbic clocks drift after reboot. GPS2REST-Orbic signs push JWTs using \
                 Rayhunter GET /api/time (outbound only — does not set Orbic system time).",
            );
            ui.add_space(6.0);
            if high_contrast_checkbox(
                ui,
                &mut self.rayhunter_time_sync,
                "Sign push JWTs with Rayhunter /api/time",
            )
            .changed()
            {
                self.dirty = true;
            }
            field_label(ui, "Time API URL (optional — leave blank to derive from Host URL)");
            if text_field(
                ui,
                &mut self.rayhunter_time_url,
                "http://192.168.1.1:8080/api/time",
            )
            .changed()
            {
                self.dirty = true;
            }
            if let Some(st) = &self.status {
                if !st.rayhunter_time_url_effective.is_empty() {
                    hint_label(
                        ui,
                        &format!("Effective time URL: {}", st.rayhunter_time_url_effective),
                    );
                }
                let status_line = if st.rayhunter_time_last_ok {
                    format!(
                        "Last time fetch OK (source={}, unix={})",
                        st.rayhunter_time_last_source, st.rayhunter_time_last_unix
                    )
                } else if st.rayhunter_time_last_source == "disabled" {
                    "Time sync disabled on device.".into()
                } else {
                    format!(
                        "Last time fetch: {} (will retry on next push)",
                        if st.rayhunter_time_last_source.is_empty() {
                            "none yet"
                        } else {
                            &st.rayhunter_time_last_source
                        }
                    )
                };
                hint_label(ui, &status_line);
            }
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                ui.label("Cache TTL");
                if ui
                    .add(
                        egui::DragValue::new(&mut self.rayhunter_time_cache_s)
                            .range(5..=600)
                            .suffix(" s"),
                    )
                    .changed()
                {
                    self.dirty = true;
                }
                ui.add_space(12.0);
                ui.label("Latency margin");
                if ui
                    .add(
                        egui::DragValue::new(&mut self.rayhunter_time_margin_s)
                            .range(0..=10)
                            .suffix(" s"),
                    )
                    .changed()
                {
                    self.dirty = true;
                }
            });

            if let Some(st) = &self.status {
                if st.last_push_ok == Some(false) {
                    ui.add_space(12.0);
                    hint_label(
                        ui,
                        &explain_http_push(
                            st.last_push_http,
                            st.last_push_age_s,
                            &st.last_push_detail,
                        ),
                    );
                }
            }
        });
    }

    fn privacy_draft_dirty(&self) -> bool {
        self.privacy_mode_draft != self.privacy_mode
            || self.truncation_draft != self.truncation
            || (self.noise_radius_draft - self.noise_radius).abs() > f64::EPSILON
    }

    fn apply_privacy_draft(&mut self) {
        self.privacy_mode = self.privacy_mode_draft.clone();
        self.truncation = self.truncation_draft.clamp(1, 6);
        self.noise_radius = self.noise_radius_draft.clamp(10.0, 5000.0);
        self.dirty = true;
        let summary =
            privacy_applied_summary(&self.privacy_mode, self.truncation, self.noise_radius);
        self.set_banner(
            BannerKind::Ok,
            format!(
                "Privacy applied: {summary}. Use Save to device to store it on the hardware."
            ),
        );
    }

    fn ui_privacy(&mut self, ui: &mut egui::Ui) {
        page_title(
            ui,
            "Privacy",
            "Choose a protection level, adjust its options if shown, then press Apply. \
             Applied settings are what Save to device will write.",
        );

        let applied_kind = privacy_mode_color_kind(&self.privacy_mode);
        status_card(ui, applied_kind, |ui| {
            ui.horizontal_wrapped(|ui| {
                status_marker(ui, applied_kind);
                ui.add(
                    egui::Label::new(
                        RichText::new("Currently applied")
                            .strong()
                            .size(16.0)
                            .color(applied_kind.color()),
                    )
                    .wrap(),
                );
            });
            ui.add_space(6.0);
            ui.add(
                egui::Label::new(
                    RichText::new(privacy_applied_summary(
                        &self.privacy_mode,
                        self.truncation,
                        self.noise_radius,
                    ))
                    .strong()
                    .size(18.0)
                    .color(theme::TEXT),
                )
                .wrap(),
            );
            ui.add_space(4.0);
            hint_label(
                ui,
                "Selecting a different level below does nothing until you press Apply.",
            );
        });

        ui.add_space(14.0);
        card(ui, |ui| {
            ui.label(RichText::new("Protection level").strong().size(16.0));
            ui.add_space(6.0);
            hint_label(
                ui,
                "Click a level to select it. Fine-tuning for that level appears underneath.",
            );
            ui.add_space(12.0);

            // Stronger privacy (green)
            let stronger_selected = self.privacy_mode_draft == "random_noise";
            if colored_choice_row(
                ui,
                stronger_selected,
                "Stronger privacy",
                "Adds random noise around the real point so the shared location is nearby, not exact.",
                theme::GOOD,
                theme::BANNER_OK_BG,
                56.0,
            )
            .clicked()
            {
                self.privacy_mode_draft = "random_noise".into();
            }
            if stronger_selected {
                ui.add_space(8.0);
                Frame::new()
                    .fill(theme::BANNER_OK_BG)
                    .stroke(Stroke::new(1.5, theme::GOOD))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::symmetric(12, 10))
                    .show(ui, |ui| {
                        ui.set_max_width(ui.available_width());
                        ui.label(
                            RichText::new("Fine-tuning for Stronger privacy")
                                .strong()
                                .color(theme::GOOD)
                                .size(14.0),
                        );
                        ui.add_space(4.0);
                        hint_label(
                            ui,
                            "Noise radius is how far (in meters) the shared point can drift from the true GPS fix. \
                             Larger values hide location better but make the shared point less precise.",
                        );
                        ui.add_space(8.0);
                        field_label(ui, "Noise radius");
                        ui.add(
                            egui::DragValue::new(&mut self.noise_radius_draft)
                                .range(10.0..=5000.0)
                                .suffix(" m")
                                .speed(1.0),
                        );
                        ui.add_space(4.0);
                        hint_label(
                            ui,
                            "Examples: 50 m ~ block; 111 m ~ default; 500 m ~ neighborhood.",
                        );
                    });
            }
            ui.add_space(10.0);

            // Good privacy (orange)
            let good_selected = self.privacy_mode_draft == "truncate";
            if colored_choice_row(
                ui,
                good_selected,
                "Good privacy",
                "Shortens latitude/longitude to fewer decimal places (a coarser grid).",
                theme::WARN,
                theme::BANNER_WARN_BG,
                56.0,
            )
            .clicked()
            {
                self.privacy_mode_draft = "truncate".into();
            }
            if good_selected {
                ui.add_space(8.0);
                Frame::new()
                    .fill(theme::BANNER_WARN_BG)
                    .stroke(Stroke::new(1.5, theme::WARN))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::symmetric(12, 10))
                    .show(ui, |ui| {
                        ui.set_max_width(ui.available_width());
                        ui.label(
                            RichText::new("Fine-tuning for Good privacy")
                                .strong()
                                .color(theme::WARN)
                                .size(14.0),
                        );
                        ui.add_space(4.0);
                        hint_label(
                            ui,
                            "Decimal places kept controls how coarse the grid is. \
                             Fewer decimals = more privacy and a larger area for each shared point.",
                        );
                        ui.add_space(8.0);
                        field_label(ui, "Decimal places kept");
                        ui.add(
                            egui::DragValue::new(&mut self.truncation_draft)
                                .range(1..=6)
                                .speed(0.1),
                        );
                        ui.add_space(4.0);
                        hint_label(
                            ui,
                            "Guide: 2 ~ 1 km; 3 ~ city block (~110 m); 4 ~ street; 5 ~ driveway; 6 ~ near-exact.",
                        );
                    });
            }
            ui.add_space(10.0);

            // Exact location (red)
            let exact_selected = self.privacy_mode_draft == "original";
            if colored_choice_row(
                ui,
                exact_selected,
                "Exact location",
                "No anonymization - full GPS precision is shared. Use only when you intend to reveal the true position.",
                theme::BAD,
                theme::BANNER_ERR_BG,
                56.0,
            )
            .clicked()
            {
                self.privacy_mode_draft = "original".into();
            }
            if exact_selected {
                ui.add_space(8.0);
                Frame::new()
                    .fill(theme::BANNER_ERR_BG)
                    .stroke(Stroke::new(1.5, theme::BAD))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::symmetric(12, 10))
                    .show(ui, |ui| {
                        ui.set_max_width(ui.available_width());
                        hint_label(
                            ui,
                            "No fine-tuning for Exact location. Shared coordinates match the GPS receiver.",
                        );
                    });
            }

            ui.add_space(16.0);
            let draft_changed = self.privacy_draft_dirty();
            ui.horizontal_wrapped(|ui| {
                let apply = ui.add_enabled(
                    draft_changed,
                    egui::Button::new(
                        RichText::new("Apply privacy selection")
                            .strong()
                            .color(if draft_changed {
                                theme::ON_ACCENT
                            } else {
                                theme::MUTED
                            }),
                    )
                    .fill(if draft_changed {
                        theme::ACCENT
                    } else {
                        theme::PANEL_ALT
                    })
                    .min_size(egui::vec2(200.0, 36.0)),
                );
                if apply.clicked() {
                    self.apply_privacy_draft();
                }
            });
            ui.add_space(6.0);
            if draft_changed {
                hint_label(
                    ui,
                    &format!(
                        "Pending (not applied yet): {}",
                        privacy_applied_summary(
                            &self.privacy_mode_draft,
                            self.truncation_draft,
                            self.noise_radius_draft
                        )
                    ),
                );
            } else {
                hint_label(
                    ui,
                    "Selection matches the applied privacy settings. Change a level or fine-tuning to enable Apply.",
                );
            }
        });
    }

    fn ui_flash(&mut self, ui: &mut egui::Ui) {
        page_title(
            ui,
            "Flash Device",
            "Install bundled GPS2REST firmware onto a blank or outdated ESP32 over USB. \
             PlatformIO is not required.",
        );

        card(ui, |ui| {
            ui.label(RichText::new("Bundled firmware").strong().size(16.0));
            ui.add_space(6.0);
            ui.label(
                RichText::new(format!("GPS2REST {}", flash::bundled_version()))
                    .color(theme::MUTED)
                    .size(13.0),
            );
            ui.add_space(6.0);
            for (label, detail) in flash::image_summaries() {
                ui.label(
                    RichText::new(format!("- {label} ({detail})"))
                        .color(theme::MUTED)
                        .size(13.0),
                );
            }
            hint_label(
                ui,
                "Works with an unprogrammed board. Existing settings may be erased if partitions change.",
            );
        });

        ui.add_space(14.0);
        card(ui, |ui| {
            ui.label(RichText::new("Board").strong().size(16.0));
            ui.add_space(8.0);
            for target in BoardTarget::ALL {
                ui.radio_value(&mut self.flash_target, target, target.label());
            }
            hint_label(
                ui,
                "Auto-detect is usually right. Pick a specific board if detection fails.",
            );
        });

        ui.add_space(14.0);
        card(ui, |ui| {
            ui.label(RichText::new("USB port").strong().size(16.0));
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                ui.add_enabled_ui(!self.flash_busy, |ui| {
                    if ui.button("Find device").clicked() {
                        self.refresh_ports();
                    }
                });
                let selected_label = self
                    .ports
                    .iter()
                    .find(|p| p.path == self.selected_port)
                    .map(|p| p.display())
                    .unwrap_or_else(|| {
                        if self.selected_port.is_empty() {
                            "No USB port selected".into()
                        } else {
                            self.selected_port.clone()
                        }
                    });
                egui::ComboBox::from_id_salt("flash_port")
                    .width(ui.available_width().clamp(160.0, 420.0))
                    .selected_text(ellipsize(&selected_label, 56))
                    .show_ui(ui, |ui| {
                        for p in self.ports.clone() {
                            ui.selectable_value(
                                &mut self.selected_port,
                                p.path.clone(),
                                ellipsize(&p.display(), 64),
                            );
                        }
                    });
            });
            hint_label(
                ui,
                "Close any serial monitor first. For ESP32-C3 SuperMini, use the board USB-C port.",
            );
            ui.add_space(12.0);
            let can_start = !self.flash_busy
                && !self.busy
                && !self.wifi_scanning
                && !self.selected_port.is_empty();
            let flash_btn = ui.add_enabled(
                can_start,
                egui::Button::new(
                    RichText::new(if self.flash_busy {
                        "Flashing..."
                    } else {
                        "Flash GPS2REST firmware"
                    })
                    .strong()
                    .color(theme::ON_ACCENT),
                )
                .fill(theme::ACCENT)
                .min_size(egui::vec2(220.0, 36.0)),
            );
            if flash_btn.clicked() {
                self.start_flash();
            }
            if self.flash_busy {
                ui.add_space(10.0);
                let frac = self.flash_fraction.unwrap_or(0.05);
                let progress = egui::ProgressBar::new(frac)
                    .show_percentage()
                    .desired_width(ui.available_width().min(480.0));
                ui.add(progress);
            }
        });

        if !self.flash_log.is_empty() {
            ui.add_space(14.0);
            card(ui, |ui| {
                ui.label(RichText::new("Flash log").strong().size(16.0));
                ui.add_space(6.0);
                egui::ScrollArea::vertical()
                    .max_height(180.0)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        for line in &self.flash_log {
                            ui.label(RichText::new(line).monospace().size(12.0).color(theme::MUTED));
                        }
                    });
            });
        }
    }

    fn ui_security(&mut self, ui: &mut egui::Ui) {
        page_title(
            ui,
            "Security",
            "Push and pull use separate 8-digit PINs. This app derives each JWT key on your computer \
             and sends only that key to the device — PINs are not retained on the ESP32.",
        );

        card(ui, |ui| {
            ui.label(RichText::new("Push JWT — remote GPS destination").strong().size(16.0));
            ui.add_space(6.0);
            if high_contrast_checkbox(
                ui,
                &mut self.push_jwt_enabled,
                "Sign GPS data sent to Rayhunter or another remote endpoint",
            )
            .changed()
            {
                self.dirty = true;
            }
            hint_label(
                ui,
                "Use the same PIN configured at the remote receiver (for Rayhunter, its GPS JWT PIN).",
            );
            ui.add_space(10.0);
            let can = !self.busy && !self.wifi_scanning;
            if ui
                .add_enabled(
                    can,
                    egui::Button::new("Apply push JWT setting")
                        .min_size(egui::vec2(220.0, 32.0)),
                )
                .clicked()
            {
                self.apply_security(SecurityApply::JwtEnable(JwtRole::Push));
            }
        });

        ui.add_space(14.0);
        card(ui, |ui| {
            ui.label(RichText::new("Push PIN").strong().size(16.0));
            ui.add_space(6.0);
            if let Some(st) = &self.status {
                let (label, kind) = if st.push_jwt_secret_ready {
                    (
                        "PIN is set and JWT key is ready — device can sign locations",
                        theme::StatusKind::Ok,
                    )
                } else if st.push_jwt_pin_configured {
                    (
                        "PIN is stored, but key is not ready yet — save the PIN again",
                        theme::StatusKind::Warn,
                    )
                } else {
                    ("No PIN on the device yet", theme::StatusKind::Warn)
                };
                ui.horizontal_wrapped(|ui| {
                    status_marker(ui, kind);
                    ui.add(
                        egui::Label::new(
                            RichText::new(format!("{} - {}", kind.label(), label))
                                .color(theme::MUTED),
                        )
                        .wrap(),
                    );
                });
            } else {
                hint_label(ui, "Connect over USB on Overview to see PIN status.");
            }
            ui.add_space(10.0);
            field_label(ui, "8-digit push PIN (same as remote receiver)");
            if password_field(
                ui,
                &mut self.push_jwt_pin,
                "12345678",
                Some(8),
                "push_jwt_pin",
            )
            .changed()
            {
                self.dirty = true;
            }
            hint_label(
                ui,
                "Key derivation runs on this computer (seconds), then the device stores only the key. \
                 This app does not keep the PIN or key after Save. No reboot needed.",
            );
            ui.add_space(12.0);
            let pin_saving = self.pending_security == Some(SecurityApply::Pin(JwtRole::Push)) && self.busy;
            let can = !self.busy && !self.wifi_scanning;
            let pin_ok = self.push_jwt_pin.len() == 8
                && self.push_jwt_pin.chars().all(|c| c.is_ascii_digit());
            ui.horizontal_wrapped(|ui| {
                let save = ui.add_enabled(
                    can && pin_ok,
                    egui::Button::new(
                        RichText::new(if pin_saving {
                            "Saving..."
                        } else {
                            "Save PIN to device"
                        })
                        .strong()
                        .color(theme::ON_ACCENT),
                    )
                    .fill(theme::ACCENT)
                    .min_size(egui::vec2(180.0, 36.0)),
                );
                if save.clicked() {
                    self.push_jwt_enabled = true;
                    self.apply_security(SecurityApply::Pin(JwtRole::Push));
                }
                if ui
                    .add_enabled(
                        can,
                        egui::Button::new("Remove credentials")
                            .min_size(egui::vec2(150.0, 36.0)),
                    )
                    .clicked()
                {
                    self.apply_security(SecurityApply::ClearPin(JwtRole::Push));
                }
            });
            if pin_saving {
                ui.add_space(10.0);
                hint_label(ui, "Writing JWT key to the device over USB...");
            }
            if !self.connected {
                hint_label(ui, "Connect the device on Overview first.");
            } else if !pin_ok && !self.push_jwt_pin.is_empty() {
                hint_label(ui, "PIN must be exactly 8 digits before Save PIN is enabled.");
            }
        });

        ui.add_space(14.0);
        card(ui, |ui| {
            ui.label(RichText::new("Pull JWT — local GPS API").strong().size(16.0));
            ui.add_space(6.0);
            if high_contrast_checkbox(
                ui,
                &mut self.pull_jwt_enabled,
                "Require a signed Bearer token to read GPS data from this device",
            )
            .changed()
            {
                self.dirty = true;
            }
            hint_label(
                ui,
                "Use a separate PIN for clients calling this ESP32's /location and privacy endpoints.",
            );
            let can = !self.busy && !self.wifi_scanning;
            if ui
                .add_enabled(
                    can,
                    egui::Button::new("Apply pull JWT setting")
                        .min_size(egui::vec2(220.0, 32.0)),
                )
                .clicked()
            {
                self.apply_security(SecurityApply::JwtEnable(JwtRole::Pull));
            }

            ui.add_space(10.0);
            if let Some(st) = &self.status {
                let message = if st.pull_jwt_secret_ready {
                    "Pull PIN is set and the local API JWT key is ready."
                } else if st.pull_jwt_pin_configured {
                    "Pull PIN is configured but its key is not ready — save it again."
                } else {
                    "No pull PIN is configured."
                };
                hint_label(ui, message);
            }
            field_label(ui, "8-digit pull PIN");
            if password_field(
                ui,
                &mut self.pull_jwt_pin,
                "12345678",
                Some(8),
                "pull_jwt_pin",
            )
            .changed()
            {
                self.dirty = true;
            }
            let pull_pin_ok = self.pull_jwt_pin.len() == 8
                && self.pull_jwt_pin.chars().all(|c| c.is_ascii_digit());
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(
                        can && pull_pin_ok,
                        egui::Button::new("Save pull PIN to device")
                            .fill(theme::ACCENT)
                            .min_size(egui::vec2(190.0, 36.0)),
                    )
                    .clicked()
                {
                    self.pull_jwt_enabled = true;
                    self.apply_security(SecurityApply::Pin(JwtRole::Pull));
                }
                if ui
                    .add_enabled(
                        can,
                        egui::Button::new("Remove pull credentials")
                            .min_size(egui::vec2(180.0, 36.0)),
                    )
                    .clicked()
                {
                    self.apply_security(SecurityApply::ClearPin(JwtRole::Pull));
                }
            });
            if !self.connected {
                hint_label(ui, "Connect the device on Overview first.");
            } else if !pull_pin_ok && !self.pull_jwt_pin.is_empty() {
                hint_label(ui, "PIN must be exactly 8 digits before Save pull PIN is enabled.");
            }
        });
    }
}

fn discovery_banner(
    ports: &[PortCandidate],
    selected: &str,
) -> (BannerKind, String, Option<String>) {
    if let Some(p) = ports.iter().find(|p| p.probed_ok == Some(true)) {
        return (
            BannerKind::Ok,
            format!("Found GPS2REST on {}. Press Connect.", p.path),
            None,
        );
    }
    if let Some(p) = ports.iter().find(|p| p.path == selected && p.likely_gps2rest) {
        return (
            BannerKind::Info,
            format!(
                "Selected likely USB device {} ({}). Press Connect, or Find device to probe again.",
                p.path,
                if p.detail.is_empty() {
                    "USB".into()
                } else {
                    p.detail.clone()
                }
            ),
            None,
        );
    }
    if selected.is_empty() {
        (
            BannerKind::Warn,
            "No USB serial device found.".into(),
            Some(
                "Plug in the GPS2REST board with the USB-C cable, wait a second, then click Find device.".into(),
            ),
        )
    } else {
        (
            BannerKind::Info,
            "Plug in the GPS2REST device with USB, then click Find device.".into(),
            None,
        )
    }
}

fn explain_failure(summary: impl Into<String>, detail: &str) -> (String, Option<String>) {
    let summary = summary.into();
    let d = detail.to_ascii_lowercase();
    let tip = if d.contains("no port") || d.contains("no serial") {
        Some(
            "Plug in the board, click Find device, choose the ESP32 / usbmodem port, then Connect."
                .into(),
        )
    } else if d.contains("not connected") || d.contains("connect to a device first") {
        Some("Go to Overview, select the GPS2REST USB port, and press Connect first.".into())
    } else if d.contains("busy")
        || d.contains("access")
        || d.contains("permission")
        || d.contains("resource temporarily")
        || d.contains("already open")
    {
        Some(
            "Another program may be using the port (serial monitor, PlatformIO, Arduino IDE). Close it, unplug/replug USB, then try Connect again.".into(),
        )
    } else if d.contains("no such file") || d.contains("not found") || d.contains("no such device")
    {
        Some(
            "The USB port disappeared. Unplug the cable, plug it back in, click Find device, then Connect.".into(),
        )
    } else if d.contains("no response")
        || d.contains("timeout")
        || d.contains("parse status")
        || d.contains("status block")
        || d.contains("smoke test")
    {
        Some(
            "The serial port opened, but GPS2REST firmware did not answer. Flash the GPS2REST firmware (not the UART smoke test), then Connect again.".into(),
        )
    } else if d.contains("8 digit") || d.contains("pin") {
        Some(
            "Enter exactly 8 numbers (0-9), matching the PIN configured in Rayhunter / GPS2REST-Android, then Save.".into(),
        )
    } else if d.contains("fixed ip") || d.contains("gateway") || d.contains("subnet") {
        Some(
            "For a fixed address, fill in IP address, gateway, and subnet mask on the Network page.".into(),
        )
    } else if detail.trim().is_empty() {
        None
    } else {
        Some(format!("Technical detail: {detail}"))
    };
    (summary, tip)
}

fn explain_http_push(http: i32, age_s: i64, detail: &str) -> String {
    let detail_l = detail.to_ascii_lowercase();
    let meaning = if detail_l.contains("gps_mode") || detail_l.contains("api endpoint is disabled")
    {
        "Rayhunter received the push, but GPS API mode is off. In Rayhunter config set \
         gps_mode = 2 (API endpoint) and enable [gps_jwt] with the same PIN as this device."
            .to_string()
    } else if detail_l.contains("invalid gps token") || detail_l.contains("unauthorized") {
        "Rayhunter rejected the JWT. Re-save the same 8-digit PIN on Security, and confirm \
         Rayhunter [gps_jwt] uses that PIN / matching key."
            .to_string()
    } else {
        match http {
            0 => "The device could not reach the host (Wi-Fi down, wrong URL, or host offline)."
                .into(),
            401 => "Unauthorized — JWT PIN/key mismatch with Rayhunter.".into(),
            403 => {
                "Forbidden — usually Rayhunter gps_mode is not set to API endpoint (gps_mode = 2)."
                    .into()
            }
            404 => {
                "Not found — Host URL path is wrong (use /api/v2/gps), or [gps_jwt] is disabled."
                    .into()
            }
            408 | 504 => {
                "The host timed out. Check that Rayhunter is running and reachable.".into()
            }
            500..=599 => "The host had an internal error. Check Rayhunter logs.".into(),
            code if (200..300).contains(&code) => {
                "Unexpected failure after an HTTP success code.".into()
            }
            _ => "Verify Host URL, Wi-Fi, JWT PIN, and Rayhunter gps_mode = 2.".into(),
        }
    };
    if detail.trim().is_empty() {
        format!("HTTP {http} — {age_s}s ago. {meaning}")
    } else {
        format!("HTTP {http} — {age_s}s ago. {meaning} Server said: {detail}")
    }
}

fn nav_item(ui: &mut egui::Ui, current: &mut Page, page: Page, title: &str, subtitle: &str) {
    let selected = *current == page;
    if colored_choice_row(
        ui,
        selected,
        title,
        subtitle,
        theme::ACCENT,
        // Light fill so title/subtitle (accent + dark ink) stay readable.
        theme::ACCENT_SOFT,
        52.0,
    )
    .clicked()
    {
        *current = page;
    }
    ui.add_space(4.0);
}

fn wifi_signal_label(rssi: i32) -> &'static str {
    if rssi >= -55 {
        "excellent"
    } else if rssi >= -67 {
        "good"
    } else if rssi >= -80 {
        "fair"
    } else {
        "weak"
    }
}

fn wifi_fail_hint(st: &DeviceStatus) -> String {
    let status = if st.wifi_status.is_empty() {
        "disconnected"
    } else {
        st.wifi_status.as_str()
    };
    if st.wifi_ssid.is_empty() {
        return "No Wi-Fi name saved yet. Scan for networks on the Network page, enter the password, then Save to device.".into();
    }
    match status {
        "ssid_not_found" => format!(
            "Network \"{}\" was not found. Scan again and select the exact SSID (names are case-sensitive).",
            st.wifi_ssid
        ),
        "connect_failed" => format!(
            "Found \"{}\" but could not join. For WPA2, enter the correct password and Save again (blank password keeps the old one).",
            st.wifi_ssid
        ),
        _ => format!(
            "Trying \"{}\" (status: {}). Use Scan on Network, pick the network, enter the WPA2 password, Save to device. Password blank keeps the previously stored password.",
            st.wifi_ssid, status
        ),
    }
}

fn privacy_mode_label(mode: &str) -> &'static str {
    match mode {
        "random_noise" => "Stronger privacy (noise)",
        "truncate" => "Good privacy (truncate)",
        "original" => "Exact location",
        _ => "Unknown",
    }
}

fn privacy_mode_color_kind(mode: &str) -> theme::StatusKind {
    match mode {
        "random_noise" => theme::StatusKind::Ok,
        "truncate" => theme::StatusKind::Warn,
        "original" => theme::StatusKind::Err,
        _ => theme::StatusKind::Neutral,
    }
}

fn privacy_applied_summary(mode: &str, truncation: i32, noise_radius: f64) -> String {
    match mode {
        "random_noise" => format!(
            "Stronger privacy - noise radius {:.0} m",
            noise_radius
        ),
        "truncate" => format!(
            "Good privacy - {} decimal place{}",
            truncation,
            if truncation == 1 { "" } else { "s" }
        ),
        "original" => "Exact location - full GPS precision".into(),
        _ => format!("Unknown mode ({mode})"),
    }
}

fn location_kv(ui: &mut egui::Ui, key: &str, value: impl AsRef<str>) {
    ui.horizontal_wrapped(|ui| {
        ui.add(
            egui::Label::new(RichText::new(format!("{key}:")).color(theme::MUTED).size(14.0))
                .wrap(),
        );
        ui.add(
            egui::Label::new(
                RichText::new(value.as_ref())
                    .color(theme::TEXT)
                    .strong()
                    .size(14.0),
            )
            .wrap(),
        );
    });
    ui.add_space(4.0);
}

fn ellipsize(s: &str, max_chars: usize) -> String {
    let count = s.chars().count();
    if count <= max_chars {
        s.to_string()
    } else {
        let keep = max_chars.saturating_sub(3);
        format!("{}...", s.chars().take(keep).collect::<String>())
    }
}

/// Full-width clickable row. Painted as one hit target (no child labels stealing clicks).
fn colored_choice_row(
    ui: &mut egui::Ui,
    selected: bool,
    title: &str,
    subtitle: &str,
    accent: Color32,
    selected_fill: Color32,
    min_height: f32,
) -> egui::Response {
    let width = ui.available_width().max(1.0);
    let text_w = (width - 24.0).max(32.0);
    // Selected fills are light pastels (green/amber/red/blue). Keep accent + dark
    // ink so title/subtitle stay readable — white-on-pastel looked "empty".
    let title_color = accent;
    let title_galley = ui.fonts(|f| {
        f.layout(
            title.to_owned(),
            FontId::proportional(15.0),
            title_color,
            text_w,
        )
    });
    let subtitle_color = theme::TEXT;
    let sub_galley = ui.fonts(|f| {
        f.layout(
            subtitle.to_owned(),
            FontId::proportional(13.0),
            subtitle_color,
            text_w,
        )
    });
    let height = (title_galley.size().y + sub_galley.size().y + 22.0).max(min_height);
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, height), Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);

    let fill = if selected {
        selected_fill
    } else if response.hovered() {
        theme::PANEL_ALT
    } else {
        Color32::TRANSPARENT
    };
    let stroke = if selected {
        Stroke::new(2.5, accent)
    } else if response.hovered() {
        Stroke::new(1.5, accent)
    } else {
        Stroke::new(1.0, theme::BORDER)
    };

    ui.painter().rect(
        rect,
        CornerRadius::same(8),
        fill,
        stroke,
        StrokeKind::Inside,
    );

    let title_pos = rect.left_top() + egui::vec2(12.0, 10.0);
    let subtitle_pos = title_pos + egui::vec2(0.0, title_galley.size().y + 2.0);
    ui.painter()
        .galley(title_pos, title_galley, title_color);
    ui.painter()
        .galley(subtitle_pos, sub_galley, subtitle_color);

    response
}

fn page_title(ui: &mut egui::Ui, title: &str, subtitle: &str) {
    ui.add(egui::Label::new(RichText::new(title).size(26.0).strong()).wrap());
    ui.add(
        egui::Label::new(RichText::new(subtitle).color(theme::MUTED).size(14.0)).wrap(),
    );
    ui.add_space(16.0);
}

fn field_label(ui: &mut egui::Ui, text: &str) {
    ui.add(egui::Label::new(RichText::new(text).color(theme::MUTED).size(13.0)).wrap());
    ui.add_space(4.0);
}

fn hint_label(ui: &mut egui::Ui, text: &str) {
    ui.add(
        egui::Label::new(RichText::new(text).color(theme::MUTED).size(13.0)).wrap(),
    );
}

fn text_field(ui: &mut egui::Ui, value: &mut String, hint: &str) -> egui::Response {
    let w = ui.available_width().max(80.0);
    ui.add(
        egui::TextEdit::singleline(value)
            .hint_text(RichText::new(hint).color(theme::MUTED).italics())
            .desired_width(w)
            .margin(Margin::symmetric(12, 10))
            .background_color(theme::INPUT_BG),
    )
}

/// Every checkbox uses a visible, high-contrast border. Egui's default
/// unchecked control is too low contrast on the app's light cards.
fn high_contrast_checkbox(ui: &mut egui::Ui, value: &mut bool, label: &str) -> egui::Response {
    ui.scope(|ui| {
        let visuals = &mut ui.style_mut().visuals;
        visuals.widgets.inactive.bg_fill = theme::PANEL;
        visuals.widgets.inactive.bg_stroke = Stroke::new(3.0, theme::TEXT);
        visuals.widgets.inactive.fg_stroke = Stroke::new(3.0, theme::TEXT);
        visuals.widgets.hovered.bg_fill = theme::INPUT_BG;
        visuals.widgets.hovered.bg_stroke = Stroke::new(3.0, theme::ACCENT);
        visuals.widgets.hovered.fg_stroke = Stroke::new(3.0, theme::TEXT);
        visuals.widgets.active.bg_fill = theme::ACCENT;
        visuals.widgets.active.bg_stroke = Stroke::new(3.0, theme::TEXT);
        visuals.widgets.active.fg_stroke = Stroke::new(3.0, theme::ON_ACCENT);
        ui.add(egui::Checkbox::new(value, label))
    })
    .inner
}

fn password_field(
    ui: &mut egui::Ui,
    value: &mut String,
    hint: &str,
    char_limit: Option<usize>,
    id_salt: &str,
) -> egui::Response {
    let eye_w = 40.0;
    let gap = 8.0;
    let row_w = ui.available_width().max(120.0);
    let edit_w = (row_w - eye_w - gap).max(80.0);

    let visible_id = ui.id().with(id_salt).with("password_visible");
    let mut visible = ui
        .ctx()
        .data(|d| d.get_temp::<bool>(visible_id))
        .unwrap_or(false);

    let response = ui
        .horizontal(|ui| {
            let mut edit = egui::TextEdit::singleline(value)
                .password(!visible)
                .hint_text(RichText::new(hint).color(theme::MUTED).italics())
                .desired_width(edit_w)
                .margin(Margin::symmetric(12, 10))
                .background_color(theme::INPUT_BG)
                .id_salt(id_salt);
            if let Some(n) = char_limit {
                edit = edit.char_limit(n);
            }
            let response = ui.add(edit);

            if password_eye_toggle(ui, visible).clicked() {
                visible = !visible;
            }
            response
        })
        .inner;

    ui.ctx().data_mut(|d| d.insert_temp(visible_id, visible));
    response
}

/// Drawn eye control (no Unicode glyphs) to show/hide password text.
fn password_eye_toggle(ui: &mut egui::Ui, visible: bool) -> egui::Response {
    let size = egui::vec2(36.0, 36.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let response = response
        .on_hover_text(if visible {
            "Hide password"
        } else {
            "Show password"
        })
        .on_hover_cursor(egui::CursorIcon::PointingHand);

    let bg = if response.hovered() {
        theme::PANEL_ALT
    } else {
        theme::INPUT_BG
    };
    let stroke = if response.hovered() {
        Stroke::new(1.5, theme::ACCENT)
    } else {
        Stroke::new(1.5, theme::BORDER)
    };
    ui.painter().rect(
        rect,
        CornerRadius::same(8),
        bg,
        stroke,
        StrokeKind::Inside,
    );

    let c = rect.center();
    let ink = if visible { theme::ACCENT } else { theme::MUTED };
    // Almond eye outline (two arcs approximated with a closed path of points).
    let eye = [
        c + egui::vec2(-10.0, 0.0),
        c + egui::vec2(-6.0, -5.0),
        c + egui::vec2(0.0, -6.0),
        c + egui::vec2(6.0, -5.0),
        c + egui::vec2(10.0, 0.0),
        c + egui::vec2(6.0, 5.0),
        c + egui::vec2(0.0, 6.0),
        c + egui::vec2(-6.0, 5.0),
    ];
    ui.painter().add(egui::Shape::closed_line(eye.to_vec(), Stroke::new(1.8, ink)));
    ui.painter().circle_filled(c, 3.0, ink);
    if !visible {
        ui.painter().line_segment(
            [c + egui::vec2(-9.0, 7.0), c + egui::vec2(9.0, -7.0)],
            Stroke::new(2.0, theme::BAD),
        );
    }

    response
}

fn card(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    status_card(ui, theme::StatusKind::Neutral, add);
}

fn status_card(ui: &mut egui::Ui, kind: theme::StatusKind, add: impl FnOnce(&mut egui::Ui)) {
    let stroke = match kind {
        theme::StatusKind::Ok => Stroke::new(2.5, theme::GOOD),
        theme::StatusKind::Err => Stroke::new(2.5, theme::BAD),
        theme::StatusKind::Warn => Stroke::new(2.0, theme::WARN),
        theme::StatusKind::Neutral => Stroke::new(1.5, theme::BORDER),
    };
    let outer_w = ui.max_rect().width().min(ui.available_width()).max(1.0);
    ui.scope(|ui| {
        ui.set_width(outer_w);
        ui.set_max_width(outer_w);
        Frame::new()
            .fill(kind.fill())
            .stroke(stroke)
            .corner_radius(CornerRadius::same(12))
            .inner_margin(Margin::symmetric(16, 14))
            .show(ui, |ui| {
                ui.set_max_width(ui.available_width());
                add(ui);
            });
    });
}

fn banner(ui: &mut egui::Ui, kind: BannerKind, msg: &str, tip: Option<&str>) {
    let (bg, fg, status) = match kind {
        BannerKind::Info => (
            theme::BANNER_INFO_BG,
            theme::TEXT,
            theme::StatusKind::Neutral,
        ),
        BannerKind::Ok => (theme::BANNER_OK_BG, theme::GOOD, theme::StatusKind::Ok),
        BannerKind::Warn => (theme::BANNER_WARN_BG, theme::WARN, theme::StatusKind::Warn),
        BannerKind::Err => (theme::BANNER_ERR_BG, theme::BAD, theme::StatusKind::Err),
    };
    Frame::new()
        .fill(bg)
        .stroke(Stroke::new(2.5, fg))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(14, 12))
        .show(ui, |ui| {
            ui.set_max_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                status_marker(ui, status);
                ui.add(
                    egui::Label::new(
                        RichText::new(format!("{}: {}", status.label(), msg))
                            .color(fg)
                            .strong()
                            .size(15.0),
                    )
                    .wrap(),
                );
            });
            if let Some(tip) = tip {
                ui.add_space(6.0);
                ui.add(
                    egui::Label::new(
                        RichText::new(format!("What to try: {tip}"))
                            .color(theme::TEXT)
                            .size(14.0),
                    )
                    .wrap(),
                );
            }
        });
}

/// Shape + color so status is not color-only (circle / triangle / square).
fn status_marker(ui: &mut egui::Ui, kind: theme::StatusKind) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(14.0, 14.0), Sense::hover());
    let c = rect.center();
    let color = kind.color();
    let painter = ui.painter();
    match kind {
        theme::StatusKind::Ok => {
            painter.circle_filled(c, 6.0, color);
        }
        theme::StatusKind::Warn => {
            let pts = [
                c + egui::vec2(0.0, -6.5),
                c + egui::vec2(6.5, 5.5),
                c + egui::vec2(-6.5, 5.5),
            ];
            painter.add(egui::Shape::convex_polygon(
                pts.to_vec(),
                color,
                Stroke::NONE,
            ));
        }
        theme::StatusKind::Err => {
            painter.rect_filled(
                egui::Rect::from_center_size(c, egui::vec2(11.0, 11.0)),
                CornerRadius::same(2),
                color,
            );
        }
        theme::StatusKind::Neutral => {
            painter.circle_stroke(c, 5.5, Stroke::new(2.0, color));
        }
    }
}

struct HealthTile<'a> {
    label: &'a str,
    title: &'a str,
    detail: String,
    kind: theme::StatusKind,
}

fn health_tile_grid(ui: &mut egui::Ui, tiles: &[HealthTile<'_>]) {
    // Use the parent max rect (not growing available_width) so two columns cannot outgrow the window.
    let avail = ui.max_rect().width().min(ui.available_width()).max(1.0);
    let gap = 10.0;
    let cols = if avail >= 520.0 { 2usize } else { 1usize };
    // Floor and leave a few px so stroke/rounding never clips the right edge.
    let outer_w = (((avail - gap * (cols.saturating_sub(1) as f32)) / cols as f32) - 2.0)
        .floor()
        .max(140.0);

    for row in tiles.chunks(cols) {
        ui.horizontal(|ui| {
            ui.set_max_width(avail);
            ui.spacing_mut().item_spacing.x = gap;
            for tile in row {
                health_tile(ui, tile, outer_w);
            }
        });
        ui.add_space(gap);
    }
}

fn health_tile(ui: &mut egui::Ui, tile: &HealthTile<'_>, outer_w: f32) {
    let stroke = match tile.kind {
        theme::StatusKind::Ok => Stroke::new(2.5, theme::GOOD),
        theme::StatusKind::Err => Stroke::new(2.5, theme::BAD),
        theme::StatusKind::Warn => Stroke::new(2.0, theme::WARN),
        theme::StatusKind::Neutral => Stroke::new(1.5, theme::BORDER),
    };

    // Cap the OUTER frame to outer_w. Inner content uses remaining width after margins
    // (do not set_width(outer_w) inside the frame - that was overflowing by ~2x margin).
    ui.scope(|ui| {
        ui.set_width(outer_w);
        ui.set_max_width(outer_w);
        Frame::new()
            .fill(tile.kind.fill())
            .stroke(stroke)
            .corner_radius(CornerRadius::same(12))
            .inner_margin(Margin::symmetric(12, 10))
            .show(ui, |ui| {
                let inner_w = ui.available_width().min(outer_w).max(1.0);
                ui.set_max_width(inner_w);
                ui.horizontal_wrapped(|ui| {
                    ui.set_max_width(inner_w);
                    status_marker(ui, tile.kind);
                    ui.add(
                        egui::Label::new(
                            RichText::new(format!("{} - {}", tile.label, tile.kind.label()))
                                .color(tile.kind.color())
                                .strong()
                                .size(13.0),
                        )
                        .wrap(),
                    );
                });
                ui.add_space(6.0);
                ui.add(
                    egui::Label::new(
                        RichText::new(tile.title)
                            .strong()
                            .size(17.0)
                            .color(theme::TEXT),
                    )
                    .wrap(),
                );
                ui.add(
                    egui::Label::new(
                        RichText::new(&tile.detail).color(theme::TEXT).size(14.0),
                    )
                    .wrap(),
                );
            });
    });
}
