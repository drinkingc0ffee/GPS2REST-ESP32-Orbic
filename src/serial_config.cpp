#include "serial_config.h"

#include <WiFi.h>

#include "config.h"
#include "configuration.h"
#include "jwt_manager.h"
#include "privacy.h"
#include "rayhunter_time.h"
#include "status_log.h"
#include "wifi_service.h"

namespace {
String lineBuf;
// Host-derived secret may be assembled in chunks (USB CDC is happier with short lines).
String pushJwtSecretAcc;
String pullJwtSecretAcc;

String trimCopy(String s) {
  s.trim();
  return s;
}

String argAfterCommand(const String& line) {
  const int sp = line.indexOf(' ');
  if (sp < 0) return "";
  return trimCopy(line.substring(sp + 1));
}

bool parse01(const String& v, bool& out) {
  if (v == "0") {
    out = false;
    return true;
  }
  if (v == "1") {
    out = true;
    return true;
  }
  return false;
}

const char* wifiAuthLabel(wifi_auth_mode_t mode) {
  switch (mode) {
    case WIFI_AUTH_OPEN:
      return "OPEN";
    case WIFI_AUTH_WEP:
      return "WEP";
    case WIFI_AUTH_WPA_PSK:
      return "WPA";
    case WIFI_AUTH_WPA2_PSK:
      return "WPA2";
    case WIFI_AUTH_WPA_WPA2_PSK:
      return "WPA/WPA2";
    case WIFI_AUTH_WPA2_ENTERPRISE:
      return "WPA2-Enterprise";
    case WIFI_AUTH_WPA3_PSK:
      return "WPA3";
    case WIFI_AUTH_WPA2_WPA3_PSK:
      return "WPA2/WPA3";
    default:
      return "OTHER";
  }
}

void emitWifiScanResults(int n) {
  if (n < 0) {
    Serial.println(F("count=0"));
    Serial.println(F("error=scan_failed"));
    return;
  }
  Serial.printf("count=%d\n", n);
  Serial.println(F("band=2.4GHz"));
  Serial.println(F("note=ESP32-C3 only sees 2.4 GHz Wi-Fi (not 5 GHz)"));
  for (int i = 0; i < n; i++) {
    String ssid = WiFi.SSID(i);
    ssid.replace('\n', ' ');
    ssid.replace('\r', ' ');
    if (ssid.isEmpty()) {
      ssid = "(hidden)";
    }
    const wifi_auth_mode_t auth = WiFi.encryptionType(i);
    const int secure = (auth != WIFI_AUTH_OPEN) ? 1 : 0;
    const int32_t channel = WiFi.channel(i);
    // ssid is last so it may contain ';' without breaking earlier fields.
    Serial.printf("idx=%d;rssi=%d;secure=%d;auth=%s;ch=%d;ssid=%s\n", i, WiFi.RSSI(i), secure,
                  wifiAuthLabel(auth), static_cast<int>(channel), ssid.c_str());
  }
}

int runWifiScan(const char* targetSsid) {
  // Longer per-channel dwell + hidden SSIDs improves discovery on busy 2.4 GHz.
  // channel=0 scans all 2.4 GHz channels. ESP32-C3 cannot see 5 GHz APs at all.
  return WiFi.scanNetworks(/*async=*/false, /*show_hidden=*/true, /*passive=*/false,
                           /*max_ms_per_chan=*/500, /*channel=*/0, targetSsid);
}

void printWifiScan(const String& targetSsid) {
  // Blocking scan; config app uses a longer USB timeout.
  WiFi.mode(WIFI_STA);
  WiFi.setSleep(false);
  WiFi.disconnect(false /*wifioff*/, false /*eraseap*/);
  delay(250);

  const char* filter = targetSsid.length() ? targetSsid.c_str() : nullptr;
  int n = runWifiScan(filter);
  if (n == 0) {
    delay(500);
    n = runWifiScan(filter);
  }

  Serial.println(F("BEGIN_WIFI_SCAN"));
  emitWifiScanResults(n);
  Serial.println(F("END_WIFI_SCAN"));
  WiFi.scanDelete();
  // Resume joining the configured network after the scan.
  wifiRequestReconnect();
}

void printHelp() {
  Serial.println(F("USB config (desktop app / serial):"));
  Serial.println(F("  HELP | STATUS | REBOOT"));
  Serial.println(F("  WIFI_SCAN | WIFI_SCAN_SSID <name> | WIFI_RECONNECT"));
  Serial.println(F("  SET_WIFI_SSID <ssid>"));
  Serial.println(F("  SET_WIFI_PASS <password>"));
  Serial.println(F("  SET_IP_DHCP"));
  Serial.println(F("  SET_IP_STATIC <ip> <gateway> <netmask> [dns]"));
  Serial.println(F("  SET_PUSH 0|1 | SET_PULL 0|1"));
  Serial.println(F("  SET_GPS_URL <url> | SET_FREQ <seconds>"));
  Serial.println(F("  SET_PRIVACY_MODE random_noise|truncate|original"));
  Serial.println(F("  SET_TRUNCATION <1-6> | SET_NOISE_RADIUS <meters>"));
  Serial.println(F("  SET_PUSH_JWT_SECRET <512-hex> | SET_PULL_JWT_SECRET <512-hex>"));
  Serial.println(F("  SET_<PUSH|PULL>_JWT_SECRET_BEGIN|APPEND <hex>|COMMIT"));
  Serial.println(F("  SET_<PUSH|PULL>_JWT_PIN <8-digits> | CLEAR_<PUSH|PULL>_JWT"));
  Serial.println(F("  JWT_PUSH_ENABLE 0|1 | JWT_PULL_ENABLE 0|1"));
  Serial.println(F("  RAYHUNTER_TIME_SYNC 0|1"));
  Serial.println(F("  SET_RAYHUNTER_TIME_URL <url|clear>"));
  Serial.println(F("  SET_RAYHUNTER_TIME_CACHE <seconds>"));
  Serial.println(F("  SET_RAYHUNTER_TIME_MARGIN <seconds>"));
  Serial.println(F("  Legacy shared JWT commands remain available and update both roles."));
}

void printStatus() {
  const AppConfig& cfg = g_config.get();
  const GpsFix fix = StatusLog::latestFix();
  const StatusLog::LastPush& lp = StatusLog::lastPush();
  const bool wifiOk = WiFi.status() == WL_CONNECTED;

  Serial.println(F("BEGIN_STATUS"));
  Serial.printf("wifi_ssid=%s\n", cfg.wifiSsid.c_str());
  Serial.printf("wifi_pass_set=%d\n", cfg.wifiPassword.length() > 0 ? 1 : 0);
  Serial.printf("wifi_connected=%d\n", wifiOk ? 1 : 0);
  Serial.printf("wifi_status=%s\n", wifiStatusText());
  Serial.printf("wifi_ip=%s\n", wifiOk ? WiFi.localIP().toString().c_str() : "");
  Serial.printf("ip_mode=%s\n", cfg.wifiDhcp ? "dhcp" : "static");
  Serial.printf("static_ip=%s\n", cfg.wifiStaticIp.c_str());
  Serial.printf("static_gateway=%s\n", cfg.wifiGateway.c_str());
  Serial.printf("static_netmask=%s\n", cfg.wifiNetmask.c_str());
  Serial.printf("static_dns=%s\n", cfg.wifiDns.c_str());
  Serial.printf("push=%d\n", cfg.pushEnabled ? 1 : 0);
  Serial.printf("pull=%d\n", cfg.pullEnabled ? 1 : 0);
  Serial.printf("gps_url=%s\n", cfg.gpsUrl.c_str());
  Serial.printf("frequency_s=%u\n", static_cast<unsigned>(cfg.frequencySeconds));
  Serial.printf("rayhunter_time_sync=%d\n", cfg.rayhunterTimeSyncEnabled ? 1 : 0);
  Serial.printf("rayhunter_time_url=%s\n", cfg.rayhunterTimeUrl.c_str());
  Serial.printf("rayhunter_time_url_effective=%s\n", RayhunterTime::effectiveTimeUrl().c_str());
  Serial.printf("rayhunter_time_cache_s=%u\n",
                static_cast<unsigned>(cfg.rayhunterTimeCacheSeconds));
  Serial.printf("rayhunter_time_margin_s=%u\n",
                static_cast<unsigned>(cfg.rayhunterTimeLatencyMarginSeconds));
  Serial.printf("rayhunter_time_last_ok=%d\n", RayhunterTime::lastFetchOk() ? 1 : 0);
  Serial.printf("rayhunter_time_last_unix=%u\n",
                static_cast<unsigned>(RayhunterTime::lastFetchedUnix()));
  Serial.printf("rayhunter_time_last_source=%s\n", RayhunterTime::lastSource());
  Serial.printf("privacy_mode=%s\n", cfg.privacyMode.c_str());
  Serial.printf("truncation_precision=%d\n", cfg.truncationPrecision);
  Serial.printf("noise_radius_m=%.1f\n", cfg.noiseRadiusMeters);
  Serial.printf("push_jwt_enabled=%d\n", cfg.pushJwtEnabled ? 1 : 0);
  Serial.printf("pull_jwt_enabled=%d\n", cfg.pullJwtEnabled ? 1 : 0);
  Serial.printf("push_jwt_pin_configured=%d\n",
                (Configuration::isValidSecretHex(cfg.pushJwtSecretHex) ||
                 Configuration::isValidPin(cfg.pushJwtPin))
                    ? 1
                    : 0);
  Serial.printf("pull_jwt_pin_configured=%d\n",
                (Configuration::isValidSecretHex(cfg.pullJwtSecretHex) ||
                 Configuration::isValidPin(cfg.pullJwtPin))
                    ? 1
                    : 0);
  Serial.printf("push_jwt_secret_ready=%d\n", JwtManager::hasSecret(JwtPurpose::Push) ? 1 : 0);
  Serial.printf("pull_jwt_secret_ready=%d\n", JwtManager::hasSecret(JwtPurpose::Pull) ? 1 : 0);
  // Compatibility for older configuration apps. A legacy shared policy is only
  // reported as enabled/ready when both independent directions agree.
  const bool sharedEnabled = cfg.pushJwtEnabled && cfg.pullJwtEnabled;
  const bool sharedPinConfigured =
      (Configuration::isValidSecretHex(cfg.pushJwtSecretHex) ||
       Configuration::isValidPin(cfg.pushJwtPin)) &&
      (Configuration::isValidSecretHex(cfg.pullJwtSecretHex) ||
       Configuration::isValidPin(cfg.pullJwtPin));
  const bool sharedSecretReady =
      JwtManager::hasSecret(JwtPurpose::Push) && JwtManager::hasSecret(JwtPurpose::Pull);
  Serial.printf("jwt_enabled=%d\n", sharedEnabled ? 1 : 0);
  Serial.printf("jwt_pin_configured=%d\n", sharedPinConfigured ? 1 : 0);
  Serial.printf("jwt_secret_ready=%d\n", sharedSecretReady ? 1 : 0);
  Serial.printf("gps_fix_valid=%d\n", fix.valid ? 1 : 0);
  Serial.printf("gps_lat=%.6f\n", fix.latitude);
  Serial.printf("gps_lon=%.6f\n", fix.longitude);
  Serial.printf("gps_sats=%lu\n", static_cast<unsigned long>(fix.satellites));
  Serial.printf("gps_alt_valid=%d\n", fix.altitude_valid ? 1 : 0);
  Serial.printf("gps_alt_m=%.1f\n", fix.altitude_m);
  Serial.printf("gps_speed_valid=%d\n", fix.speed_valid ? 1 : 0);
  Serial.printf("gps_speed_kmh=%.2f\n", fix.speed_kmh);
  Serial.printf("gps_course_valid=%d\n", fix.course_valid ? 1 : 0);
  Serial.printf("gps_course_deg=%.1f\n", fix.course_deg);
  Serial.printf("gps_hdop_valid=%d\n", fix.hdop_valid ? 1 : 0);
  Serial.printf("gps_hdop=%.2f\n", fix.hdop);
  Serial.printf("gps_age_ms=%lu\n", static_cast<unsigned long>(fix.age_ms));
  {
    const GpsFix shared =
        Privacy::apply(fix, cfg.privacyMode, cfg.truncationPrecision, cfg.noiseRadiusMeters);
    Serial.printf("gps_shared_valid=%d\n", shared.valid ? 1 : 0);
    Serial.printf("gps_shared_lat=%.6f\n", shared.latitude);
    Serial.printf("gps_shared_lon=%.6f\n", shared.longitude);
  }
  if (!lp.attempted) {
    Serial.println(F("last_push_ok=-1"));
    Serial.println(F("last_push_http=0"));
    Serial.println(F("last_push_lat=0"));
    Serial.println(F("last_push_lon=0"));
    Serial.println(F("last_push_age_s=-1"));
  } else {
    Serial.printf("last_push_ok=%d\n", lp.ok ? 1 : 0);
    Serial.printf("last_push_http=%d\n", lp.httpCode);
    Serial.printf("last_push_lat=%.6f\n", lp.lat);
    Serial.printf("last_push_lon=%.6f\n", lp.lon);
    Serial.printf("last_push_age_s=%lu\n",
                  static_cast<unsigned long>((millis() - lp.millisAt) / 1000UL));
    String detail = lp.detail;
    detail.replace('\n', ' ');
    detail.replace('\r', ' ');
    if (detail.length() > 160) detail = detail.substring(0, 160);
    Serial.printf("last_push_detail=%s\n", detail.c_str());
  }
  Serial.printf("dashboard_port=%d\n", HTTP_API_PORT);
  Serial.println(F("END_STATUS"));
}

void handleLine(String line) {
  line = trimCopy(line);
  if (line.isEmpty()) return;

  String upper = line;
  upper.toUpperCase();

  if (upper == "HELP" || upper == "?") {
    printHelp();
    return;
  }
  if (upper == "STATUS") {
    printStatus();
    return;
  }
  if (upper == "REBOOT") {
    Serial.println(F("OK rebooting"));
    delay(200);
    ESP.restart();
    return;
  }
  if (upper == "WIFI_SCAN") {
    printWifiScan("");
    return;
  }
  if (upper.startsWith("WIFI_SCAN_SSID ")) {
    printWifiScan(argAfterCommand(line));
    return;
  }
  if (upper == "WIFI_RECONNECT") {
    wifiRequestReconnect();
    Serial.println(F("OK wifi reconnect requested"));
    return;
  }

  if (upper.startsWith("SET_WIFI_SSID ")) {
    AppConfig& cfg = g_config.mutableConfig();
    cfg.wifiSsid = argAfterCommand(line);
    g_config.save();
    Serial.println(F("OK wifi_ssid saved"));
    return;
  }
  if (upper.startsWith("SET_WIFI_PASS ")) {
    AppConfig& cfg = g_config.mutableConfig();
    cfg.wifiPassword = argAfterCommand(line);
    g_config.save();
    Serial.println(F("OK wifi_pass saved"));
    return;
  }
  if (upper == "SET_IP_DHCP") {
    AppConfig& cfg = g_config.mutableConfig();
    cfg.wifiDhcp = true;
    g_config.save();
    Serial.println(F("OK ip_mode=dhcp (reboot or reconnect to apply)"));
    return;
  }
  if (upper.startsWith("SET_IP_STATIC ")) {
    String rest = argAfterCommand(line);
    String parts[4];
    int n = 0;
    while (rest.length() && n < 4) {
      const int sp = rest.indexOf(' ');
      if (sp < 0) {
        parts[n++] = rest;
        break;
      }
      parts[n++] = rest.substring(0, sp);
      rest = trimCopy(rest.substring(sp + 1));
    }
    if (n < 3) {
      Serial.println(F("ERR usage: SET_IP_STATIC <ip> <gateway> <netmask> [dns]"));
      return;
    }
    AppConfig& cfg = g_config.mutableConfig();
    cfg.wifiDhcp = false;
    cfg.wifiStaticIp = parts[0];
    cfg.wifiGateway = parts[1];
    cfg.wifiNetmask = parts[2];
    cfg.wifiDns = (n >= 4) ? parts[3] : parts[1];
    g_config.save();
    Serial.println(F("OK ip_mode=static (reboot or reconnect to apply)"));
    return;
  }
  if (upper.startsWith("SET_PUSH ")) {
    bool v;
    if (!parse01(argAfterCommand(line), v)) {
      Serial.println(F("ERR usage: SET_PUSH 0|1"));
      return;
    }
    g_config.mutableConfig().pushEnabled = v;
    g_config.save();
    Serial.println(F("OK push saved"));
    return;
  }
  if (upper.startsWith("SET_PULL ")) {
    bool v;
    if (!parse01(argAfterCommand(line), v)) {
      Serial.println(F("ERR usage: SET_PULL 0|1"));
      return;
    }
    g_config.mutableConfig().pullEnabled = v;
    g_config.save();
    Serial.println(F("OK pull saved"));
    return;
  }
  if (upper.startsWith("SET_GPS_URL ")) {
    g_config.mutableConfig().gpsUrl = argAfterCommand(line);
    g_config.save();
    Serial.println(F("OK gps_url saved"));
    return;
  }
  if (upper.startsWith("SET_FREQ ")) {
    const int sec = argAfterCommand(line).toInt();
    if (sec < 5) {
      Serial.println(F("ERR frequency must be >= 5"));
      return;
    }
    g_config.mutableConfig().frequencySeconds = static_cast<uint32_t>(sec);
    g_config.save();
    Serial.println(F("OK frequency saved"));
    return;
  }
  if (upper.startsWith("RAYHUNTER_TIME_SYNC ")) {
    bool v;
    if (!parse01(argAfterCommand(line), v)) {
      Serial.println(F("ERR usage: RAYHUNTER_TIME_SYNC 0|1"));
      return;
    }
    g_config.mutableConfig().rayhunterTimeSyncEnabled = v;
    g_config.save();
    RayhunterTime::invalidateCache();
    Serial.println(F("OK rayhunter_time_sync saved"));
    return;
  }
  if (upper.startsWith("SET_RAYHUNTER_TIME_URL ")) {
    String url = argAfterCommand(line);
    if (url.equalsIgnoreCase("clear") || url.equalsIgnoreCase("derive") || url == "-") {
      url = "";
    }
    g_config.mutableConfig().rayhunterTimeUrl = url;
    g_config.save();
    RayhunterTime::invalidateCache();
    Serial.println(F("OK rayhunter_time_url saved"));
    return;
  }
  if (upper.startsWith("SET_RAYHUNTER_TIME_CACHE ")) {
    const int sec = argAfterCommand(line).toInt();
    if (sec < 5 || sec > 600) {
      Serial.println(F("ERR cache seconds must be 5-600"));
      return;
    }
    g_config.mutableConfig().rayhunterTimeCacheSeconds = static_cast<uint32_t>(sec);
    g_config.save();
    RayhunterTime::invalidateCache();
    Serial.println(F("OK rayhunter_time_cache saved"));
    return;
  }
  if (upper.startsWith("SET_RAYHUNTER_TIME_MARGIN ")) {
    const int sec = argAfterCommand(line).toInt();
    if (sec < 0 || sec > 10) {
      Serial.println(F("ERR latency margin must be 0-10 seconds"));
      return;
    }
    g_config.mutableConfig().rayhunterTimeLatencyMarginSeconds = static_cast<uint32_t>(sec);
    g_config.save();
    Serial.println(F("OK rayhunter_time_margin saved"));
    return;
  }
  if (upper.startsWith("SET_PRIVACY_MODE ")) {
    const String mode = argAfterCommand(line);
    if (mode != PRIVACY_MODE_RANDOM_NOISE && mode != PRIVACY_MODE_TRUNCATE &&
        mode != PRIVACY_MODE_ORIGINAL) {
      Serial.println(F("ERR mode must be random_noise|truncate|original"));
      return;
    }
    g_config.mutableConfig().privacyMode = mode;
    g_config.save();
    Serial.println(F("OK privacy_mode saved"));
    return;
  }
  if (upper.startsWith("SET_TRUNCATION ")) {
    const int p = argAfterCommand(line).toInt();
    if (p < 1 || p > 6) {
      Serial.println(F("ERR truncation 1-6"));
      return;
    }
    g_config.mutableConfig().truncationPrecision = p;
    g_config.save();
    Serial.println(F("OK truncation saved"));
    return;
  }
  if (upper.startsWith("SET_NOISE_RADIUS ")) {
    const double r = argAfterCommand(line).toDouble();
    if (r < MIN_NOISE_RADIUS_METERS || r > MAX_NOISE_RADIUS_METERS) {
      Serial.println(F("ERR noise radius out of range"));
      return;
    }
    g_config.mutableConfig().noiseRadiusMeters = r;
    g_config.save();
    Serial.println(F("OK noise_radius saved"));
    return;
  }
  auto storeHostSecret = [](JwtPurpose purpose, String hex) -> bool {
    hex.trim();
    hex.toLowerCase();
    if (!Configuration::isValidSecretHex(hex)) {
      Serial.printf("ERR JWT secret must be 512 hex characters (got %u)\n",
                    static_cast<unsigned>(hex.length()));
      return false;
    }
    if (!JwtManager::loadSecretHex(purpose, hex)) {
      Serial.println(F("ERR failed to load JWT secret"));
      return false;
    }
    AppConfig& cfg = g_config.mutableConfig();
    if (purpose == JwtPurpose::Push) {
      cfg.pushJwtSecretHex = hex;
      cfg.pushJwtPin = "";
      cfg.pushJwtEnabled = true;
    } else {
      cfg.pullJwtSecretHex = hex;
      cfg.pullJwtPin = "";
      cfg.pullJwtEnabled = true;
    }
    g_config.save();
    Serial.println(F("OK role JWT secret stored; ready (no on-device PBKDF2)"));
    return true;
  };

  auto appendSecret = [](String& accumulator, String chunk) -> bool {
    chunk.trim();
    chunk.toLowerCase();
    for (size_t i = 0; i < chunk.length(); ++i) {
      const char c = chunk[i];
      if (!((c >= '0' && c <= '9') || (c >= 'a' && c <= 'f'))) return false;
    }
    if (accumulator.length() + chunk.length() > 512) return false;
    accumulator += chunk;
    return true;
  };

  auto storePin = [](JwtPurpose purpose, String pin) {
    if (!Configuration::isValidPin(pin)) {
      Serial.println(F("ERR PIN must be exactly 8 digits"));
      return;
    }
    AppConfig& cfg = g_config.mutableConfig();
    if (purpose == JwtPurpose::Push) {
      cfg.pushJwtPin = pin;
      cfg.pushJwtSecretHex = "";
      cfg.pushJwtEnabled = true;
    } else {
      cfg.pullJwtPin = pin;
      cfg.pullJwtSecretHex = "";
      cfg.pullJwtEnabled = true;
    }
    if (!JwtManager::ensureSecret(purpose, pin)) {
      Serial.println(F("ERR key derivation failed"));
      return;
    }
    if (purpose == JwtPurpose::Push) {
      cfg.pushJwtSecretHex = JwtManager::secretHex(purpose);
      cfg.pushJwtPin = "";
    } else {
      cfg.pullJwtSecretHex = JwtManager::secretHex(purpose);
      cfg.pullJwtPin = "";
    }
    g_config.save();
    Serial.println(F("OK role JWT PIN stored; secret ready"));
  };

  auto clearRole = [](JwtPurpose purpose) {
    AppConfig& cfg = g_config.mutableConfig();
    if (purpose == JwtPurpose::Push) {
      cfg.pushJwtPin = "";
      cfg.pushJwtSecretHex = "";
    } else {
      cfg.pullJwtPin = "";
      cfg.pullJwtSecretHex = "";
    }
    g_config.save();
    JwtManager::clearSecret(purpose);
    Serial.println(F("OK role JWT credentials cleared"));
  };

  auto setRoleEnabled = [](JwtPurpose purpose, bool enabled) {
    AppConfig& cfg = g_config.mutableConfig();
    if (purpose == JwtPurpose::Push)
      cfg.pushJwtEnabled = enabled;
    else
      cfg.pullJwtEnabled = enabled;
    g_config.save();
    if (!enabled) JwtManager::clearSecret(purpose);
    Serial.println(enabled ? F("OK role JWT enabled") : F("OK role JWT disabled"));
  };

  const JwtPurpose roles[] = {JwtPurpose::Push, JwtPurpose::Pull};
  for (JwtPurpose role : roles) {
    const String prefix = role == JwtPurpose::Push ? "SET_PUSH_JWT_SECRET" : "SET_PULL_JWT_SECRET";
    String& accumulator =
        role == JwtPurpose::Push ? pushJwtSecretAcc : pullJwtSecretAcc;
    if (upper == prefix + "_BEGIN") {
      accumulator = "";
      accumulator.reserve(512);
      Serial.println(F("OK role JWT secret begin"));
      return;
    }
    if (upper.startsWith(prefix + "_APPEND ")) {
      if (!appendSecret(accumulator, argAfterCommand(line))) {
        Serial.println(F("ERR JWT secret chunk must be hex and <= 512 chars total"));
      } else {
        Serial.printf("OK role JWT secret append len=%u\n", static_cast<unsigned>(accumulator.length()));
      }
      return;
    }
    if (upper == prefix + "_COMMIT") {
      storeHostSecret(role, accumulator);
      accumulator = "";
      return;
    }
    if (upper.startsWith(prefix + " ")) {
      storeHostSecret(role, argAfterCommand(line));
      return;
    }
    const String pinPrefix = role == JwtPurpose::Push ? "SET_PUSH_JWT_PIN " : "SET_PULL_JWT_PIN ";
    if (upper.startsWith(pinPrefix)) {
      storePin(role, argAfterCommand(line));
      return;
    }
    const String clearCommand = role == JwtPurpose::Push ? "CLEAR_PUSH_JWT" : "CLEAR_PULL_JWT";
    if (upper == clearCommand) {
      clearRole(role);
      return;
    }
    const String enabledPrefix =
        role == JwtPurpose::Push ? "JWT_PUSH_ENABLE " : "JWT_PULL_ENABLE ";
    if (upper.startsWith(enabledPrefix)) {
      bool enabled;
      if (!parse01(argAfterCommand(line), enabled)) {
        Serial.println(F("ERR usage: JWT_<PUSH|PULL>_ENABLE 0|1"));
      } else {
        setRoleEnabled(role, enabled);
      }
      return;
    }
  }

  // Legacy shared commands intentionally update both independent roles.
  if (upper == "SET_JWT_SECRET_BEGIN") {
    pushJwtSecretAcc = "";
    pullJwtSecretAcc = "";
    pushJwtSecretAcc.reserve(512);
    pullJwtSecretAcc.reserve(512);
    Serial.println(F("OK shared JWT secret begin"));
    return;
  }
  if (upper.startsWith("SET_JWT_SECRET_APPEND ")) {
    const String chunk = argAfterCommand(line);
    if (!appendSecret(pushJwtSecretAcc, chunk) || !appendSecret(pullJwtSecretAcc, chunk)) {
      Serial.println(F("ERR JWT secret chunk must be hex and <= 512 chars total"));
    } else {
      Serial.printf("OK shared JWT secret append len=%u\n",
                    static_cast<unsigned>(pushJwtSecretAcc.length()));
    }
    return;
  }
  if (upper == "SET_JWT_SECRET_COMMIT") {
    const bool pushOk = storeHostSecret(JwtPurpose::Push, pushJwtSecretAcc);
    const bool pullOk = storeHostSecret(JwtPurpose::Pull, pullJwtSecretAcc);
    pushJwtSecretAcc = "";
    pullJwtSecretAcc = "";
    if (!pushOk || !pullOk) Serial.println(F("ERR shared JWT secret was not stored"));
    return;
  }
  if (upper.startsWith("SET_JWT_SECRET ")) {
    const String secret = argAfterCommand(line);
    storeHostSecret(JwtPurpose::Push, secret);
    storeHostSecret(JwtPurpose::Pull, secret);
    return;
  }
  if (upper.startsWith("SET_JWT_PIN ")) {
    const String pin = argAfterCommand(line);
    storePin(JwtPurpose::Push, pin);
    storePin(JwtPurpose::Pull, pin);
    return;
  }
  if (upper == "CLEAR_JWT_PIN") {
    clearRole(JwtPurpose::Push);
    clearRole(JwtPurpose::Pull);
    return;
  }
  if (upper.startsWith("JWT_ENABLE ")) {
    bool enable;
    if (!parse01(argAfterCommand(line), enable)) {
      Serial.println(F("ERR usage: JWT_ENABLE 0|1"));
      return;
    }
    setRoleEnabled(JwtPurpose::Push, enable);
    setRoleEnabled(JwtPurpose::Pull, enable);
    return;
  }

  Serial.println(F("ERR unknown command (HELP for list)"));
}
}  // namespace

void UsbConfig::begin() {
  // SET_JWT_SECRET needs ~530 chars (command + 512 hex).
  lineBuf.reserve(640);
  Serial.println(F("[serial-config] ready — type HELP"));
}

void UsbConfig::loop() {
  while (Serial.available() > 0) {
    const char c = static_cast<char>(Serial.read());
    if (c == '\n' || c == '\r') {
      if (!lineBuf.isEmpty()) {
        handleLine(lineBuf);
        lineBuf = "";
      }
      continue;
    }
    if (lineBuf.length() < 640) lineBuf += c;
  }
}
