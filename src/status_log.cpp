#include "status_log.h"

#include <ArduinoJson.h>
#include <WiFi.h>
#include <time.h>

#include "configuration.h"
#include "jwt_manager.h"

namespace {
String lines[StatusLog::kMaxLines];
size_t lineWrite = 0;
size_t lineCount_ = 0;
StatusLog::LastPush lastPush_;
GpsFix latestFix_;

uint32_t unixNow() {
  time_t t = time(nullptr);
  if (t < 1700000000) return 0;
  return static_cast<uint32_t>(t);
}

String formatTs() {
  const uint32_t u = unixNow();
  if (u == 0) {
    char buf[24];
    snprintf(buf, sizeof(buf), "t+%lus", static_cast<unsigned long>(millis() / 1000UL));
    return String(buf);
  }
  time_t tt = static_cast<time_t>(u);
  struct tm tm;
  gmtime_r(&tt, &tm);
  char buf[32];
  strftime(buf, sizeof(buf), "%H:%M:%S", &tm);
  return String(buf);
}

void pushLine(const String& msg) {
  const String line = "[" + formatTs() + "] " + msg;
  lines[lineWrite] = line;
  lineWrite = (lineWrite + 1) % StatusLog::kMaxLines;
  if (lineCount_ < StatusLog::kMaxLines) lineCount_++;
  Serial.println(line);
}
}  // namespace

void StatusLog::note(const String& message) { pushLine(message); }

void StatusLog::setLatestFix(const GpsFix& fix) { latestFix_ = fix; }

GpsFix StatusLog::latestFix() { return latestFix_; }

void StatusLog::notePushSuccess(double lat, double lon, const String& url, int httpCode,
                                const String& body, const String& privacyMode, bool usedJwt) {
  lastPush_.attempted = true;
  lastPush_.ok = true;
  lastPush_.httpCode = httpCode;
  lastPush_.lat = lat;
  lastPush_.lon = lon;
  lastPush_.url = url;
  lastPush_.detail = body;
  lastPush_.privacyMode = privacyMode;
  lastPush_.usedJwt = usedJwt;
  lastPush_.millisAt = millis();
  lastPush_.unixAt = unixNow();

  String msg = "PUSH OK ";
  msg += String(httpCode);
  msg += " lat=";
  msg += String(lat, 6);
  msg += " lon=";
  msg += String(lon, 6);
  msg += " jwt=";
  msg += usedJwt ? "on" : "off";
  if (body.length()) {
    msg += " resp=";
    msg += body.substring(0, 80);
  }
  pushLine(msg);
}

void StatusLog::notePushFailure(double lat, double lon, const String& url, int httpCode,
                                const String& detail, const String& privacyMode, bool usedJwt) {
  lastPush_.attempted = true;
  lastPush_.ok = false;
  lastPush_.httpCode = httpCode;
  lastPush_.lat = lat;
  lastPush_.lon = lon;
  lastPush_.url = url;
  lastPush_.detail = detail;
  lastPush_.privacyMode = privacyMode;
  lastPush_.usedJwt = usedJwt;
  lastPush_.millisAt = millis();
  lastPush_.unixAt = unixNow();

  String msg = "PUSH FAIL ";
  msg += String(httpCode);
  msg += " lat=";
  msg += String(lat, 6);
  msg += " lon=";
  msg += String(lon, 6);
  msg += " ";
  msg += detail.substring(0, 100);
  pushLine(msg);
}

size_t StatusLog::lineCount() { return lineCount_; }

String StatusLog::lineAt(size_t newestIndex) {
  if (newestIndex >= lineCount_) return "";
  const size_t idx = (lineWrite + StatusLog::kMaxLines - 1 - newestIndex) % StatusLog::kMaxLines;
  return lines[idx];
}

const StatusLog::LastPush& StatusLog::lastPush() { return lastPush_; }

void StatusLog::buildJson(String& out, const GpsFix& latestRaw, bool wifiConnected,
                          const String& wifiIp) {
  const AppConfig& cfg = g_config.get();
  JsonDocument doc;
  doc["wifi_connected"] = wifiConnected;
  doc["wifi_ip"] = wifiIp;
  doc["push_enabled"] = cfg.pushEnabled;
  doc["pull_enabled"] = cfg.pullEnabled;
  doc["gps_url"] = cfg.gpsUrl;
  doc["frequency_seconds"] = cfg.frequencySeconds;
  doc["privacy_mode"] = cfg.privacyMode;
  doc["push_jwt_enabled"] = cfg.pushJwtEnabled;
  doc["pull_jwt_enabled"] = cfg.pullJwtEnabled;
  doc["push_jwt_pin_configured"] =
      Configuration::isValidSecretHex(cfg.pushJwtSecretHex) ||
      Configuration::isValidPin(cfg.pushJwtPin);
  doc["pull_jwt_pin_configured"] =
      Configuration::isValidSecretHex(cfg.pullJwtSecretHex) ||
      Configuration::isValidPin(cfg.pullJwtPin);
  doc["push_jwt_secret_ready"] = JwtManager::hasSecret(JwtPurpose::Push);
  doc["pull_jwt_secret_ready"] = JwtManager::hasSecret(JwtPurpose::Pull);
  doc["gps_fix_valid"] = latestRaw.valid;
  if (latestRaw.valid) {
    doc["gps_raw_lat"] = latestRaw.latitude;
    doc["gps_raw_lon"] = latestRaw.longitude;
  }

  JsonObject lp = doc["last_push"].to<JsonObject>();
  lp["attempted"] = lastPush_.attempted;
  lp["ok"] = lastPush_.ok;
  lp["http_code"] = lastPush_.httpCode;
  lp["lat"] = lastPush_.lat;
  lp["lon"] = lastPush_.lon;
  lp["url"] = lastPush_.url;
  lp["detail"] = lastPush_.detail;
  lp["privacy_mode"] = lastPush_.privacyMode;
  lp["jwt"] = lastPush_.usedJwt;
  lp["age_ms"] = lastPush_.attempted ? (millis() - lastPush_.millisAt) : 0;
  lp["unix"] = lastPush_.unixAt;

  JsonArray log = doc["log"].to<JsonArray>();
  for (size_t i = 0; i < lineCount_; ++i) {
    log.add(lineAt(i));
  }

  serializeJson(doc, out);
}
