# GPS2REST Config (egui)

Standalone desktop app to configure a GPS2REST-ESP32 device over **USB serial** and watch live status (Wi‑Fi, GPS fix, last push).

No Python, no browser UI, no Electron. One Rust binary for macOS / Windows.

## Build / run

```bash
cd tools/gps2rest-config
cargo run --release
```

Headless USB check (no GUI):

```bash
./target/release/gps2rest-config --self-test /dev/cu.usbmodem14301
```

Release binary:

- macOS: `target/release/gps2rest-config`
- Windows: `target/release/gps2rest-config.exe`

Typical size is on the order of **10–20 MB**, not hundreds.

## Use

1. Plug in a blank or existing ESP32 over USB and open this app.
2. Open **Flash Device**, pick the port (or Auto-detect), press **Flash GPS2REST firmware**.
   Firmware images for ESP32-C3 SuperMini and classic ESP32 are bundled in the app.
3. After flash completes, **Find device** → **Connect**.
4. Edit Wi‑Fi, sharing, privacy, JWT as needed. Security PIN has its own **Save PIN** button.
5. Live status auto-refreshes while connected.

### Updating bundled firmware (developers)

```bash
./scripts/sync_firmware.sh   # builds with PlatformIO and copies into firmware/
cargo build --release
```

## Protocol

Line-oriented USB commands (`STATUS`, `SET_WIFI_SSID`, …). See firmware `src/serial_config.cpp`.
