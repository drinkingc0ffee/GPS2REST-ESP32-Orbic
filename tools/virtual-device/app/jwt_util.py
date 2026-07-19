"""Rayhunter / GPS2REST-ESP32 compatible JWT (PBKDF2 + HS256 over hex secret)."""

from __future__ import annotations

import base64
import hashlib
import hmac
import json
import re
import secrets
import time
from dataclasses import dataclass, field
from typing import Any, Dict, Optional

SALT = b"rayhunter_enhanced_default_salt_2024"
ITERS = 100_000
KEY_BYTES = 256
MAX_AGE = 30

_used_jtis: Dict[str, int] = {}


def derive_secret_hex(pin: str) -> str:
    key = hashlib.pbkdf2_hmac("sha256", pin.encode("ascii"), SALT, ITERS, dklen=KEY_BYTES)
    return key.hex()


def b64url_encode(data: bytes) -> str:
    return base64.urlsafe_b64encode(data).rstrip(b"=").decode("ascii")


def b64url_decode(segment: str) -> bytes:
    pad = "=" * (-len(segment) % 4)
    return base64.urlsafe_b64decode(segment + pad)


def _purge_jtis(now: int) -> None:
    expired = [j for j, exp in _used_jtis.items() if exp <= now]
    for j in expired:
        del _used_jtis[j]


def create_gps_token(secret_hex: str, lat: float, lon: float) -> str:
    now = int(time.time())
    header = {"alg": "HS256", "typ": "JWT"}
    payload = {
        "lat": lat,
        "lon": lon,
        "iat": now,
        "exp": now + MAX_AGE,
        "jti": secrets.token_hex(16),
    }
    h = b64url_encode(json.dumps(header, separators=(",", ":")).encode())
    p = b64url_encode(json.dumps(payload, separators=(",", ":")).encode())
    signing = f"{h}.{p}".encode("ascii")
    sig = b64url_encode(hmac.new(secret_hex.encode("ascii"), signing, hashlib.sha256).digest())
    return f"{h}.{p}.{sig}"


@dataclass
class VerifyResult:
    ok: bool = False
    error: str = ""
    claims: Dict[str, Any] = field(default_factory=dict)
    has_mode: bool = False
    mode: str = ""
    has_truncation: bool = False
    truncation_precision: int = 3
    has_noise_radius: bool = False
    noise_radius_meters: float = 111.0


def verify_bearer(authorization: Optional[str], secret_hex: str) -> VerifyResult:
    result = VerifyResult()
    if not authorization or not (
        authorization.startswith("Bearer ") or authorization.startswith("bearer ")
    ):
        result.error = "A Bearer token is required."
        return result
    token = authorization.split(" ", 1)[1].strip()
    parts = token.split(".")
    if len(parts) != 3:
        result.error = "Invalid token."
        return result
    h, p, sig = parts
    signing = f"{h}.{p}".encode("ascii")
    expected = b64url_encode(hmac.new(secret_hex.encode("ascii"), signing, hashlib.sha256).digest())
    if not hmac.compare_digest(expected, sig):
        result.error = "Invalid token."
        return result
    try:
        payload = json.loads(b64url_decode(p))
    except (ValueError, json.JSONDecodeError):
        result.error = "Invalid token."
        return result

    if "iat" not in payload or "exp" not in payload or "jti" not in payload:
        result.error = "Token lifetime is invalid."
        return result

    iat = int(payload["iat"])
    exp = int(payload["exp"])
    jti = str(payload["jti"])
    now = int(time.time())
    if iat > now or exp <= iat or (exp - iat) > MAX_AGE:
        result.error = "Token lifetime is invalid."
        return result
    if not jti or len(jti) > 128 or not re.fullmatch(r"[A-Za-z0-9_-]+", jti):
        result.error = "Invalid token ID claim."
        return result
    _purge_jtis(now)
    if jti in _used_jtis:
        result.error = "Token has already been used."
        return result
    _used_jtis[jti] = exp

    result.claims = payload
    if "mode" in payload:
        result.has_mode = True
        result.mode = str(payload["mode"])
    if "truncation_precision" in payload:
        result.has_truncation = True
        result.truncation_precision = int(payload["truncation_precision"])
    if "noise_radius_meters" in payload:
        result.has_noise_radius = True
        result.noise_radius_meters = float(payload["noise_radius_meters"])
    result.ok = True
    return result
