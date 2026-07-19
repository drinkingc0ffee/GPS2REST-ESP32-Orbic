#!/usr/bin/env python3
"""
Mint a Rayhunter-compatible HS256 JWT for GPS2REST-ESP32 API tests.

Derives the HMAC key the same way as firmware:
  PBKDF2-HMAC-SHA256(pin, salt=rayhunter_enhanced_default_salt_2024, 100000 iters, 256 bytes)
then uses the lowercase hex string of that key as the HMAC secret (firmware behavior).

Examples:
  # Auth token for GET /location or GET /privacy/settings
  python3 tools/mint_jwt.py --pin 12345678

  # Privacy change token
  python3 tools/mint_jwt.py --pin 12345678 --mode truncate --truncation-precision 3

  # GPS payload token (lat/lon claims) — usually created by the device itself
  python3 tools/mint_jwt.py --pin 12345678 --lat 40.71 --lon -74.00
"""

from __future__ import annotations

import argparse
import base64
import hashlib
import hmac
import json
import secrets
import time

SALT = b"rayhunter_enhanced_default_salt_2024"
ITERS = 100_000
KEY_BYTES = 256
MAX_AGE = 30


def b64url(data: bytes) -> str:
    return base64.urlsafe_b64encode(data).rstrip(b"=").decode("ascii")


def derive_secret_hex(pin: str) -> str:
    key = hashlib.pbkdf2_hmac("sha256", pin.encode("ascii"), SALT, ITERS, dklen=KEY_BYTES)
    return key.hex()


def mint(pin: str, claims: dict) -> str:
    secret = derive_secret_hex(pin)  # hex string used as HMAC key bytes
    header = {"alg": "HS256", "typ": "JWT"}
    now = int(time.time())
    payload = {
        "iat": now,
        "exp": now + MAX_AGE,
        "jti": secrets.token_hex(16),
        **claims,
    }
    h = b64url(json.dumps(header, separators=(",", ":")).encode())
    p = b64url(json.dumps(payload, separators=(",", ":")).encode())
    signing_input = f"{h}.{p}".encode("ascii")
    sig = b64url(hmac.new(secret.encode("ascii"), signing_input, hashlib.sha256).digest())
    return f"{h}.{p}.{sig}"


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--pin", required=True, help="8-digit JWT PIN")
    ap.add_argument("--mode", help="privacy mode claim")
    ap.add_argument("--truncation-precision", type=int)
    ap.add_argument("--noise-radius-meters", type=float)
    ap.add_argument("--lat", type=float)
    ap.add_argument("--lon", type=float)
    args = ap.parse_args()

    if len(args.pin) != 8 or not args.pin.isdigit():
        raise SystemExit("PIN must be exactly 8 digits")

    claims: dict = {}
    if args.mode is not None:
        claims["mode"] = args.mode
    if args.truncation_precision is not None:
        claims["truncation_precision"] = args.truncation_precision
    if args.noise_radius_meters is not None:
        claims["noise_radius_meters"] = args.noise_radius_meters
    if args.lat is not None:
        claims["lat"] = args.lat
    if args.lon is not None:
        claims["lon"] = args.lon

    print(mint(args.pin, claims))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
