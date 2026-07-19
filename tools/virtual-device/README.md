# Virtual GPS2REST device (Docker lab)

There is no practical full ESP32+GPS hypervisor VM for this firmware. This lab is a **containerized stand-in**: a virtual GPS module plus the same REST surface as the ESP32 app (pull `/location`, privacy API, optional push).

## Start

```bash
cd tools/virtual-device
docker compose up --build
```

Services:

| Service | Port | Role |
|---------|------|------|
| `device` | **8765** | Virtual GPS2REST (fake GPS + REST) |
| `ingest` | **8080** | Mock push target (`POST /api/v2/gps`) |

## Test pull + privacy

```bash
# Raw GPS / NMEA peek (no auth)
curl -s http://127.0.0.1:8765/health | python3 -m json.tool

# Mint auth JWT (same crypto as firmware)
TOKEN=$(python3 ../mint_jwt.py --pin 12345678)

curl -s -H "Authorization: Bearer $TOKEN" http://127.0.0.1:8765/location | python3 -m json.tool
curl -s -H "Authorization: Bearer $TOKEN" http://127.0.0.1:8765/privacy | python3 -m json.tool

# Change privacy (claims in JWT)
TOKEN=$(python3 ../mint_jwt.py --pin 12345678 --mode truncate --truncation-precision 3)
curl -s -X POST -H "Authorization: Bearer $TOKEN" http://127.0.0.1:8765/privacy/settings
```

Watch the `ingest` container logs for push POSTs every `FREQUENCY_SECONDS`.

## Without Docker

```bash
# Terminal A
python3 ../mock_gps_server.py --port 8080

# Terminal B
cd app
JWT_PIN=12345678 GPS_URL=http://127.0.0.1:8080/api/v2/gps python3 device.py
```

## Configure

Env vars (see `docker-compose.yml` / `app/config.py`): `PULL_ENABLED`, `PUSH_ENABLED`, `GPS_URL`, `JWT_ENABLED`, `JWT_PIN`, `PRIVACY_MODE`, `GPS_LAT`, `GPS_LON`, `GPS_SPEED_MPS`.

Set `JWT_ENABLED=0` to test plain JSON lat/lon.
