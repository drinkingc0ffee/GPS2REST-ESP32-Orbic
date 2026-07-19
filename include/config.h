#pragma once

#if __has_include("secrets.h")
#include "secrets.h"
#endif

// ---------------------------------------------------------------------------
// Hardware: UART GPS module (e.g. NEO-6M / NEO-7M / NEO-M8N)
// Wire GPS TX -> ESP32 RX, GPS RX -> ESP32 TX, common GND, 3.3V (or 5V if module needs it)
//
// HW-466AB ESP32-C3 SuperMini: USB-C is native USB CDC (Serial). GPS uses UART1 on
// GPIO4/GPIO5 so console + GPS can run together. Avoid GPIO8 (LED/strap) and GPIO9 (BOOT).
// Classic ESP32 (esp32dev): UART2 on GPIO16/GPIO17.
// ---------------------------------------------------------------------------
#if defined(BOARD_ESP32C3_SUPERMINI)
#ifndef GPS_UART_NUM
#define GPS_UART_NUM 1
#endif
#ifndef GPS_RX_PIN
#define GPS_RX_PIN 4  // SuperMini: ESP32 receives from GPS TX
#endif
#ifndef GPS_TX_PIN
#define GPS_TX_PIN 5  // SuperMini: ESP32 transmits to GPS RX (optional)
#endif
#else
#ifndef GPS_UART_NUM
#define GPS_UART_NUM 2
#endif
#ifndef GPS_RX_PIN
#define GPS_RX_PIN 16  // classic ESP32 receives from GPS TX
#endif
#ifndef GPS_TX_PIN
#define GPS_TX_PIN 17  // classic ESP32 transmits to GPS RX
#endif
#endif
#ifndef GPS_BAUD
#define GPS_BAUD 9600
#endif

// Network / REST tests without a physical GPS module:
// build with -DFAKE_GPS_FIX=1 (see platformio env esp32dev-nettest).
#ifndef FAKE_GPS_LAT
#define FAKE_GPS_LAT 40.7128
#endif
#ifndef FAKE_GPS_LON
#define FAKE_GPS_LON -74.0060
#endif

// Local REST API (pull location + privacy settings)
#ifndef HTTP_API_PORT
#define HTTP_API_PORT 8765
#endif
// Back-compat alias
#ifndef PRIVACY_HTTP_PORT
#define PRIVACY_HTTP_PORT HTTP_API_PORT
#endif

// Transport defaults (override via NVS / secrets.h)
#ifndef DEFAULT_WIFI_SSID
#define DEFAULT_WIFI_SSID "rayhunter"
#endif
#ifndef DEFAULT_WIFI_PASSWORD
#define DEFAULT_WIFI_PASSWORD "rayhunter"
#endif
#ifndef DEFAULT_GPS_URL
#define DEFAULT_GPS_URL "http://192.168.1.1:8080/api/v2/gps"
#endif
#ifndef DEFAULT_FREQUENCY_SECONDS
#define DEFAULT_FREQUENCY_SECONDS 15
#endif

// Mode 1: device listens and answers location requests
#ifndef DEFAULT_PULL_ENABLED
#define DEFAULT_PULL_ENABLED 1
#endif
// Mode 2: device pushes location to a configured host
#ifndef DEFAULT_PUSH_ENABLED
#define DEFAULT_PUSH_ENABLED 1
#endif
// JWT for push/pull defaults ON. Runtime disable via USB config app / serial (JWT_ENABLE 0).
#ifndef DEFAULT_JWT_PIN
#define DEFAULT_JWT_PIN ""
#endif

#define PRIVACY_MODE_RANDOM_NOISE "random_noise"
#define PRIVACY_MODE_TRUNCATE "truncate"
#define PRIVACY_MODE_ORIGINAL "original"

#define DEFAULT_PRIVACY_MODE PRIVACY_MODE_RANDOM_NOISE
#define DEFAULT_TRUNCATION_PRECISION 3
#define DEFAULT_NOISE_RADIUS_METERS 111.0
#define MIN_NOISE_RADIUS_METERS 10.0
#define MAX_NOISE_RADIUS_METERS 5000.0

#define JWT_SALT "rayhunter_enhanced_default_salt_2024"
#define JWT_PBKDF2_ITERATIONS 100000
#define JWT_KEY_BYTES 256
#define JWT_MAX_TOKEN_AGE_SECONDS 30

// Orbic fork defaults: follow Rayhunter clock for push JWT iat/exp.
#ifndef DEFAULT_RAYHUNTER_TIME_SYNC
#define DEFAULT_RAYHUNTER_TIME_SYNC 1
#endif
#ifndef DEFAULT_RAYHUNTER_TIME_URL
#define DEFAULT_RAYHUNTER_TIME_URL ""  // empty → derive …/api/time from GPS URL
#endif
#ifndef DEFAULT_RAYHUNTER_TIME_CACHE_SECONDS
#define DEFAULT_RAYHUNTER_TIME_CACHE_SECONDS 45
#endif
#ifndef DEFAULT_RAYHUNTER_TIME_LATENCY_MARGIN_SECONDS
#define DEFAULT_RAYHUNTER_TIME_LATENCY_MARGIN_SECONDS 2
#endif
