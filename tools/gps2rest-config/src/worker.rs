use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::Duration;

use eframe::egui::Context;

use crate::device::{DeviceLink, DeviceStatus, PortCandidate, WifiNetwork};
use crate::flash::{self, BoardTarget};

pub enum DeviceCmd {
    Discover { probe: bool },
    Connect(String),
    Disconnect,
    Status { update_form: bool },
    Apply(Vec<String>),
    WifiScan { ssid: Option<String> },
    WifiReconnect,
    Reboot,
    Flash {
        port: String,
        target: BoardTarget,
    },
    Shutdown,
}

pub enum DeviceEvent {
    Ports(Vec<PortCandidate>),
    Connected {
        path: String,
        status: DeviceStatus,
    },
    ConnectFailed {
        path: String,
        error: String,
    },
    Disconnected,
    Status {
        status: DeviceStatus,
        update_form: bool,
    },
    StatusFailed {
        error: String,
        update_form: bool,
    },
    ApplyProgress {
        elapsed_secs: u64,
        detail: String,
    },
    ApplyOk {
        wifi_changed: bool,
    },
    ApplyFailed {
        error: String,
    },
    WifiScanOk {
        networks: Vec<WifiNetwork>,
        target: Option<String>,
    },
    WifiScanFailed {
        error: String,
    },
    RebootOk,
    RebootFailed {
        error: String,
    },
    FlashProgress {
        message: String,
        fraction: Option<f32>,
    },
    FlashOk {
        chip: String,
        board: String,
    },
    FlashFailed {
        error: String,
    },
    Busy(String),
}

pub struct DeviceWorker {
    cmd_tx: Sender<DeviceCmd>,
    evt_rx: Receiver<DeviceEvent>,
}

impl DeviceWorker {
    pub fn spawn(ctx: Context) -> Self {
        let (cmd_tx, cmd_rx) = mpsc::channel::<DeviceCmd>();
        let (evt_tx, evt_rx) = mpsc::channel::<DeviceEvent>();

        thread::Builder::new()
            .name("gps2rest-device".into())
            .spawn(move || worker_loop(cmd_rx, evt_tx, ctx))
            .expect("spawn device worker");

        Self { cmd_tx, evt_rx }
    }

    pub fn send(&self, cmd: DeviceCmd) {
        let _ = self.cmd_tx.send(cmd);
    }

    pub fn try_recv(&self) -> Option<DeviceEvent> {
        self.evt_rx.try_recv().ok()
    }
}

impl Drop for DeviceWorker {
    fn drop(&mut self) {
        let _ = self.cmd_tx.send(DeviceCmd::Shutdown);
    }
}

fn emit(tx: &Sender<DeviceEvent>, ctx: &Context, evt: DeviceEvent) {
    let _ = tx.send(evt);
    ctx.request_repaint();
}

fn worker_loop(cmd_rx: Receiver<DeviceCmd>, evt_tx: Sender<DeviceEvent>, ctx: Context) {
    let mut link: Option<DeviceLink> = None;

    while let Ok(cmd) = cmd_rx.recv() {
        match cmd {
            DeviceCmd::Shutdown => break,

            DeviceCmd::Discover { probe } => {
                // Probing opens ports briefly; skip while a session is open.
                let probe = probe && link.is_none();
                let ports = DeviceLink::discover_ports(probe);
                emit(&evt_tx, &ctx, DeviceEvent::Ports(ports));
            }

            DeviceCmd::Connect(path) => {
                link = None;
                match DeviceLink::open(&path) {
                    Ok(mut l) => match l.query_status() {
                        Ok(status) => {
                            link = Some(l);
                            emit(
                                &evt_tx,
                                &ctx,
                                DeviceEvent::Connected { path, status },
                            );
                        }
                        Err(e) => {
                            emit(
                                &evt_tx,
                                &ctx,
                                DeviceEvent::ConnectFailed {
                                    path,
                                    error: e.to_string(),
                                },
                            );
                        }
                    },
                    Err(e) => {
                        emit(
                            &evt_tx,
                            &ctx,
                            DeviceEvent::ConnectFailed {
                                path,
                                error: e.to_string(),
                            },
                        );
                    }
                }
            }

            DeviceCmd::Disconnect => {
                link = None;
                emit(&evt_tx, &ctx, DeviceEvent::Disconnected);
            }

            DeviceCmd::Status { update_form } => {
                let Some(l) = link.as_mut() else {
                    continue;
                };
                match l.query_status() {
                    Ok(status) => {
                        emit(
                            &evt_tx,
                            &ctx,
                            DeviceEvent::Status {
                                status,
                                update_form,
                            },
                        );
                    }
                    Err(e) => {
                        if update_form {
                            link = None;
                        }
                        emit(
                            &evt_tx,
                            &ctx,
                            DeviceEvent::StatusFailed {
                                error: e.to_string(),
                                update_form,
                            },
                        );
                    }
                }
            }

            DeviceCmd::Apply(cmds) => {
                let wifi_changed = cmds.iter().any(|c| {
                    c.starts_with("SET_WIFI_") || c.starts_with("SET_IP_")
                });
                let jwt_heavy = cmds.iter().any(|c| c.starts_with("SET_JWT_PIN"));
                let Some(l) = link.as_mut() else {
                    emit(
                        &evt_tx,
                        &ctx,
                        DeviceEvent::ApplyFailed {
                            error: "not connected".into(),
                        },
                    );
                    continue;
                };
                let evt_tx_prog = evt_tx.clone();
                let ctx_prog = ctx.clone();
                let mut on_progress = move |elapsed: Duration, detail: &str| {
                    let detail = if detail.is_empty() {
                        if jwt_heavy {
                            "Deriving JWT key on device (PBKDF2)...".into()
                        } else {
                            "Working...".into()
                        }
                    } else {
                        detail.to_string()
                    };
                    emit(
                        &evt_tx_prog,
                        &ctx_prog,
                        DeviceEvent::ApplyProgress {
                            elapsed_secs: elapsed.as_secs(),
                            detail,
                        },
                    );
                };
                match l.apply_commands_with_progress(&cmds, &mut on_progress) {
                    Ok(_) => {
                        if wifi_changed {
                            if let Err(e) = l.wifi_reconnect() {
                                emit(
                                    &evt_tx,
                                    &ctx,
                                    DeviceEvent::ApplyFailed {
                                        error: format!(
                                            "saved, but Wi-Fi reconnect failed: {e}"
                                        ),
                                    },
                                );
                                continue;
                            }
                        }
                        if let Ok(status) = l.query_status() {
                            emit(
                                &evt_tx,
                                &ctx,
                                DeviceEvent::Status {
                                    status,
                                    update_form: true,
                                },
                            );
                        }
                        emit(
                            &evt_tx,
                            &ctx,
                            DeviceEvent::ApplyOk { wifi_changed },
                        );
                    }
                    Err(e) => {
                        emit(
                            &evt_tx,
                            &ctx,
                            DeviceEvent::ApplyFailed {
                                error: e.to_string(),
                            },
                        );
                    }
                }
            }

            DeviceCmd::WifiScan { ssid } => {
                let Some(l) = link.as_mut() else {
                    emit(
                        &evt_tx,
                        &ctx,
                        DeviceEvent::WifiScanFailed {
                            error: "not connected".into(),
                        },
                    );
                    continue;
                };
                let target = ssid.clone();
                let result = match ssid.as_deref() {
                    Some(s) if !s.trim().is_empty() => l.scan_wifi_ssid(s.trim()),
                    _ => l.scan_wifi(),
                };
                match result {
                    Ok(networks) => {
                        emit(
                            &evt_tx,
                            &ctx,
                            DeviceEvent::WifiScanOk {
                                networks,
                                target,
                            },
                        );
                    }
                    Err(e) => {
                        emit(
                            &evt_tx,
                            &ctx,
                            DeviceEvent::WifiScanFailed {
                                error: e.to_string(),
                            },
                        );
                    }
                }
            }

            DeviceCmd::WifiReconnect => {
                if let Some(l) = link.as_mut() {
                    let _ = l.wifi_reconnect();
                }
            }

            DeviceCmd::Reboot => {
                let Some(l) = link.as_mut() else {
                    emit(
                        &evt_tx,
                        &ctx,
                        DeviceEvent::RebootFailed {
                            error: "not connected".into(),
                        },
                    );
                    continue;
                };
                match l.send_line("REBOOT") {
                    Ok(_) => {
                        // Give the reboot a moment, then drop the port.
                        thread::sleep(Duration::from_millis(300));
                        link = None;
                        emit(&evt_tx, &ctx, DeviceEvent::RebootOk);
                    }
                    Err(e) => {
                        emit(
                            &evt_tx,
                            &ctx,
                            DeviceEvent::RebootFailed {
                                error: e.to_string(),
                            },
                        );
                    }
                }
            }

            DeviceCmd::Flash { port, target } => {
                // Flash needs exclusive serial access.
                link = None;
                emit(
                    &evt_tx,
                    &ctx,
                    DeviceEvent::FlashProgress {
                        message: "Starting flash (serial session closed)...".into(),
                        fraction: Some(0.0),
                    },
                );
                match flash::flash_device(&port, target, &evt_tx, &ctx) {
                    Ok((chip, board)) => {
                        emit(
                            &evt_tx,
                            &ctx,
                            DeviceEvent::FlashOk { chip, board },
                        );
                    }
                    Err(error) => {
                        emit(&evt_tx, &ctx, DeviceEvent::FlashFailed { error });
                    }
                }
            }
        }
    }
}
