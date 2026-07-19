#include "rayhunter_time.h"

#include <HTTPClient.h>
#include <WiFi.h>
#include <ArduinoJson.h>

#include "configuration.h"
#include "gps2rest_debug.h"
#include "status_log.h"

namespace {
bool g_lastOk = false;
uint32_t g_cachedOrbicUnix = 0;
uint32_t g_cachedAtMillis = 0;
const char* g_lastSource = "none";

// Parse "2026-07-19T12:35:47.564604367-04:00" → unix seconds (UTC).
bool parseIso8601ToUnix(const String& value, uint32_t& outUnix) {
  if (value.length() < 19) return false;
  int year = 0, month = 0, day = 0, hour = 0, minute = 0, second = 0;
  if (sscanf(value.c_str(), "%d-%d-%dT%d:%d:%d", &year, &month, &day, &hour, &minute, &second) <
      6) {
    return false;
  }
  if (year < 2020 || month < 1 || month > 12 || day < 1 || day > 31 || hour > 23 || minute > 59 ||
      second > 60) {
    return false;
  }

  // Find timezone offset starting at the last + or - after the 'T'.
  int tzSign = 0;
  int tzHour = 0;
  int tzMin = 0;
  const int tPos = value.indexOf('T');
  int signPos = -1;
  for (int i = value.length() - 1; i > tPos; --i) {
    if (value[i] == '+' || value[i] == '-') {
      signPos = i;
      break;
    }
    if (value[i] == 'Z' || value[i] == 'z') {
      tzSign = 0;
      signPos = -2;  // UTC marker
      break;
    }
  }
  if (signPos >= 0) {
    tzSign = (value[signPos] == '-') ? -1 : 1;
    sscanf(value.c_str() + signPos + 1, "%d:%d", &tzHour, &tzMin);
  }

  int y = year;
  const unsigned m = static_cast<unsigned>(month);
  const unsigned d = static_cast<unsigned>(day);
  y -= m <= 2;
  const int era = (y >= 0 ? y : y - 399) / 400;
  const unsigned yoe = static_cast<unsigned>(y - era * 400);
  const unsigned doy = (153 * (m + (m > 2 ? -3 : 9)) + 2) / 5 + d - 1;
  const unsigned doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
  const int64_t days = era * 146097LL + static_cast<int>(doe) - 719468;
  int64_t unixLocal =
      days * 86400LL + hour * 3600LL + minute * 60LL + second;
  if (signPos >= 0) {
    unixLocal -= static_cast<int64_t>(tzSign) * (tzHour * 3600LL + tzMin * 60LL);
  }
  if (unixLocal < 1700000000LL) return false;
  outUnix = static_cast<uint32_t>(unixLocal);
  return true;
}

bool cacheFresh(uint32_t ttlSeconds) {
  if (g_cachedOrbicUnix == 0 || g_cachedAtMillis == 0) return false;
  const uint32_t ageMs = millis() - g_cachedAtMillis;
  return ageMs <= ttlSeconds * 1000UL;
}
}  // namespace

String RayhunterTime::deriveTimeUrl(const String& gpsUrl) {
  String url = gpsUrl;
  url.trim();
  while (url.endsWith("/")) url.remove(url.length() - 1);
  const int api = url.indexOf("/api/");
  if (api >= 0) {
    return url.substring(0, api) + "/api/time";
  }
  return url + "/api/time";
}

String RayhunterTime::effectiveTimeUrl() {
  const AppConfig& cfg = g_config.get();
  String configured = cfg.rayhunterTimeUrl;
  configured.trim();
  if (configured.length() > 0) return configured;
  return deriveTimeUrl(cfg.gpsUrl);
}

void RayhunterTime::invalidateCache() {
  g_cachedOrbicUnix = 0;
  g_cachedAtMillis = 0;
  g_lastSource = "none";
}

bool RayhunterTime::lastFetchOk() { return g_lastOk; }

uint32_t RayhunterTime::lastFetchedUnix() { return g_cachedOrbicUnix; }

const char* RayhunterTime::lastSource() { return g_lastSource; }

uint32_t RayhunterTime::fetchNowUnix() {
  const AppConfig& cfg = g_config.get();
  if (!cfg.rayhunterTimeSyncEnabled) {
    g_lastOk = false;
    g_lastSource = "disabled";
    return 0;
  }

  const uint32_t ttl = cfg.rayhunterTimeCacheSeconds < 5 ? 5 : cfg.rayhunterTimeCacheSeconds;
  if (cacheFresh(ttl)) {
    const uint32_t ageSec = (millis() - g_cachedAtMillis) / 1000UL;
    g_lastOk = true;
    g_lastSource = "cache";
    return g_cachedOrbicUnix + ageSec;
  }

  if (WiFi.status() != WL_CONNECTED) {
    g_lastOk = false;
    g_lastSource = "none";
    return 0;
  }

  const String url = effectiveTimeUrl();
  HTTPClient http;
  http.setTimeout(5000);
  if (!http.begin(url)) {
    StatusLog::note(String("TIME sync failed — http.begin ") + url);
    g_lastOk = false;
    g_lastSource = "none";
    return 0;
  }

  const int code = http.GET();
  const String body = http.getString();
  http.end();
  if (code < 200 || code >= 300) {
    StatusLog::note(String("TIME sync HTTP ") + String(code) + " from " + url);
    g_lastOk = false;
    g_lastSource = "none";
    return 0;
  }

  JsonDocument doc;
  if (deserializeJson(doc, body)) {
    StatusLog::note("TIME sync failed — bad JSON from /api/time");
    g_lastOk = false;
    g_lastSource = "none";
    return 0;
  }

  uint32_t parsed = 0;
  const char* source = "none";
  const char* adjusted = doc["adjusted_time"] | "";
  const char* system = doc["system_time"] | "";
  if (adjusted[0] && parseIso8601ToUnix(String(adjusted), parsed)) {
    source = "adjusted_time";
  } else if (system[0] && parseIso8601ToUnix(String(system), parsed)) {
    source = "system_time";
  } else {
    StatusLog::note("TIME sync failed — could not parse Rayhunter timestamps");
    g_lastOk = false;
    g_lastSource = "none";
    return 0;
  }

  g_cachedOrbicUnix = parsed;
  g_cachedAtMillis = millis();
  g_lastOk = true;
  g_lastSource = source;
  GPS2REST_DEBUG_PRINTF("[time] Rayhunter now=%u source=%s url=%s\n", static_cast<unsigned>(parsed),
                        source, url.c_str());
  return parsed;
}
