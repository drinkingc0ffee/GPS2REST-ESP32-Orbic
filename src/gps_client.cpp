#include "gps_client.h"

#include <HTTPClient.h>
#include <WiFi.h>

#include "configuration.h"
#include "jwt_manager.h"
#include "privacy.h"
#include "rayhunter_time.h"
#include "status_log.h"

bool GpsClient::sendFix(const GpsFix& raw) {
  if (!g_config.get().pushEnabled) {
    StatusLog::note("PUSH skipped — push disabled");
    return false;
  }
  if (WiFi.status() != WL_CONNECTED) {
    StatusLog::note("PUSH skipped — WiFi not connected");
    return false;
  }
  if (!raw.valid) {
    StatusLog::note("PUSH skipped — no valid GPS fix");
    return false;
  }
  if (g_config.isPushJwtMisconfigured()) {
    StatusLog::note(
        "PUSH refused — push JWT is enabled but its PIN is not configured (Security → Push PIN)");
    return false;
  }

  const AppConfig& cfg = g_config.get();
  const GpsFix filtered =
      Privacy::apply(raw, cfg.privacyMode, cfg.truncationPrecision, cfg.noiseRadiusMeters);

  String url = cfg.gpsUrl;
  while (url.endsWith("/")) url.remove(url.length() - 1);

  HTTPClient http;
  http.setTimeout(15000);

  const bool useJwt = g_config.isPushJwtEnabled() && JwtManager::hasSecret(JwtPurpose::Push);
  if (!useJwt) {
    url += "/" + String(filtered.latitude, 6) + "," + String(filtered.longitude, 6);
  }

  StatusLog::note(String("PUSH attempt ") + (useJwt ? "JWT " : "legacy ") + url + " privacy=" +
                  Privacy::modeName(cfg.privacyMode));

  if (!http.begin(url)) {
    StatusLog::notePushFailure(filtered.latitude, filtered.longitude, url, 0, "http.begin failed",
                               cfg.privacyMode, useJwt);
    return false;
  }

  if (useJwt) {
    uint32_t orbicNow = 0;
    if (cfg.rayhunterTimeSyncEnabled) {
      orbicNow = RayhunterTime::fetchNowUnix();
      if (orbicNow == 0) {
        http.end();
        StatusLog::notePushFailure(filtered.latitude, filtered.longitude, url, 0,
                                   "Rayhunter /api/time unavailable", cfg.privacyMode, useJwt);
        return false;
      }
    }
    const String token = JwtManager::createGpsToken(JwtPurpose::Push, filtered.latitude,
                                                    filtered.longitude, orbicNow);
    if (token.isEmpty()) {
      http.end();
      StatusLog::notePushFailure(filtered.latitude, filtered.longitude, url, 0, "JWT create failed",
                                 cfg.privacyMode, useJwt);
      return false;
    }
    http.addHeader("Authorization", "Bearer " + token);
  }

  // Match GPS2REST-Android / Rayhunter v2: empty body; lat/lon live in JWT claims.
  const int code = http.POST("");
  const String body = http.getString();
  http.end();

  if (code >= 200 && code < 300) {
    StatusLog::notePushSuccess(filtered.latitude, filtered.longitude, url, code, body,
                               cfg.privacyMode, useJwt);
    return true;
  }
  if (useJwt && (code == 401 || code == 403)) {
    RayhunterTime::invalidateCache();
  }
  StatusLog::notePushFailure(filtered.latitude, filtered.longitude, url, code,
                             body.length() ? body : "HTTP error", cfg.privacyMode, useJwt);
  return false;
}
