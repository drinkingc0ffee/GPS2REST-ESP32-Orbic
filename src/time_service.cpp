#include "time_service.h"

#include <sys/time.h>
#include <time.h>

#include "status_log.h"

namespace {
bool g_ready = false;
const char* g_source = "none";

// UTC civil date to Unix seconds; avoids local timezone/DST behavior of mktime.
uint32_t unixUtc(uint16_t year, uint8_t month, uint8_t day, uint8_t hour, uint8_t minute,
                 uint8_t second) {
  int y = year;
  const unsigned m = month;
  const unsigned d = day;
  y -= m <= 2;
  const int era = (y >= 0 ? y : y - 399) / 400;
  const unsigned yoe = static_cast<unsigned>(y - era * 400);
  const unsigned doy = (153 * (m + (m > 2 ? -3 : 9)) + 2) / 5 + d - 1;
  const unsigned doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
  const int64_t days = era * 146097 + static_cast<int>(doe) - 719468;
  return static_cast<uint32_t>(days * 86400LL + hour * 3600UL + minute * 60UL + second);
}
}  // namespace

void TimeService::begin() {
  const time_t now = time(nullptr);
  if (now >= 1700000000) {
    g_ready = true;
    g_source = "ntp_or_rtc";
  }
}

void TimeService::maybeSyncFromGps(uint16_t year, uint8_t month, uint8_t day, uint8_t hour,
                                   uint8_t minute, uint8_t second, uint32_t ageMs,
                                   bool fixValid) {
  if (!fixValid || ageMs > 3000 || year < 2024 || month < 1 || month > 12 || day < 1 ||
      day > 31 || hour > 23 || minute > 59 || second > 60) {
    return;
  }
  const uint32_t gpsUnix = unixUtc(year, month, day, hour, minute, second);
  const time_t systemNow = time(nullptr);
  const int64_t offset = static_cast<int64_t>(gpsUnix) - static_cast<int64_t>(systemNow);
  if (!g_ready || offset > 2 || offset < -2) {
    timeval tv{.tv_sec = static_cast<time_t>(gpsUnix), .tv_usec = 0};
    if (settimeofday(&tv, nullptr) != 0) return;
    StatusLog::note(String("Clock synced via GPS (offset ") + String(static_cast<long>(offset)) +
                    "s)");
  }
  g_ready = true;
  g_source = "gps";
}

bool TimeService::jwtReady() { return g_ready && time(nullptr) >= 1700000000; }

uint32_t TimeService::nowUnix() {
  return jwtReady() ? static_cast<uint32_t>(time(nullptr)) : 0;
}

const char* TimeService::source() { return g_source; }
