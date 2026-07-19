#pragma once

#include <Arduino.h>

struct AppConfig {
  String wifiSsid;
  String wifiPassword;

  // true = DHCP; false = static IP fields below
  bool wifiDhcp;
  String wifiStaticIp;
  String wifiGateway;
  String wifiNetmask;
  String wifiDns;

  bool pushEnabled;
  String gpsUrl;
  uint32_t frequencySeconds;

  bool pullEnabled;

  // Independent JWT policies. Push signs outbound GPS messages; pull protects
  // the local HTTP API. Each policy has its own USB-provisioned secret.
  bool pushJwtEnabled;
  bool pullJwtEnabled;
  // Legacy PIN fields are migration-only. Prefer host-derived secrets so a PIN
  // is never retained on the ESP32.
  String pushJwtPin;
  String pullJwtPin;
  // Rayhunter-compatible HMAC secrets (lowercase, 512 hex chars).
  String pushJwtSecretHex;
  String pullJwtSecretHex;

  String privacyMode;
  int truncationPrecision;
  double noiseRadiusMeters;

  // Orbic / Rayhunter: sign push JWTs against GET /api/time (not ESP32 RTC).
  bool rayhunterTimeSyncEnabled;
  String rayhunterTimeUrl;  // empty = derive from gpsUrl
  uint32_t rayhunterTimeCacheSeconds;
  uint32_t rayhunterTimeLatencyMarginSeconds;
};

class Configuration {
 public:
  void begin();
  void load();
  void save();

  const AppConfig& get() const { return cfg_; }
  AppConfig& mutableConfig() { return cfg_; }

  bool isPushJwtEnabled() const;
  bool isPullJwtEnabled() const;
  bool isPushJwtMisconfigured() const;
  bool isPullJwtMisconfigured() const;
  static bool isValidPin(const String& pin);
  static bool isValidSecretHex(const String& secretHex);

 private:
  AppConfig cfg_;
  void applyDefaults();
};

extern Configuration g_config;
