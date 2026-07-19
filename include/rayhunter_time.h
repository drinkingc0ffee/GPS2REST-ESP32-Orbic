#pragma once

#include <Arduino.h>

/// Follow Rayhunter's clock for JWT iat/exp (outbound GET /api/time only).
/// Does not push or set Orbic system time.
class RayhunterTime {
 public:
  /// Derive …/api/time from a GPS push URL (…/api/v2/gps).
  static String deriveTimeUrl(const String& gpsUrl);

  /// Effective time URL: configured override, or derived from gpsUrl.
  static String effectiveTimeUrl();

  /// Fetch Orbic "now" (prefer adjusted_time). Cached for configured TTL.
  /// Returns 0 on failure.
  static uint32_t fetchNowUnix();

  /// Drop cache (e.g. after HTTP 401 from Rayhunter).
  static void invalidateCache();

  static bool lastFetchOk();
  static uint32_t lastFetchedUnix();
  static const char* lastSource();  // "adjusted_time", "system_time", "cache", "none"
};
