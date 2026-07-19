# Rayhunter JWT time sync (ESP32-Orbic)

## Problem

Rayhunter validates GPS JWT `iat` / `exp` against the **Orbic** clock. After reboot the Orbic can lag phone/GPS time by tens of seconds. Tokens signed from the ESP32’s NTP or GPS RMC clock then look “not yet valid” and are rejected — often mistaken for a bad PIN.

## Approach (this fork only)

GPS2REST-ESP32-Orbic **reads** Rayhunter time with an outbound `GET /api/time`, then signs push JWTs in that timeline. It does **not** set Orbic system time and does **not** call `POST /api/time-offset`.

Generic [GPS2REST-ESP32](https://github.com/drinkingc0ffee/GPS2REST-ESP32) stays unchanged (NTP/GPS clock for generic REST receivers).

## Configuration

| Setting | Serial command | Default |
|---------|----------------|---------|
| Enable | `RAYHUNTER_TIME_SYNC 0\|1` | `1` |
| Time URL | `SET_RAYHUNTER_TIME_URL <url\|clear>` | empty → derive from GPS URL (`…/api/v2/gps` → `…/api/time`) |
| Cache TTL | `SET_RAYHUNTER_TIME_CACHE <5-600>` | `45` seconds |
| Latency margin | `SET_RAYHUNTER_TIME_MARGIN <0-10>` | `2` seconds |

Desktop app: **Sharing → Push destination → Rayhunter time sync**.

## Code

| Piece | Role |
|-------|------|
| `rayhunter_time.cpp` | Fetch/cache `/api/time`, parse `adjusted_time` |
| `gps_client.cpp` | Use Orbic now when creating push JWT; invalidate cache on 401/403 |
| `jwt_manager.cpp` | Optional `referenceNowUnix` for `iat`/`exp` |

See also GPS2REST-Android `docs/jwt-time-sync.md` for the same design on the phone app.
