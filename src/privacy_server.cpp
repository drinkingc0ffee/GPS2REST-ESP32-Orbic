#include "privacy_server.h"

#include <ArduinoJson.h>
#include <WebServer.h>
#include <WiFi.h>

#include "config.h"
#include "configuration.h"
#include "jwt_manager.h"
#include "privacy.h"
#include "status_log.h"
#include "time_service.h"

namespace {
WebServer server(HTTP_API_PORT);
PrivacyServer::FixProvider g_getFix = nullptr;

void addCors() {
  server.sendHeader("Access-Control-Allow-Origin", "*");
  server.sendHeader("Access-Control-Allow-Methods", "GET, POST, OPTIONS");
  server.sendHeader("Access-Control-Allow-Headers", "Content-Type, Authorization");
}

void sendJson(int code, const String& body) {
  addCors();
  server.send(code, "application/json", body);
}

String currentPrivacyJson() {
  const AppConfig& cfg = g_config.get();
  JsonDocument doc;
  Privacy::buildCurrentJson(doc.to<JsonObject>(), cfg.privacyMode, cfg.truncationPrecision,
                            cfg.noiseRadiusMeters);
  String out;
  serializeJson(doc, out);
  return out;
}

GpsFix filteredFix() {
  GpsFix raw;
  if (g_getFix) raw = g_getFix();
  if (!raw.valid) return raw;
  const AppConfig& cfg = g_config.get();
  return Privacy::apply(raw, cfg.privacyMode, cfg.truncationPrecision, cfg.noiseRadiusMeters);
}

void handleOptions() {
  addCors();
  server.send(200, "text/plain", "");
}

// Pull JWT protects the local API. Push JWT is intentionally unrelated: it only
// signs outbound GPS updates sent to a remote receiver.
bool requireAuthIfJwt(JwtVerifyResult& out) {
  if (!g_config.get().pullJwtEnabled) {
    out.ok = true;
    return true;
  }
  if (g_config.isPullJwtMisconfigured() || !JwtManager::hasSecret(JwtPurpose::Pull)) {
    sendJson(503, "{\"error\":\"Pull JWT is enabled but its PIN is not configured.\"}");
    return false;
  }
  if (!server.hasHeader("Authorization")) {
    sendJson(401, "{\"error\":\"A Bearer token is required.\"}");
    return false;
  }
  out = JwtManager::verifyBearer(JwtPurpose::Pull, server.header("Authorization"));
  if (!out.ok) {
    JsonDocument err;
    err["error"] = out.error;
    String body;
    serializeJson(err, body);
    sendJson(401, body);
    return false;
  }
  return true;
}

bool applyPrivacyFromClaims(const JwtVerifyResult& jwt, String& error) {
  if (!jwt.hasMode) {
    error = "Missing mode claim. Include mode in the JWT payload.";
    return false;
  }
  if (jwt.mode != PRIVACY_MODE_RANDOM_NOISE && jwt.mode != PRIVACY_MODE_TRUNCATE &&
      jwt.mode != PRIVACY_MODE_ORIGINAL) {
    error = "Invalid mode claim.";
    return false;
  }

  AppConfig& cfg = g_config.mutableConfig();
  cfg.privacyMode = jwt.mode;

  if (jwt.hasTruncation) {
    if (jwt.truncationPrecision < 1 || jwt.truncationPrecision > 6) {
      error = "truncation_precision must be between 1 and 6.";
      return false;
    }
    cfg.truncationPrecision = jwt.truncationPrecision;
  }
  if (jwt.hasNoiseRadius) {
    if (jwt.noiseRadiusMeters < MIN_NOISE_RADIUS_METERS ||
        jwt.noiseRadiusMeters > MAX_NOISE_RADIUS_METERS) {
      error = "noise_radius_meters out of range.";
      return false;
    }
    cfg.noiseRadiusMeters = jwt.noiseRadiusMeters;
  }
  g_config.save();
  return true;
}

bool applyPrivacyFromJson(const String& body, String& error) {
  JsonDocument doc;
  if (deserializeJson(doc, body)) {
    error = "Invalid JSON body.";
    return false;
  }
  // JWT PIN, JWT on/off, and WiFi secrets must never be changed over HTTP.
  if (!doc["jwt_pin"].isNull() || !doc["jwtPin"].isNull() || !doc["pin"].isNull() ||
      !doc["jwt_enabled"].isNull() || !doc["jwtEnabled"].isNull() ||
      !doc["wifi_password"].isNull() || !doc["wifiPassword"].isNull()) {
    error =
        "JWT PIN / JWT_ENABLE / WiFi secrets cannot be configured over HTTP. Use USB serial.";
    return false;
  }
  if (doc["mode"].isNull()) {
    error = "Missing mode field.";
    return false;
  }
  const String mode = doc["mode"].as<const char*>();
  if (mode != PRIVACY_MODE_RANDOM_NOISE && mode != PRIVACY_MODE_TRUNCATE &&
      mode != PRIVACY_MODE_ORIGINAL) {
    error = "Invalid mode.";
    return false;
  }

  AppConfig& cfg = g_config.mutableConfig();
  cfg.privacyMode = mode;

  if (!doc["truncation_precision"].isNull()) {
    const int prec = doc["truncation_precision"].as<int>();
    if (prec < 1 || prec > 6) {
      error = "truncation_precision must be between 1 and 6.";
      return false;
    }
    cfg.truncationPrecision = prec;
  }
  if (!doc["noise_radius_meters"].isNull()) {
    const double radius = doc["noise_radius_meters"].as<double>();
    if (radius < MIN_NOISE_RADIUS_METERS || radius > MAX_NOISE_RADIUS_METERS) {
      error = "noise_radius_meters out of range.";
      return false;
    }
    cfg.noiseRadiusMeters = radius;
  }
  g_config.save();
  return true;
}

void handleGetLocation() {
  if (!g_config.get().pullEnabled) {
    sendJson(503, "{\"error\":\"Pull (listen) mode is disabled.\"}");
    return;
  }

  JwtVerifyResult jwt;
  if (!requireAuthIfJwt(jwt)) return;

  const GpsFix fix = filteredFix();
  if (!fix.valid) {
    sendJson(503, "{\"error\":\"No valid GPS fix available.\"}");
    return;
  }

  const bool useJwt = g_config.isPullJwtEnabled() && JwtManager::hasSecret(JwtPurpose::Pull);
  if (useJwt) {
    const String token =
        JwtManager::createGpsToken(JwtPurpose::Pull, fix.latitude, fix.longitude);
    if (token.isEmpty()) {
      sendJson(500, "{\"error\":\"Failed to create location JWT.\"}");
      return;
    }
    JsonDocument doc;
    doc["token"] = token;
    doc["privacy_mode"] = g_config.get().privacyMode;
    String body;
    serializeJson(doc, body);
    sendJson(200, body);
    return;
  }

  // Explicit JWT disable: plain JSON coordinates
  JsonDocument doc;
  doc["lat"] = fix.latitude;
  doc["lon"] = fix.longitude;
  doc["privacy_mode"] = g_config.get().privacyMode;
  String body;
  serializeJson(doc, body);
  sendJson(200, body);
}

void handleGetPrivacy() {
  JwtVerifyResult jwt;
  if (!requireAuthIfJwt(jwt)) return;
  sendJson(200, currentPrivacyJson());
}

void handleGetPrivacySettings() {
  JwtVerifyResult jwt;
  if (!requireAuthIfJwt(jwt)) return;

  const AppConfig& cfg = g_config.get();
  JsonDocument doc;
  Privacy::buildCurrentJson(doc["current"].to<JsonObject>(), cfg.privacyMode,
                            cfg.truncationPrecision, cfg.noiseRadiusMeters);
  Privacy::buildOptionsJson(doc["options"].to<JsonArray>());
  String body;
  serializeJson(doc, body);
  sendJson(200, body);
}

void handlePostPrivacySettings() {
  JwtVerifyResult jwt;
  if (!requireAuthIfJwt(jwt)) return;

  String error;
  bool ok = false;
  if (g_config.get().pullJwtEnabled) {
    // Mode / parameters travel in JWT claims (Rayhunter-compatible).
    ok = applyPrivacyFromClaims(jwt, error);
  } else {
    // JWT explicitly disabled: JSON body
    // {"mode":"truncate","truncation_precision":3,"noise_radius_meters":111}
    const String body = server.hasArg("plain") ? server.arg("plain") : server.arg(0);
    ok = applyPrivacyFromJson(body, error);
  }

  if (!ok) {
    JsonDocument err;
    err["error"] = error;
    String out;
    serializeJson(err, out);
    sendJson(400, out);
    return;
  }

  const AppConfig& cfg = g_config.get();
  JsonDocument doc;
  doc["status"] = "success";
  Privacy::buildCurrentJson(doc["current"].to<JsonObject>(), cfg.privacyMode,
                            cfg.truncationPrecision, cfg.noiseRadiusMeters);
  String out;
  serializeJson(doc, out);
  sendJson(200, out);
}

void handleGetStatus() {
  // Operational dashboard feed — no JWT (does not replace /location auth).
  GpsFix raw;
  if (g_getFix) raw = g_getFix();
  const bool wifiOk = WiFi.status() == WL_CONNECTED;
  String json;
  StatusLog::buildJson(json, raw, wifiOk, wifiOk ? WiFi.localIP().toString() : "");
  sendJson(200, json);
}

void handleGetTime() {
  // Intentionally simple and unauthenticated so local clients can use this
  // device as a UTC source. It exposes no GPS coordinates or secrets.
  addCors();
  server.send(200, "text/plain; charset=utf-8", String(TimeService::nowUnix()));
}

void handleGetDashboard() {
  GpsFix raw;
  if (g_getFix) raw = g_getFix();
  const AppConfig& cfg = g_config.get();
  const StatusLog::LastPush& lp = StatusLog::lastPush();
  const bool wifiOk = WiFi.status() == WL_CONNECTED;

  String html;
  html.reserve(3500);
  html += F("<!DOCTYPE html><html><head><meta charset=utf-8>");
  html += F("<meta http-equiv=refresh content=5>");
  html += F("<meta name=viewport content=\"width=device-width,initial-scale=1\">");
  html += F("<title>GPS2REST status</title><style>");
  html += F("body{font-family:system-ui,sans-serif;margin:1.2rem;background:#111;color:#eee}");
  html += F("h1{font-size:1.25rem;margin:0 0 .5rem} .muted{color:#aaa;font-size:.9rem}");
  html += F(".ok{color:#6f6}.fail{color:#f66}.card{border:1px solid #333;padding:.8rem;");
  html += F("margin:.8rem 0;border-radius:6px;background:#1a1a1a}");
  html += F("pre{white-space:pre-wrap;font-size:.8rem;line-height:1.35;margin:0}");
  html += F("a{color:#8af}</style></head><body>");
  html += F("<h1>GPS2REST activity</h1>");
  html += F("<p class=muted>Auto-refresh 5s · ");
  html += wifiOk ? WiFi.localIP().toString() : String("(no wifi)");
  html += F(" · <a href=\"/status\">JSON</a></p>");

  html += F("<div class=card><strong>Push target</strong><br>");
  html += cfg.gpsUrl;
  html += F("<br>interval ");
  html += String(cfg.frequencySeconds);
  html += F("s · privacy ");
  html += cfg.privacyMode;
  html += F(" · push JWT ");
  html += cfg.pushJwtEnabled
              ? (JwtManager::hasSecret(JwtPurpose::Push) ? "ready" : "needs PIN")
              : "disabled";
  html += F(" · pull JWT ");
  html += cfg.pullJwtEnabled
              ? (JwtManager::hasSecret(JwtPurpose::Pull) ? "ready" : "needs PIN")
              : "disabled";
  html += F("</div>");

  html += F("<div class=card><strong>GPS</strong><br>");
  if (raw.valid) {
    html += F("fix lat=");
    html += String(raw.latitude, 6);
    html += F(" lon=");
    html += String(raw.longitude, 6);
  } else {
    html += F("<span class=fail>no fix yet</span>");
  }
  html += F("</div>");

  html += F("<div class=card><strong>Last push</strong><br>");
  if (!lp.attempted) {
    html += F("<span class=muted>none yet</span>");
  } else {
    html += lp.ok ? F("<span class=ok>SUCCESS</span>") : F("<span class=fail>FAILED</span>");
    html += F(" HTTP ");
    html += String(lp.httpCode);
    html += F("<br>lat=");
    html += String(lp.lat, 6);
    html += F(" lon=");
    html += String(lp.lon, 6);
    html += F("<br>");
    html += lp.url;
    if (lp.detail.length()) {
      html += F("<br><span class=muted>");
      html += lp.detail.substring(0, 160);
      html += F("</span>");
    }
    html += F("<br><span class=muted>");
    html += String((millis() - lp.millisAt) / 1000UL);
    html += F("s ago</span>");
  }
  html += F("</div>");

  html += F("<div class=card><strong>Recent activity</strong><pre>");
  for (size_t i = 0; i < StatusLog::lineCount(); ++i) {
    html += StatusLog::lineAt(i);
    html += '\n';
  }
  if (StatusLog::lineCount() == 0) html += F("(waiting for events)");
  html += F("</pre></div></body></html>");

  addCors();
  server.send(200, "text/html; charset=utf-8", html);
}

void handleNotFound() {
  sendJson(404,
           "{\"error\":\"Not found\",\"available\":[\"/\",\"/status\",\"/time\",\"/location\",\"/"
           "privacy\",\"/privacy/settings\"]}");
}
}  // namespace

void PrivacyServer::begin(FixProvider getFix) {
  g_getFix = getFix;

  const char* headerKeys[] = {"Authorization"};
  server.collectHeaders(headerKeys, 1);

  server.on("/", HTTP_GET, handleGetDashboard);
  server.on("/status", HTTP_GET, handleGetStatus);
  server.on("/status/", HTTP_GET, handleGetStatus);
  server.on("/time", HTTP_GET, handleGetTime);
  server.on("/time/", HTTP_GET, handleGetTime);

  server.on("/location", HTTP_OPTIONS, handleOptions);
  server.on("/location/", HTTP_OPTIONS, handleOptions);
  server.on("/privacy", HTTP_OPTIONS, handleOptions);
  server.on("/privacy/", HTTP_OPTIONS, handleOptions);
  server.on("/privacy/settings", HTTP_OPTIONS, handleOptions);
  server.on("/privacy/settings/", HTTP_OPTIONS, handleOptions);

  server.on("/location", HTTP_GET, handleGetLocation);
  server.on("/location/", HTTP_GET, handleGetLocation);

  server.on("/privacy", HTTP_GET, handleGetPrivacy);
  server.on("/privacy/", HTTP_GET, handleGetPrivacy);

  server.on("/privacy/settings", HTTP_GET, handleGetPrivacySettings);
  server.on("/privacy/settings/", HTTP_GET, handleGetPrivacySettings);
  server.on("/privacy/settings", HTTP_POST, handlePostPrivacySettings);
  server.on("/privacy/settings/", HTTP_POST, handlePostPrivacySettings);

  server.onNotFound(handleNotFound);
  server.begin();
  Serial.printf("[rest-http] listening on :%d (pull=%s) dashboard http://<ip>:%d/\n", HTTP_API_PORT,
                g_config.get().pullEnabled ? "on" : "off", HTTP_API_PORT);
}

void PrivacyServer::loop() { server.handleClient(); }
