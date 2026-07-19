#include "wifi_service.h"

#include <WiFi.h>
#include <time.h>

#include "configuration.h"
#include "status_log.h"

namespace {
uint32_t wifiAttemptStartMs = 0;
bool wifiConnecting = false;
bool ntpStarted = false;
volatile bool reconnectRequested = false;

void applyStaticIpIfNeeded() {
  const AppConfig& cfg = g_config.get();
  if (cfg.wifiDhcp) return;
  IPAddress ip, gw, mask, dns;
  if (!ip.fromString(cfg.wifiStaticIp) || !gw.fromString(cfg.wifiGateway) ||
      !mask.fromString(cfg.wifiNetmask)) {
    StatusLog::note("Static IP config invalid - using DHCP");
    return;
  }
  if (cfg.wifiDns.length() && dns.fromString(cfg.wifiDns)) {
    WiFi.config(ip, gw, mask, dns);
  } else {
    WiFi.config(ip, gw, mask);
  }
}

void startWifiConnect() {
  const AppConfig& cfg = g_config.get();
  if (cfg.wifiSsid.isEmpty()) {
    StatusLog::note("WiFi SSID is empty - set it in the config app");
    wifiConnecting = false;
    return;
  }
  Serial.printf("[wifi] connecting to \"%s\" (%s, pass=%s)\n", cfg.wifiSsid.c_str(),
                cfg.wifiDhcp ? "DHCP" : "static",
                cfg.wifiPassword.length() ? "set" : "EMPTY");
  StatusLog::note(String("WiFi connecting to ") + cfg.wifiSsid);
  WiFi.mode(WIFI_STA);
  applyStaticIpIfNeeded();
  WiFi.disconnect(false, false);
  delay(100);
  // ESP32 STA supports open / WPA / WPA2-Personal / WPA3 (board-dependent). WPA2 is OK.
  WiFi.begin(cfg.wifiSsid.c_str(), cfg.wifiPassword.c_str());
  wifiConnecting = true;
  wifiAttemptStartMs = millis();
  ntpStarted = false;
}
}  // namespace

void wifiRequestReconnect() { reconnectRequested = true; }

const char* wifiStatusText() {
  switch (WiFi.status()) {
    case WL_CONNECTED:
      return "connected";
    case WL_NO_SSID_AVAIL:
      return "ssid_not_found";
    case WL_CONNECT_FAILED:
      return "connect_failed";
    case WL_CONNECTION_LOST:
      return "connection_lost";
    case WL_DISCONNECTED:
      return "disconnected";
    case WL_IDLE_STATUS:
      return "idle";
    case WL_SCAN_COMPLETED:
      return "scan_completed";
    default:
      return "unknown";
  }
}

void wifiServiceBegin() {
  WiFi.mode(WIFI_STA);
  delay(200);
  startWifiConnect();
}

void wifiServiceLoop() {
  if (reconnectRequested) {
    reconnectRequested = false;
    startWifiConnect();
  }

  if (WiFi.status() == WL_CONNECTED) {
    if (wifiConnecting) {
      wifiConnecting = false;
      Serial.printf("[wifi] connected %s\n", WiFi.localIP().toString().c_str());
      StatusLog::note(String("WiFi connected ") + WiFi.localIP().toString());
      if (!ntpStarted) {
        configTime(0, 0, "pool.ntp.org", "time.nist.gov");
        ntpStarted = true;
      }
    }
    return;
  }

  if (!wifiConnecting) {
    if (millis() - wifiAttemptStartMs > 15000) {
      startWifiConnect();
    }
    return;
  }

  if (millis() - wifiAttemptStartMs > 30000) {
    wifiConnecting = false;
    wifiAttemptStartMs = millis();
    StatusLog::note(String("WiFi failed (") + wifiStatusText() + ") - will retry");
    Serial.printf("[wifi] connection failed status=%s - will retry\n", wifiStatusText());
  }
}
