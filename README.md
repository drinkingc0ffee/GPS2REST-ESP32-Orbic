# GPS2REST-ESP32-Orbic

Orbic / Rayhunter companion firmware — fork of [GPS2REST-ESP32](https://github.com/drinkingc0ffee/GPS2REST-ESP32).

Same UART GPS → privacy filter → HTTP push model as the generic ESP32 port, plus **Rayhunter clock following** so short-lived GPS JWTs stay valid when the Orbic clock drifts after reboot.

## Why this fork exists

| Project | Clock used for push JWT |
|---------|-------------------------|
| GPS2REST-ESP32 | ESP32 NTP / GPS RMC |
| **GPS2REST-ESP32-Orbic** | Rayhunter `GET /api/time` (outbound only) |

Do not merge Orbic time logic back into the generic repo. Cherry-pick shared bugfixes both ways when needed.

## Defaults

- GPS push URL: `http://192.168.1.1:8080/api/v2/gps`
- Time sync: **enabled**, URL derived as `http://192.168.1.1:8080/api/time`
- JWT push/pull policies unchanged from upstream

Details: [docs/jwt-time-sync.md](docs/jwt-time-sync.md)

## Build firmware

```bash
pio run -e esp32dev
# or HW-466AB SuperMini:
pio run -e esp32c3-supermini
```

## Config app

```bash
cd tools/gps2rest-config
cargo run --release
# binary: target/release/gps2rest-orbic-config
```

USB serial configure Wi‑Fi, GPS URL, JWT PINs, and **Rayhunter time sync** options.

## Hardware

Same as upstream GPS2REST-ESP32 (classic ESP32 UART2 GPIO16/17, or ESP32-C3 SuperMini UART1 GPIO4/5).
