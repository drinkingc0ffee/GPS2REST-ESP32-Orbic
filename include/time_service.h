#pragma once

#include <Arduino.h>

/// Trusted UTC for JWT timestamps. NTP remains usable when available; valid,
/// fresh GPS RMC UTC supplies an offline fallback for walled-garden networks.
class TimeService {
 public:
  static void begin();
  static void maybeSyncFromGps(uint16_t year, uint8_t month, uint8_t day, uint8_t hour,
                               uint8_t minute, uint8_t second, uint32_t ageMs, bool fixValid);
  static bool jwtReady();
  static uint32_t nowUnix();
  static const char* source();
};
