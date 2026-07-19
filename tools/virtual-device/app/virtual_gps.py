"""Simulated GPS module: slowly walks a path and can emit NMEA sentences."""

from __future__ import annotations

import math
import threading
import time
from dataclasses import dataclass

from privacy import GpsFix


@dataclass
class NmeaSnapshot:
    latitude: float
    longitude: float
    gprmc: str
    gpgga: str


def _nmea_checksum(body: str) -> str:
    csum = 0
    for ch in body:
        csum ^= ord(ch)
    return f"{csum:02X}"


def _fmt_lat(lat: float) -> tuple[str, str]:
    hemi = "N" if lat >= 0 else "S"
    lat = abs(lat)
    deg = int(lat)
    minutes = (lat - deg) * 60.0
    return f"{deg:02d}{minutes:07.4f}", hemi


def _fmt_lon(lon: float) -> tuple[str, str]:
    hemi = "E" if lon >= 0 else "W"
    lon = abs(lon)
    deg = int(lon)
    minutes = (lon - deg) * 60.0
    return f"{deg:03d}{minutes:07.4f}", hemi


class VirtualGps:
    def __init__(
        self,
        lat: float,
        lon: float,
        speed_mps: float = 2.5,
        tick_seconds: float = 1.0,
    ) -> None:
        self._lat = lat
        self._lon = lon
        self._speed_mps = speed_mps
        self._tick = tick_seconds
        self._heading_rad = 0.0
        self._lock = threading.Lock()
        self._stop = threading.Event()
        self._thread: threading.Thread | None = None
        self._fix_count = 0

    def start(self) -> None:
        if self._thread and self._thread.is_alive():
            return
        self._stop.clear()
        self._thread = threading.Thread(target=self._run, name="virtual-gps", daemon=True)
        self._thread.start()

    def stop(self) -> None:
        self._stop.set()
        if self._thread:
            self._thread.join(timeout=2.0)

    def latest_fix(self) -> GpsFix:
        with self._lock:
            return GpsFix(self._lat, self._lon, True)

    def latest_nmea(self) -> NmeaSnapshot:
        with self._lock:
            lat, lon = self._lat, self._lon
        return self._build_nmea(lat, lon)

    def _run(self) -> None:
        # Gentle curved walk so lat/lon change over time (visible in push/pull tests).
        while not self._stop.wait(self._tick):
            with self._lock:
                self._heading_rad += 0.05
                dist = self._speed_mps * self._tick
                d_lat = (dist * math.cos(self._heading_rad)) / 111_320.0
                d_lon = (dist * math.sin(self._heading_rad)) / (
                    111_320.0 * max(math.cos(math.radians(self._lat)), 0.2)
                )
                self._lat += d_lat
                self._lon += d_lon
                self._fix_count += 1

    def _build_nmea(self, lat: float, lon: float) -> NmeaSnapshot:
        now = time.gmtime()
        t = time.strftime("%H%M%S.00", now)
        d = time.strftime("%d%m%y", now)
        lat_s, ns = _fmt_lat(lat)
        lon_s, ew = _fmt_lon(lon)
        rmc_body = f"GPRMC,{t},A,{lat_s},{ns},{lon_s},{ew},0.5,0.0,{d},,,A"
        gga_body = f"GPGGA,{t},{lat_s},{ns},{lon_s},{ew},1,08,1.0,10.0,M,0.0,M,,"
        return NmeaSnapshot(
            latitude=lat,
            longitude=lon,
            gprmc=f"${rmc_body}*{_nmea_checksum(rmc_body)}",
            gpgga=f"${gga_body}*{_nmea_checksum(gga_body)}",
        )
