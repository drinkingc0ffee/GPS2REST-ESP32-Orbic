#!/usr/bin/env python3
"""
Mock Rayhunter-compatible GPS ingest endpoint for GPS2REST-ESP32 network tests.

Accepts the same two outbound shapes the firmware uses:
  1) Legacy:  POST /api/v2/gps/{lat},{lon}   (empty body, no auth)
  2) JWT:     POST /api/v2/gps               Authorization: Bearer <HS256>

Usage:
  python3 tools/mock_gps_server.py [--host 0.0.0.0] [--port 8080]

Point the ESP32 at this machine (same LAN), e.g. in include/secrets.h:
  #define DEFAULT_GPS_URL "http://192.168.x.x:8080/api/v2/gps"

Leave JWT PIN empty to exercise legacy path; set an 8-digit PIN for Bearer mode.
"""

from __future__ import annotations

import argparse
import base64
import json
import re
import sys
from datetime import datetime, timezone
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from typing import Optional, Tuple
from urllib.parse import unquote

LEGACY_PATH = re.compile(
    r"^/api/v2/gps/"
    r"(-?\d+(?:\.\d+)?),"
    r"(-?\d+(?:\.\d+)?)/?$"
)
JWT_PATH = re.compile(r"^/api/v2/gps/?$")


def b64url_decode(segment: str) -> bytes:
    pad = "=" * (-len(segment) % 4)
    return base64.urlsafe_b64decode(segment + pad)


def peek_jwt_payload(token: str) -> Optional[dict]:
    parts = token.split(".")
    if len(parts) != 3:
        return None
    try:
        return json.loads(b64url_decode(parts[1]))
    except (ValueError, json.JSONDecodeError):
        return None


def ts() -> str:
    return datetime.now(timezone.utc).strftime("%H:%M:%S")


class Handler(BaseHTTPRequestHandler):
    server_version = "GPS2REST-Mock/1.0"

    def log_message(self, fmt: str, *args) -> None:
        sys.stdout.write("[%s] %s\n" % (ts(), fmt % args))

    def _read_body(self) -> bytes:
        length = int(self.headers.get("Content-Length", "0") or "0")
        return self.rfile.read(length) if length > 0 else b""

    def _json(self, code: int, payload: dict) -> None:
        body = json.dumps(payload).encode("utf-8")
        self.send_response(code)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_POST(self) -> None:
        path = unquote(self.path.split("?", 1)[0])
        body = self._read_body()
        auth = self.headers.get("Authorization", "")
        ctype = self.headers.get("Content-Type", "")

        legacy = LEGACY_PATH.match(path)
        if legacy:
            lat, lon = float(legacy.group(1)), float(legacy.group(2))
            print(
                f"[{ts()}] LEGACY POST {path}\n"
                f"         lat={lat} lon={lon} auth={auth!r} "
                f"content-type={ctype!r} body_len={len(body)}"
            )
            self._json(200, {"status": "ok", "mode": "legacy", "lat": lat, "lon": lon})
            return

        if JWT_PATH.match(path):
            token = ""
            if auth.lower().startswith("bearer "):
                token = auth.split(" ", 1)[1].strip()
            claims = peek_jwt_payload(token) if token else None
            print(
                f"[{ts()}] JWT POST {path}\n"
                f"         auth_present={bool(token)} content-type={ctype!r} "
                f"body_len={len(body)}\n"
                f"         claims={claims}"
            )
            if not token:
                self._json(401, {"error": "A Bearer token is required."})
                return
            if claims is None:
                self._json(401, {"error": "Invalid token."})
                return
            self._json(
                200,
                {
                    "status": "ok",
                    "mode": "jwt",
                    "lat": claims.get("lat"),
                    "lon": claims.get("lon"),
                    "jti": claims.get("jti"),
                },
            )
            return

        print(f"[{ts()}] UNKNOWN POST {path}")
        self._json(404, {"error": "Not found", "hint": "POST /api/v2/gps or /api/v2/gps/{lat},{lon}"})

    def do_GET(self) -> None:
        self._json(
            200,
            {
                "service": "gps2rest-mock",
                "endpoints": [
                    "POST /api/v2/gps/{lat},{lon}",
                    "POST /api/v2/gps  (Bearer JWT with lat/lon/iat/exp/jti)",
                ],
            },
        )


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--host", default="0.0.0.0")
    parser.add_argument("--port", type=int, default=8080)
    args = parser.parse_args()

    httpd = ThreadingHTTPServer((args.host, args.port), Handler)
    print(f"Mock GPS ingest listening on http://{args.host}:{args.port}")
    print("Legacy: POST /api/v2/gps/<lat>,<lon>")
    print("JWT:    POST /api/v2/gps  with Authorization: Bearer ...")
    try:
        httpd.serve_forever()
    except KeyboardInterrupt:
        print("\nstopped")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
