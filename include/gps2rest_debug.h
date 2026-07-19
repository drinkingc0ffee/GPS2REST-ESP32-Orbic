#pragma once

// Verbose JWT / provisioning diagnostics on Serial. Enabled only when the
// firmware is built with -DGPS2REST_DEBUG=1 (see platformio *-debug envs).
#if defined(GPS2REST_DEBUG) && GPS2REST_DEBUG
#define GPS2REST_DEBUG_PRINTLN(msg) \
  do {                              \
    Serial.println(msg);            \
  } while (0)
#define GPS2REST_DEBUG_PRINTF(...) \
  do {                             \
    Serial.printf(__VA_ARGS__);    \
  } while (0)
#else
#define GPS2REST_DEBUG_PRINTLN(msg) \
  do {                              \
  } while (0)
#define GPS2REST_DEBUG_PRINTF(...) \
  do {                             \
  } while (0)
#endif
