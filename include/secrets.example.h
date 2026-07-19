#pragma once

// Copy to secrets.h (gitignored) and override defaults from config.h before first flash.

// WiFi
// #define DEFAULT_WIFI_SSID "your-ssid"
// #define DEFAULT_WIFI_PASSWORD "your-password"

// Mode 2 — push location to a host (tools/mock_gps_server.py for local tests)
// #define DEFAULT_PUSH_ENABLED 1
// #define DEFAULT_GPS_URL "http://192.168.x.x:8080/api/v2/gps"
// #define DEFAULT_FREQUENCY_SECONDS 15

// Mode 1 — listen for location requests on HTTP_API_PORT (default 8765)
// #define DEFAULT_PULL_ENABLED 1

// Push and pull JWT policies are independently ON by default. Provision /
// disable ONLY over USB serial (or the GPS2REST desktop config app):
//   SET_PUSH_JWT_SECRET <512-hex> / SET_PULL_JWT_SECRET <512-hex>
//   SET_PUSH_JWT_PIN 12345678 / SET_PULL_JWT_PIN 87654321 (legacy, slow derive)
//   CLEAR_PUSH_JWT / CLEAR_PULL_JWT
//   JWT_PUSH_ENABLE 0|1 / JWT_PULL_ENABLE 0|1
//   STATUS
// Do not embed DEFAULT_JWT_PIN in production firmware images.
