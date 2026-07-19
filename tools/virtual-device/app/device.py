#!/usr/bin/env python3
"""
Virtual GPS2REST device — same REST surface as the ESP32 firmware, with a
simulated GPS module. Run via docker compose or: python3 device.py
"""

from __future__ import annotations

import json
import sys
import threading
import time
import urllib.error
import urllib.request
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from typing import Any, Dict, Optional, Tuple
from urllib.parse import unquote

from config import settings
from jwt_util import create_gps_token, derive_secret_hex, verify_bearer
from privacy import (
    MAX_NOISE,
    MIN_NOISE,
    MODE_ORIGINAL,
    MODE_RANDOM_NOISE,
    MODE_TRUNCATE,
    apply,
    build_current,
    build_options,
)
from virtual_gps import VirtualGps

STATE_LOCK = threading.Lock()
GPS = VirtualGps(
    settings.gps_lat,
    settings.gps_lon,
    settings.gps_speed_mps,
    settings.gps_tick_seconds,
)
SECRET_HEX: Optional[str] = None


def jwt_ready() -> bool:
    return bool(
        settings.jwt_enabled
        and settings.jwt_pin
        and len(settings.jwt_pin) == 8
        and settings.jwt_pin.isdigit()
        and SECRET_HEX
    )


def jwt_misconfigured() -> bool:
    return settings.jwt_enabled and not jwt_ready()


def filtered_fix():
    raw = GPS.latest_fix()
    with STATE_LOCK:
        mode = settings.privacy_mode
        trunc = settings.truncation_precision
        noise = settings.noise_radius_meters
    return apply(raw, mode, trunc, noise)


def push_loop() -> None:
    while True:
        time.sleep(max(5, settings.frequency_seconds))
        if not settings.push_enabled:
            continue
        if jwt_misconfigured():
            print("[push] JWT enabled but PIN invalid — refusing", flush=True)
            continue
        fix = filtered_fix()
        if not fix.valid:
            continue
        url = settings.gps_url.rstrip("/")
        headers = {"Content-Type": "text/plain"}
        if jwt_ready():
            token = create_gps_token(SECRET_HEX, fix.latitude, fix.longitude)
            headers["Authorization"] = f"Bearer {token}"
        else:
            url = f"{url}/{fix.latitude:.6f},{fix.longitude:.6f}"
        req = urllib.request.Request(url, data=b"", headers=headers, method="POST")
        try:
            with urllib.request.urlopen(req, timeout=15) as resp:
                body = resp.read().decode("utf-8", errors="replace")
                print(f"[push] OK {resp.status} {body}", flush=True)
        except urllib.error.HTTPError as e:
            body = e.read().decode("utf-8", errors="replace")
            print(f"[push] FAIL {e.code} {body}", flush=True)
        except Exception as e:  # noqa: BLE001
            print(f"[push] error: {e}", flush=True)


class Handler(BaseHTTPRequestHandler):
    server_version = "VirtualGPS2REST/1.0"

    def log_message(self, fmt: str, *args: Any) -> None:
        sys.stdout.write("[http] %s\n" % (fmt % args))

    def _cors(self) -> None:
        self.send_header("Access-Control-Allow-Origin", "*")
        self.send_header("Access-Control-Allow-Methods", "GET, POST, OPTIONS")
        self.send_header("Access-Control-Allow-Headers", "Content-Type, Authorization")

    def _json(self, code: int, payload: Dict[str, Any]) -> None:
        body = json.dumps(payload).encode("utf-8")
        self.send_response(code)
        self._cors()
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def _read_body(self) -> bytes:
        n = int(self.headers.get("Content-Length", "0") or "0")
        return self.rfile.read(n) if n > 0 else b""

    def _require_auth(self) -> Tuple[bool, Any]:
        if not settings.jwt_enabled:
            return True, None
        if jwt_misconfigured():
            self._json(503, {"error": "JWT is enabled but shared PIN is not configured."})
            return False, None
        result = verify_bearer(self.headers.get("Authorization"), SECRET_HEX or "")
        if not result.ok:
            self._json(401, {"error": result.error})
            return False, None
        return True, result

    def do_OPTIONS(self) -> None:
        self.send_response(200)
        self._cors()
        self.end_headers()

    def do_GET(self) -> None:
        path = unquote(self.path.split("?", 1)[0]).rstrip("/") or "/"

        if path == "/health":
            nmea = GPS.latest_nmea()
            self._json(
                200,
                {
                    "service": "virtual-gps2rest",
                    "pull": settings.pull_enabled,
                    "push": settings.push_enabled,
                    "jwt": settings.jwt_enabled,
                    "gps": {"lat": nmea.latitude, "lon": nmea.longitude},
                    "nmea": {"gprmc": nmea.gprmc, "gpgga": nmea.gpgga},
                },
            )
            return

        if path == "/location":
            if not settings.pull_enabled:
                self._json(503, {"error": "Pull (listen) mode is disabled."})
                return
            ok, _ = self._require_auth()
            if not ok:
                return
            fix = filtered_fix()
            with STATE_LOCK:
                mode = settings.privacy_mode
            if jwt_ready():
                token = create_gps_token(SECRET_HEX, fix.latitude, fix.longitude)
                self._json(200, {"token": token, "privacy_mode": mode})
            else:
                self._json(200, {"lat": fix.latitude, "lon": fix.longitude, "privacy_mode": mode})
            return

        if path == "/privacy":
            ok, _ = self._require_auth()
            if not ok:
                return
            with STATE_LOCK:
                self._json(
                    200,
                    build_current(
                        settings.privacy_mode,
                        settings.truncation_precision,
                        settings.noise_radius_meters,
                    ),
                )
            return

        if path == "/privacy/settings":
            ok, _ = self._require_auth()
            if not ok:
                return
            with STATE_LOCK:
                self._json(
                    200,
                    {
                        "current": build_current(
                            settings.privacy_mode,
                            settings.truncation_precision,
                            settings.noise_radius_meters,
                        ),
                        "options": build_options(),
                    },
                )
            return

        self._json(
            404,
            {
                "error": "Not found",
                "available": ["/location", "/privacy", "/privacy/settings", "/health"],
            },
        )

    def do_POST(self) -> None:
        path = unquote(self.path.split("?", 1)[0]).rstrip("/") or "/"
        if path != "/privacy/settings":
            self._json(404, {"error": "Not found"})
            return

        ok, jwt = self._require_auth()
        if not ok:
            return

        error = ""
        if settings.jwt_enabled:
            if not jwt or not jwt.has_mode:
                self._json(400, {"error": "Missing mode claim. Include mode in the JWT payload."})
                return
            mode = jwt.mode
            trunc = settings.truncation_precision
            noise = settings.noise_radius_meters
            if mode not in (MODE_RANDOM_NOISE, MODE_TRUNCATE, MODE_ORIGINAL):
                self._json(400, {"error": "Invalid mode claim."})
                return
            if jwt.has_truncation:
                if jwt.truncation_precision < 1 or jwt.truncation_precision > 6:
                    self._json(400, {"error": "truncation_precision must be between 1 and 6."})
                    return
                trunc = jwt.truncation_precision
            if jwt.has_noise_radius:
                if jwt.noise_radius_meters < MIN_NOISE or jwt.noise_radius_meters > MAX_NOISE:
                    self._json(400, {"error": "noise_radius_meters out of range."})
                    return
                noise = jwt.noise_radius_meters
        else:
            try:
                body = json.loads(self._read_body() or b"{}")
            except json.JSONDecodeError:
                self._json(400, {"error": "Invalid JSON body."})
                return
            if "mode" not in body:
                self._json(400, {"error": "Missing mode field."})
                return
            mode = str(body["mode"])
            if mode not in (MODE_RANDOM_NOISE, MODE_TRUNCATE, MODE_ORIGINAL):
                self._json(400, {"error": "Invalid mode."})
                return
            trunc = int(body.get("truncation_precision", settings.truncation_precision))
            noise = float(body.get("noise_radius_meters", settings.noise_radius_meters))
            if trunc < 1 or trunc > 6:
                self._json(400, {"error": "truncation_precision must be between 1 and 6."})
                return
            if noise < MIN_NOISE or noise > MAX_NOISE:
                self._json(400, {"error": "noise_radius_meters out of range."})
                return

        with STATE_LOCK:
            settings.privacy_mode = mode
            settings.truncation_precision = trunc
            settings.noise_radius_meters = noise
            current = build_current(mode, trunc, noise)

        self._json(200, {"status": "success", "current": current})


def main() -> int:
    global SECRET_HEX
    if settings.jwt_enabled:
        if len(settings.jwt_pin) == 8 and settings.jwt_pin.isdigit():
            print("[jwt] deriving key (PBKDF2)...")
            SECRET_HEX = derive_secret_hex(settings.jwt_pin)
            print("[jwt] ready")
        else:
            print("[jwt] enabled but JWT_PIN must be 8 digits", flush=True)
    else:
        print("[jwt] explicitly disabled")

    GPS.start()
    if settings.push_enabled:
        threading.Thread(target=push_loop, name="push", daemon=True).start()

    httpd = ThreadingHTTPServer((settings.host, settings.port), Handler)
    print(
        f"Virtual GPS2REST listening on http://{settings.host}:{settings.port} "
        f"(pull={settings.pull_enabled} push={settings.push_enabled})",
        flush=True,
    )
    print("Endpoints: GET /location /privacy /privacy/settings /health", flush=True)
    try:
        httpd.serve_forever()
    except KeyboardInterrupt:
        print("\nstopped")
    finally:
        GPS.stop()
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
