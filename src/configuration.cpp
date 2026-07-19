#include "configuration.h"

#include <Preferences.h>

#include "config.h"

Configuration g_config;

namespace {
Preferences prefs;
const char* kNs = "gps2rest";

bool getBool(Preferences& p, const char* key, bool def) { return p.getBool(key, def); }
}  // namespace

bool Configuration::isValidPin(const String& pin) {
  if (pin.length() != 8) return false;
  for (size_t i = 0; i < pin.length(); ++i) {
    if (pin[i] < '0' || pin[i] > '9') return false;
  }
  return true;
}

bool Configuration::isValidSecretHex(const String& secretHex) {
  // 256-byte key → 512 hex chars (Rayhunter / mint_jwt.py).
  if (secretHex.length() != 512) return false;
  for (size_t i = 0; i < secretHex.length(); ++i) {
    const char c = secretHex[i];
    const bool hex = (c >= '0' && c <= '9') || (c >= 'a' && c <= 'f') || (c >= 'A' && c <= 'F');
    if (!hex) return false;
  }
  return true;
}

bool Configuration::isPushJwtEnabled() const {
  return cfg_.pushJwtEnabled &&
         (isValidSecretHex(cfg_.pushJwtSecretHex) || isValidPin(cfg_.pushJwtPin));
}

bool Configuration::isPullJwtEnabled() const {
  return cfg_.pullJwtEnabled &&
         (isValidSecretHex(cfg_.pullJwtSecretHex) || isValidPin(cfg_.pullJwtPin));
}

bool Configuration::isPushJwtMisconfigured() const {
  return cfg_.pushJwtEnabled && !isValidSecretHex(cfg_.pushJwtSecretHex) &&
         !isValidPin(cfg_.pushJwtPin);
}

bool Configuration::isPullJwtMisconfigured() const {
  return cfg_.pullJwtEnabled && !isValidSecretHex(cfg_.pullJwtSecretHex) &&
         !isValidPin(cfg_.pullJwtPin);
}

void Configuration::applyDefaults() {
  cfg_.wifiSsid = DEFAULT_WIFI_SSID;
  cfg_.wifiPassword = DEFAULT_WIFI_PASSWORD;
  cfg_.wifiDhcp = true;
  cfg_.wifiStaticIp = "";
  cfg_.wifiGateway = "";
  cfg_.wifiNetmask = "255.255.255.0";
  cfg_.wifiDns = "";
  cfg_.pushEnabled = DEFAULT_PUSH_ENABLED;
  cfg_.gpsUrl = DEFAULT_GPS_URL;
  cfg_.frequencySeconds = DEFAULT_FREQUENCY_SECONDS;
  cfg_.pullEnabled = DEFAULT_PULL_ENABLED;
  cfg_.pushJwtEnabled = true;
  cfg_.pullJwtEnabled = true;
  cfg_.pushJwtPin = DEFAULT_JWT_PIN;
  cfg_.pullJwtPin = DEFAULT_JWT_PIN;
  cfg_.pushJwtSecretHex = "";
  cfg_.pullJwtSecretHex = "";
  cfg_.privacyMode = DEFAULT_PRIVACY_MODE;
  cfg_.truncationPrecision = DEFAULT_TRUNCATION_PRECISION;
  cfg_.noiseRadiusMeters = DEFAULT_NOISE_RADIUS_METERS;
  cfg_.rayhunterTimeSyncEnabled = DEFAULT_RAYHUNTER_TIME_SYNC;
  cfg_.rayhunterTimeUrl = DEFAULT_RAYHUNTER_TIME_URL;
  cfg_.rayhunterTimeCacheSeconds = DEFAULT_RAYHUNTER_TIME_CACHE_SECONDS;
  cfg_.rayhunterTimeLatencyMarginSeconds = DEFAULT_RAYHUNTER_TIME_LATENCY_MARGIN_SECONDS;
}

void Configuration::begin() {
  applyDefaults();
  // Open read-write so the NVS namespace is created on first boot.
  load();
}

void Configuration::load() {
  if (!prefs.begin(kNs, false)) {
    return;
  }
  cfg_.wifiSsid = prefs.getString("wifi_ssid", cfg_.wifiSsid);
  cfg_.wifiPassword = prefs.getString("wifi_pass", cfg_.wifiPassword);
  cfg_.wifiDhcp = getBool(prefs, "wifi_dhcp", cfg_.wifiDhcp);
  cfg_.wifiStaticIp = prefs.getString("wifi_ip", cfg_.wifiStaticIp);
  cfg_.wifiGateway = prefs.getString("wifi_gw", cfg_.wifiGateway);
  cfg_.wifiNetmask = prefs.getString("wifi_mask", cfg_.wifiNetmask);
  cfg_.wifiDns = prefs.getString("wifi_dns", cfg_.wifiDns);
  cfg_.pushEnabled = getBool(prefs, "push_en", cfg_.pushEnabled);
  cfg_.gpsUrl = prefs.getString("gps_url", cfg_.gpsUrl);
  cfg_.frequencySeconds = prefs.getUInt("freq_s", cfg_.frequencySeconds);
  cfg_.pullEnabled = getBool(prefs, "pull_en", cfg_.pullEnabled);
  // A device provisioned before independent push/pull policies used one
  // shared key. Copy it to both roles exactly once to preserve its behavior.
  const bool hasRoleKeys = prefs.isKey("push_jwt_en") || prefs.isKey("pull_jwt_en") ||
                           prefs.isKey("push_jwt_sec") || prefs.isKey("pull_jwt_sec");
  if (hasRoleKeys) {
    cfg_.pushJwtEnabled = getBool(prefs, "push_jwt_en", cfg_.pushJwtEnabled);
    cfg_.pullJwtEnabled = getBool(prefs, "pull_jwt_en", cfg_.pullJwtEnabled);
    cfg_.pushJwtPin = prefs.getString("push_jwt_pin", cfg_.pushJwtPin);
    cfg_.pullJwtPin = prefs.getString("pull_jwt_pin", cfg_.pullJwtPin);
    cfg_.pushJwtSecretHex = prefs.getString("push_jwt_sec", cfg_.pushJwtSecretHex);
    cfg_.pullJwtSecretHex = prefs.getString("pull_jwt_sec", cfg_.pullJwtSecretHex);
  } else {
    const bool legacyEnabled = getBool(prefs, "jwt_en", cfg_.pushJwtEnabled);
    const String legacyPin = prefs.getString("jwt_pin", "");
    const String legacySecret = prefs.getString("jwt_sec", "");
    cfg_.pushJwtEnabled = legacyEnabled;
    cfg_.pullJwtEnabled = legacyEnabled;
    cfg_.pushJwtPin = legacyPin;
    cfg_.pullJwtPin = legacyPin;
    cfg_.pushJwtSecretHex = legacySecret;
    cfg_.pullJwtSecretHex = legacySecret;
  }
  cfg_.privacyMode = prefs.getString("priv_mode", cfg_.privacyMode);
  cfg_.truncationPrecision = prefs.getInt("trunc_prec", cfg_.truncationPrecision);
  cfg_.noiseRadiusMeters = prefs.getDouble("noise_m", cfg_.noiseRadiusMeters);
  cfg_.rayhunterTimeSyncEnabled = getBool(prefs, "rh_time_en", cfg_.rayhunterTimeSyncEnabled);
  cfg_.rayhunterTimeUrl = prefs.getString("rh_time_url", cfg_.rayhunterTimeUrl);
  cfg_.rayhunterTimeCacheSeconds =
      prefs.getUInt("rh_time_cache", cfg_.rayhunterTimeCacheSeconds);
  cfg_.rayhunterTimeLatencyMarginSeconds =
      prefs.getUInt("rh_time_margin", cfg_.rayhunterTimeLatencyMarginSeconds);
  prefs.end();

  if (cfg_.frequencySeconds < 5) cfg_.frequencySeconds = 5;
  if (cfg_.rayhunterTimeCacheSeconds < 5) cfg_.rayhunterTimeCacheSeconds = 5;
  if (cfg_.rayhunterTimeCacheSeconds > 600) cfg_.rayhunterTimeCacheSeconds = 600;
  if (cfg_.rayhunterTimeLatencyMarginSeconds > 10) {
    cfg_.rayhunterTimeLatencyMarginSeconds = 10;
  }
  if (cfg_.truncationPrecision < 1 || cfg_.truncationPrecision > 6) {
    cfg_.truncationPrecision = DEFAULT_TRUNCATION_PRECISION;
  }
  if (cfg_.noiseRadiusMeters < MIN_NOISE_RADIUS_METERS) {
    cfg_.noiseRadiusMeters = MIN_NOISE_RADIUS_METERS;
  }
  if (cfg_.noiseRadiusMeters > MAX_NOISE_RADIUS_METERS) {
    cfg_.noiseRadiusMeters = MAX_NOISE_RADIUS_METERS;
  }
  if (!cfg_.pushJwtPin.isEmpty() && !isValidPin(cfg_.pushJwtPin)) {
    cfg_.pushJwtPin = "";
  }
  if (!cfg_.pullJwtPin.isEmpty() && !isValidPin(cfg_.pullJwtPin)) {
    cfg_.pullJwtPin = "";
  }
  if (!cfg_.pushJwtSecretHex.isEmpty() && !isValidSecretHex(cfg_.pushJwtSecretHex)) {
    cfg_.pushJwtSecretHex = "";
  }
  if (!cfg_.pullJwtSecretHex.isEmpty() && !isValidSecretHex(cfg_.pullJwtSecretHex)) {
    cfg_.pullJwtSecretHex = "";
  }
}

void Configuration::save() {
  if (!prefs.begin(kNs, false)) {
    return;
  }
  prefs.putString("wifi_ssid", cfg_.wifiSsid);
  prefs.putString("wifi_pass", cfg_.wifiPassword);
  prefs.putBool("wifi_dhcp", cfg_.wifiDhcp);
  prefs.putString("wifi_ip", cfg_.wifiStaticIp);
  prefs.putString("wifi_gw", cfg_.wifiGateway);
  prefs.putString("wifi_mask", cfg_.wifiNetmask);
  prefs.putString("wifi_dns", cfg_.wifiDns);
  prefs.putBool("push_en", cfg_.pushEnabled);
  prefs.putString("gps_url", cfg_.gpsUrl);
  prefs.putUInt("freq_s", cfg_.frequencySeconds);
  prefs.putBool("pull_en", cfg_.pullEnabled);
  prefs.putBool("push_jwt_en", cfg_.pushJwtEnabled);
  prefs.putBool("pull_jwt_en", cfg_.pullJwtEnabled);
  prefs.putString("push_jwt_pin", cfg_.pushJwtPin);
  prefs.putString("pull_jwt_pin", cfg_.pullJwtPin);
  prefs.putString("push_jwt_sec", cfg_.pushJwtSecretHex);
  prefs.putString("pull_jwt_sec", cfg_.pullJwtSecretHex);
  prefs.putString("priv_mode", cfg_.privacyMode);
  prefs.putInt("trunc_prec", cfg_.truncationPrecision);
  prefs.putDouble("noise_m", cfg_.noiseRadiusMeters);
  prefs.putBool("rh_time_en", cfg_.rayhunterTimeSyncEnabled);
  prefs.putString("rh_time_url", cfg_.rayhunterTimeUrl);
  prefs.putUInt("rh_time_cache", cfg_.rayhunterTimeCacheSeconds);
  prefs.putUInt("rh_time_margin", cfg_.rayhunterTimeLatencyMarginSeconds);
  prefs.end();
}
