#!/usr/bin/env bash
# Exercise pull location + privacy REST API on the ESP32.
# Usage: ./tools/test_privacy_api.sh <esp32-ip> [bearer-jwt]
set -euo pipefail

HOST="${1:-}"
TOKEN="${2:-}"
if [[ -z "$HOST" ]]; then
  echo "Usage: $0 <esp32-ip> [bearer-jwt]"
  exit 1
fi

BASE="http://${HOST}:8765"
AUTH=()
if [[ -n "$TOKEN" ]]; then
  AUTH=(-H "Authorization: Bearer ${TOKEN}")
fi

echo "== GET /privacy =="
curl -sS -i "${AUTH[@]}" "$BASE/privacy"
echo
echo

echo "== GET /privacy/settings =="
curl -sS -i "${AUTH[@]}" "$BASE/privacy/settings"
echo
echo

echo "== GET /location =="
curl -sS -i "${AUTH[@]}" "$BASE/location"
echo
echo

if [[ -z "$TOKEN" ]]; then
  echo "No JWT provided. If JWT is enabled on device, pass a Bearer token as arg 2."
  echo "If JWT is explicitly disabled, POST privacy with JSON:"
  echo "  curl -X POST -H 'Content-Type: application/json' \\"
  echo "    -d '{\"mode\":\"truncate\",\"truncation_precision\":3}' $BASE/privacy/settings"
fi
