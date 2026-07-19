from __future__ import annotations

import math
import random
from dataclasses import dataclass
from typing import Any, Dict, List

EARTH_RADIUS_M = 6_371_000.0
MIN_NOISE = 10.0
MAX_NOISE = 5000.0

MODE_RANDOM_NOISE = "random_noise"
MODE_TRUNCATE = "truncate"
MODE_ORIGINAL = "original"


@dataclass
class GpsFix:
    latitude: float = 0.0
    longitude: float = 0.0
    valid: bool = False


def _truncation_label(precision: int) -> str:
    labels = {
        1: "~11 km accuracy",
        2: "~1.1 km accuracy",
        3: "~110 m accuracy",
        4: "~11 m accuracy",
        5: "~1.1 m accuracy",
        6: "~0.11 m accuracy",
    }
    return labels.get(precision, "~110 m accuracy")


def apply_random_noise(fix: GpsFix, radius_m: float) -> GpsFix:
    theta = random.random() * 2.0 * math.pi
    u = max(random.random(), 1e-12)
    r = -radius_m * math.log(1.0 - u)
    delta_lat = r * math.cos(theta)
    delta_lon = r * math.sin(theta)
    lat_off = delta_lat / EARTH_RADIUS_M * (180.0 / math.pi)
    lon_off = (
        delta_lon
        / (EARTH_RADIUS_M * math.cos(fix.latitude * math.pi / 180.0))
        * (180.0 / math.pi)
    )
    return GpsFix(fix.latitude + lat_off, fix.longitude + lon_off, True)


def truncate_coordinates(fix: GpsFix, precision: int) -> GpsFix:
    factor = 10.0**precision
    return GpsFix(
        math.floor(fix.latitude * factor) / factor,
        math.floor(fix.longitude * factor) / factor,
        True,
    )


def apply(fix: GpsFix, mode: str, truncation_precision: int, noise_radius_m: float) -> GpsFix:
    if not fix.valid:
        return fix
    if mode == MODE_RANDOM_NOISE:
        return apply_random_noise(fix, noise_radius_m)
    if mode == MODE_TRUNCATE:
        return truncate_coordinates(fix, truncation_precision)
    return GpsFix(fix.latitude, fix.longitude, True)


def mode_name(mode: str) -> str:
    return {
        MODE_RANDOM_NOISE: "Random Noise",
        MODE_TRUNCATE: "Truncate Coordinates",
        MODE_ORIGINAL: "Full Precision",
    }.get(mode, "Unknown")


def anonymization_label(mode: str) -> str:
    return {
        MODE_RANDOM_NOISE: "Better anonymization",
        MODE_TRUNCATE: "Good anonymization",
        MODE_ORIGINAL: "No anonymization",
    }.get(mode, "Unknown")


def setting_detail(mode: str, truncation_precision: int, noise_radius_m: float) -> str:
    if mode == MODE_RANDOM_NOISE:
        return f"~{int(noise_radius_m)}m"
    if mode == MODE_TRUNCATE:
        return _truncation_label(truncation_precision)
    if mode == MODE_ORIGINAL:
        return "The GPS device actual Location"
    return "Unknown"


def build_current(
    mode: str, truncation_precision: int, noise_radius_m: float
) -> Dict[str, Any]:
    return {
        "name": mode_name(mode),
        "label": anonymization_label(mode),
        "setting": setting_detail(mode, truncation_precision, noise_radius_m),
        "mode": mode,
        "truncation_precision": truncation_precision,
        "noise_radius_meters": noise_radius_m,
    }


def build_options() -> List[Dict[str, Any]]:
    return [
        {
            "mode": MODE_RANDOM_NOISE,
            "name": "Random Noise",
            "label": "Better anonymization",
            "parameters": {
                "noise_radius_meters": {
                    "type": "number",
                    "unit": "m",
                    "default": 111.0,
                    "min": MIN_NOISE,
                    "max": MAX_NOISE,
                }
            },
        },
        {
            "mode": MODE_TRUNCATE,
            "name": "Truncate Coordinates",
            "label": "Good anonymization",
            "parameters": {
                "truncation_precision": {
                    "type": "integer",
                    "default": 3,
                    "min": 1,
                    "max": 6,
                    "options": [
                        {"precision": p, "setting": _truncation_label(p)} for p in range(1, 7)
                    ],
                }
            },
        },
        {
            "mode": MODE_ORIGINAL,
            "name": "Full Precision",
            "label": "No anonymization",
            "setting": "The GPS device actual Location",
            "parameters": {},
        },
    ]
