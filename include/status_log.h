#pragma once

#include <Arduino.h>

#include "privacy.h"

// In-memory activity log for push/pull visibility (Android-style status feed).
class StatusLog {
 public:
  static constexpr size_t kMaxLines = 24;

  struct LastPush {
    bool attempted = false;
    bool ok = false;
    int httpCode = 0;
    double lat = 0;
    double lon = 0;
    String url;
    String detail;
    String privacyMode;
    bool usedJwt = false;
    uint32_t millisAt = 0;
    uint32_t unixAt = 0;
  };

  static void note(const String& message);
  static void notePushSuccess(double lat, double lon, const String& url, int httpCode,
                              const String& body, const String& privacyMode, bool usedJwt);
  static void notePushFailure(double lat, double lon, const String& url, int httpCode,
                              const String& detail, const String& privacyMode, bool usedJwt);
  static void setLatestFix(const GpsFix& fix);
  static GpsFix latestFix();

  static size_t lineCount();
  static String lineAt(size_t newestIndex);  // 0 = newest
  static const LastPush& lastPush();
  static void buildJson(String& out, const GpsFix& latestRaw, bool wifiConnected,
                        const String& wifiIp);
};
