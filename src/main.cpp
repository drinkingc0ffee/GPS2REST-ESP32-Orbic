#include <Arduino.h>
#include <WiFi.h>

#include "config.h"
#include "configuration.h"
#include "gps2rest_debug.h"
#include "gps_client.h"
#include "gps_uart.h"
#include "jwt_manager.h"
#include "privacy_server.h"
#include "serial_config.h"
#include "status_log.h"
#include "time_service.h"
#include "wifi_service.h"

namespace {
GpsUart gps;
uint32_t lastSendMs = 0;

GpsFix provideFix() { return gps.latestFix(); }

void maybePushGps() {
  if (!g_config.get().pushEnabled) return;

  const uint32_t intervalMs = g_config.get().frequencySeconds * 1000UL;
  if (millis() - lastSendMs < intervalMs) return;
  lastSendMs = millis();

  if (WiFi.status() != WL_CONNECTED) {
    StatusLog::note("PUSH skipped - WiFi not connected");
    return;
  }

  const GpsFix fix = gps.latestFix();
  if (!fix.valid) {
    StatusLog::note("Waiting for GPS fix...");
    return;
  }
  GpsClient::sendFix(fix);
}
}  // namespace

void setup() {
  Serial.begin(115200);
  delay(800);
  Serial.println();
  Serial.println("GPS2REST-ESP32 " GPS2REST_VERSION);
  Serial.println("Pull + push GPS; USB config; privacy HTTP API");

  g_config.begin();
  const AppConfig& cfg = g_config.get();
  Serial.printf("[cfg] pull=%s push=%s url=%s freq=%us privacy=%s push_jwt=%s pull_jwt=%s ip=%s\n",
                cfg.pullEnabled ? "on" : "off", cfg.pushEnabled ? "on" : "off", cfg.gpsUrl.c_str(),
                cfg.frequencySeconds, cfg.privacyMode.c_str(),
                cfg.pushJwtEnabled
                    ? (g_config.isPushJwtEnabled() ? "on" : "ON_BUT_NO_PIN")
                    : "disabled",
                cfg.pullJwtEnabled
                    ? (g_config.isPullJwtEnabled() ? "on" : "ON_BUT_NO_PIN")
                    : "disabled",
                cfg.wifiDhcp ? "dhcp" : "static");

  // USB first so the config app can talk even if WiFi fails.
  UsbConfig::begin();

  auto loadJwt = [](JwtPurpose purpose, bool enabled, const String& secret, const String& pin,
                    const char* role) {
    if (!enabled) {
      JwtManager::clearSecret(purpose);
      return;
    }
    if (Configuration::isValidSecretHex(secret)) {
      JwtManager::loadSecretHex(purpose, secret);
      return;
    }
    if (Configuration::isValidPin(pin)) {
      // Legacy on-device PIN migration is retained for devices not yet
      // provisioned by the desktop application.
      if (JwtManager::ensureSecret(purpose, pin)) {
        AppConfig& c = g_config.mutableConfig();
        if (purpose == JwtPurpose::Push) {
          c.pushJwtSecretHex = JwtManager::secretHex(purpose);
          c.pushJwtPin = "";
        } else {
          c.pullJwtSecretHex = JwtManager::secretHex(purpose);
          c.pullJwtPin = "";
        }
        g_config.save();
      }
      return;
    }
    Serial.printf("[jwt] %s enabled but no PIN is configured\n", role);
  };
  loadJwt(JwtPurpose::Push, cfg.pushJwtEnabled, cfg.pushJwtSecretHex, cfg.pushJwtPin, "push");
  loadJwt(JwtPurpose::Pull, cfg.pullJwtEnabled, cfg.pullJwtSecretHex, cfg.pullJwtPin, "pull");

  gps.begin();
  TimeService::begin();

  // Bring up WiFi stack before WebServer to avoid lwIP "Invalid mbox" on C3.
  wifiServiceBegin();
  PrivacyServer::begin(provideFix);
  StatusLog::note("GPS2REST starting");
  lastSendMs = millis();
}

void loop() {
  gps.loop();
  StatusLog::setLatestFix(gps.latestFix());
  UsbConfig::loop();
  PrivacyServer::loop();
  wifiServiceLoop();
  maybePushGps();
  delay(5);
}
