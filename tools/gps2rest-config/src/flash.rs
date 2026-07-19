//! Bundle GPS2REST firmware images and flash them with espflash.

use std::borrow::Cow;
use std::sync::mpsc::Sender;

use eframe::egui::Context;
use espflash::connection::{Connection, ResetAfterOperation, ResetBeforeOperation};
use espflash::flasher::Flasher;
use espflash::image_format::Segment;
use espflash::target::{Chip, ProgressCallbacks};
use serialport::{FlowControl, SerialPortType, UsbPortInfo};

use crate::worker::DeviceEvent;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoardTarget {
    /// Detect chip over USB, then pick the matching bundled image.
    Auto,
    Esp32c3SuperMini,
    Esp32Dev,
}

impl BoardTarget {
    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto-detect chip",
            Self::Esp32c3SuperMini => "ESP32-C3 SuperMini (HW-466AB)",
            Self::Esp32Dev => "Classic ESP32 DevKit",
        }
    }

    pub const ALL: [Self; 3] = [Self::Auto, Self::Esp32c3SuperMini, Self::Esp32Dev];
}

struct Image {
    id: &'static str,
    label: &'static str,
    chip: Chip,
    bootloader_addr: u32,
    bootloader: &'static [u8],
    partitions_addr: u32,
    partitions: &'static [u8],
    boot_app0_addr: u32,
    boot_app0: &'static [u8],
    app_addr: u32,
    app: &'static [u8],
}

fn images() -> &'static [Image] {
    &[
        Image {
            id: "esp32c3-supermini",
            label: "ESP32-C3 SuperMini (HW-466AB)",
            chip: Chip::Esp32c3,
            bootloader_addr: 0x0,
            bootloader: include_bytes!("../firmware/esp32c3-supermini/bootloader.bin"),
            partitions_addr: 0x8000,
            partitions: include_bytes!("../firmware/esp32c3-supermini/partitions.bin"),
            boot_app0_addr: 0xe000,
            boot_app0: include_bytes!("../firmware/esp32c3-supermini/boot_app0.bin"),
            app_addr: 0x10000,
            app: include_bytes!("../firmware/esp32c3-supermini/firmware.bin"),
        },
        Image {
            id: "esp32dev",
            label: "Classic ESP32 DevKit",
            chip: Chip::Esp32,
            bootloader_addr: 0x1000,
            bootloader: include_bytes!("../firmware/esp32dev/bootloader.bin"),
            partitions_addr: 0x8000,
            partitions: include_bytes!("../firmware/esp32dev/partitions.bin"),
            boot_app0_addr: 0xe000,
            boot_app0: include_bytes!("../firmware/esp32dev/boot_app0.bin"),
            app_addr: 0x10000,
            app: include_bytes!("../firmware/esp32dev/firmware.bin"),
        },
    ]
}

pub fn bundled_version() -> &'static str {
    "1.0.0"
}

pub fn image_summaries() -> Vec<(String, String)> {
    images()
        .iter()
        .map(|img| {
            let kb = img.app.len() / 1024;
            (
                img.label.to_string(),
                format!("{} — app firmware ~{kb} KB", img.id),
            )
        })
        .collect()
}

fn image_for_chip(chip: Chip) -> Result<&'static Image, String> {
    images()
        .iter()
        .find(|img| img.chip == chip)
        .ok_or_else(|| {
            format!(
                "Detected chip {chip:?}, but this app only bundles firmware for ESP32 and ESP32-C3."
            )
        })
}

fn image_for_target(target: BoardTarget) -> Result<&'static Image, String> {
    match target {
        BoardTarget::Auto => Err("auto requires chip detection".into()),
        BoardTarget::Esp32c3SuperMini => image_for_chip(Chip::Esp32c3),
        BoardTarget::Esp32Dev => image_for_chip(Chip::Esp32),
    }
}

fn usb_port_info(path: &str) -> UsbPortInfo {
    if let Ok(ports) = serialport::available_ports() {
        for p in ports {
            if p.port_name == path {
                if let SerialPortType::UsbPort(info) = p.port_type {
                    return info;
                }
            }
        }
    }
    UsbPortInfo {
        vid: 0,
        pid: 0,
        serial_number: None,
        manufacturer: None,
        product: None,
    }
}

fn looks_espressif_usb(info: &UsbPortInfo) -> bool {
    // Espressif USB-Serial/JTAG (ESP32-C3 SuperMini, etc.)
    info.vid == 0x303A
}

fn reset_before_for(path: &str, target: BoardTarget) -> ResetBeforeOperation {
    let info = usb_port_info(path);
    match target {
        BoardTarget::Esp32c3SuperMini => ResetBeforeOperation::UsbReset,
        BoardTarget::Esp32Dev => ResetBeforeOperation::DefaultReset,
        BoardTarget::Auto => {
            if looks_espressif_usb(&info) {
                ResetBeforeOperation::UsbReset
            } else {
                ResetBeforeOperation::DefaultReset
            }
        }
    }
}

struct UiProgress {
    tx: Sender<DeviceEvent>,
    ctx: Context,
    addr: u32,
    total: usize,
}

impl ProgressCallbacks for UiProgress {
    fn init(&mut self, addr: u32, total: usize) {
        self.addr = addr;
        self.total = total.max(1);
        let _ = self.tx.send(DeviceEvent::FlashProgress {
            message: format!("Writing 0x{addr:x} ({total} chunks)..."),
            fraction: Some(0.0),
        });
        self.ctx.request_repaint();
    }

    fn update(&mut self, current: usize) {
        let frac = (current as f32 / self.total as f32).clamp(0.0, 1.0);
        let _ = self.tx.send(DeviceEvent::FlashProgress {
            message: format!(
                "Writing 0x{:x}: chunk {current}/{}",
                self.addr, self.total
            ),
            fraction: Some(frac),
        });
        self.ctx.request_repaint();
    }

    fn verifying(&mut self) {
        let _ = self.tx.send(DeviceEvent::FlashProgress {
            message: "Verifying flash...".into(),
            fraction: None,
        });
        self.ctx.request_repaint();
    }

    fn finish(&mut self, skipped: bool) {
        let _ = self.tx.send(DeviceEvent::FlashProgress {
            message: if skipped {
                format!("Skipped 0x{:x} (already up to date)", self.addr)
            } else {
                format!("Finished 0x{:x}", self.addr)
            },
            fraction: Some(1.0),
        });
        self.ctx.request_repaint();
    }
}

fn open_flasher(
    path: &str,
    before: ResetBeforeOperation,
) -> Result<Flasher, String> {
    let port_info = usb_port_info(path);
    let serial = serialport::new(path, 115_200)
        .flow_control(FlowControl::None)
        .open_native()
        .map_err(|e| format!("Could not open {path} for flashing: {e}"))?;

    let connection = Connection::new(
        serial,
        port_info,
        ResetAfterOperation::HardReset,
        before,
        115_200,
    );

    Flasher::connect(
        connection,
        true,  // use stub
        false, // verify (slower; progress already reports writes)
        false, // skip
        None,
        Some(460_800),
    )
    .map_err(|e| format!("Could not enter flash mode on {path}: {e}"))
}

fn segments_for(image: &Image) -> Vec<Segment<'static>> {
    vec![
        Segment {
            addr: image.bootloader_addr,
            data: Cow::Borrowed(image.bootloader),
        },
        Segment {
            addr: image.partitions_addr,
            data: Cow::Borrowed(image.partitions),
        },
        Segment {
            addr: image.boot_app0_addr,
            data: Cow::Borrowed(image.boot_app0),
        },
        Segment {
            addr: image.app_addr,
            data: Cow::Borrowed(image.app),
        },
    ]
}

/// Flash bundled GPS2REST firmware. Emits progress events on `tx`.
pub fn flash_device(
    path: &str,
    target: BoardTarget,
    tx: &Sender<DeviceEvent>,
    ctx: &Context,
) -> Result<(String, String), String> {
    if path.trim().is_empty() {
        return Err("Select a USB serial port first.".into());
    }

    let _ = tx.send(DeviceEvent::FlashProgress {
        message: format!("Connecting to {path} in bootloader mode..."),
        fraction: Some(0.0),
    });
    ctx.request_repaint();

    let mut flasher = match open_flasher(path, reset_before_for(path, target)) {
        Ok(f) => f,
        Err(_e) if target == BoardTarget::Auto => {
            // Retry with the other reset sequence.
            let alt = if looks_espressif_usb(&usb_port_info(path)) {
                ResetBeforeOperation::DefaultReset
            } else {
                ResetBeforeOperation::UsbReset
            };
            let _ = tx.send(DeviceEvent::FlashProgress {
                message: "Retrying with alternate reset sequence...".into(),
                fraction: Some(0.0),
            });
            ctx.request_repaint();
            open_flasher(path, alt)?
        }
        Err(e) => return Err(e),
    };

    let chip = flasher.chip();
    let image = match target {
        BoardTarget::Auto => image_for_chip(chip)?,
        other => {
            let img = image_for_target(other)?;
            if img.chip != chip {
                return Err(format!(
                    "Port is a {chip:?}, but you selected {}. Choose Auto-detect or the matching board.",
                    other.label()
                ));
            }
            img
        }
    };

    let _ = tx.send(DeviceEvent::FlashProgress {
        message: format!(
            "Detected {chip:?}. Flashing {} (GPS2REST {})...",
            image.label,
            bundled_version()
        ),
        fraction: Some(0.05),
    });
    ctx.request_repaint();

    let segments = segments_for(image);
    let mut progress = UiProgress {
        tx: tx.clone(),
        ctx: ctx.clone(),
        addr: 0,
        total: 1,
    };

    flasher
        .write_bins_to_flash(&segments, &mut progress)
        .map_err(|e| format!("Flash write failed: {e}"))?;

    // Hard reset is already configured as after-operation; drop connection.
    drop(flasher);

    Ok((format!("{chip:?}"), image.label.to_string()))
}
