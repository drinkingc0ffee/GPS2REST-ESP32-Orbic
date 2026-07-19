#!/usr/bin/env python3
"""
Read GPS UART smoke-test serial output and print N location reports with timestamps.

Usage:
  python3 monitor_fixes.py [--port /dev/cu.usbmodem14301] [--count 20] [--baud 115200]
"""

from __future__ import annotations

import argparse
import re
import sys
import time
from datetime import datetime, timezone

import serial

FIX_RE = re.compile(
    r"FIX\s+lat=(-?\d+\.\d+)\s+lon=(-?\d+\.\d+)(?:\s+sats=(\d+))?",
    re.IGNORECASE,
)
# $GNRMC / $GPRMC with valid fix (status A)
RMC_RE = re.compile(
    r"\$GN?RMC,\d+\.\d+,A,(\d{2})(\d{2}\.\d+),([NS]),(\d{3})(\d{2}\.\d+),([EW])",
    re.IGNORECASE,
)


def dm_to_deg(deg: str, minutes: str, hemi: str) -> float:
    value = int(deg) + float(minutes) / 60.0
    if hemi in ("S", "W"):
        value = -value
    return value


def ts() -> str:
    return datetime.now(timezone.utc).strftime("%Y-%m-%d %H:%M:%S.%f")[:-3] + "Z"


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--port", default="/dev/cu.usbmodem14301")
    ap.add_argument("--baud", type=int, default=115200)
    ap.add_argument("--count", type=int, default=20)
    ap.add_argument(
        "--source",
        choices=("fix", "rmc", "any"),
        default="any",
        help="Prefer smoke-test FIX lines, RMC NMEA, or either (default: any)",
    )
    args = ap.parse_args()

    print(f"[{ts()}] Opening {args.port} @ {args.baud}", flush=True)
    print(f"[{ts()}] Collecting {args.count} location reports...", flush=True)

    ser = serial.Serial(args.port, args.baud, timeout=0.5)
    time.sleep(0.2)
    ser.reset_input_buffer()

    buf = ""
    n = 0
    last_key = None
    try:
        while n < args.count:
            chunk = ser.read(256)
            if not chunk:
                continue
            buf += chunk.decode("utf-8", errors="replace")
            while "\n" in buf:
                line, buf = buf.split("\n", 1)
                line = line.strip()
                if not line:
                    continue

                lat = lon = None
                sats = None
                kind = None

                if args.source in ("fix", "any"):
                    m = FIX_RE.search(line)
                    if m:
                        lat, lon = float(m.group(1)), float(m.group(2))
                        sats = m.group(3)
                        kind = "FIX"

                if lat is None and args.source in ("rmc", "any"):
                    m = RMC_RE.search(line)
                    if m:
                        lat = dm_to_deg(m.group(1), m.group(2), m.group(3))
                        lon = dm_to_deg(m.group(4), m.group(5), m.group(6))
                        kind = "RMC"

                if lat is None:
                    continue

                key = (round(lat, 6), round(lon, 6), kind)
                # Count every parsed report (1 Hz RMC); still skip exact duplicate lines
                if key == last_key and kind == "FIX":
                    # FIX status repeats every 5s with same coords — still count if user wants volume
                    pass
                last_key = key
                n += 1
                sats_s = f" sats={sats}" if sats else ""
                print(
                    f"[{ts()}] #{n:02d}/{args.count} {kind} lat={lat:.6f} lon={lon:.6f}{sats_s}",
                    flush=True,
                )
    except KeyboardInterrupt:
        print(f"\n[{ts()}] Interrupted after {n} reports", flush=True)
        return 130
    finally:
        ser.close()

    print(f"[{ts()}] Done — {n} location reports.", flush=True)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
