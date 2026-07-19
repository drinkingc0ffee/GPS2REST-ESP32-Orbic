#!/usr/bin/env bash
# Copy PlatformIO build outputs into tools/gps2rest-config/firmware/ for bundling.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../../.." && pwd)"
FW_DIR="$(cd "$(dirname "$0")/.." && pwd)/firmware"
PIO="${PIO:-pio}"
BOOT_APP0="${BOOT_APP0:-$HOME/.platformio/packages/framework-arduinoespressif32/tools/partitions/boot_app0.bin}"

if [[ ! -f "$BOOT_APP0" ]]; then
  echo "Missing boot_app0.bin at: $BOOT_APP0" >&2
  echo "Install PlatformIO / Arduino-ESP32 framework first." >&2
  exit 1
fi

mkdir -p "$FW_DIR/esp32c3-supermini" "$FW_DIR/esp32dev"

echo "Building firmware with PlatformIO..."
(cd "$ROOT" && "$PIO" run -e esp32c3-supermini -e esp32dev)

for env in esp32c3-supermini esp32dev; do
  src="$ROOT/.pio/build/$env"
  dst="$FW_DIR/$env"
  cp -f "$src/bootloader.bin" "$dst/"
  cp -f "$src/partitions.bin" "$dst/"
  cp -f "$src/firmware.bin" "$dst/"
  cp -f "$BOOT_APP0" "$dst/boot_app0.bin"
  echo "Synced $env -> $dst"
done

echo "Done. Rebuild the config app to pick up new images:"
echo "  cd tools/gps2rest-config && cargo build --release"
