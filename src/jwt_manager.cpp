#include "jwt_manager.h"

#include <mbedtls/base64.h>
#include <mbedtls/md.h>
#include <mbedtls/pkcs5.h>
#include <time.h>

#include <ctype.h>
#include <map>
#include <vector>

#include "config.h"
#include "configuration.h"
#include "gps2rest_debug.h"
#include "time_service.h"

namespace {
String g_pushSecretHex;
String g_pullSecretHex;
std::map<String, uint32_t> g_usedJtis;

String& secretFor(JwtPurpose purpose) {
  return purpose == JwtPurpose::Push ? g_pushSecretHex : g_pullSecretHex;
}

uint32_t nowUnix() {
  return TimeService::nowUnix();
}

void purgeJtis(uint32_t now) {
  for (auto it = g_usedJtis.begin(); it != g_usedJtis.end();) {
    if (it->second <= now) {
      it = g_usedJtis.erase(it);
    } else {
      ++it;
    }
  }
}

bool pbkdf2Sha256(const String& pin, uint8_t* out, size_t outLen) {
#if defined(MBEDTLS_VERSION_MAJOR) && (MBEDTLS_VERSION_MAJOR >= 3)
  return mbedtls_pkcs5_pbkdf2_hmac_ext(
             MBEDTLS_MD_SHA256, reinterpret_cast<const unsigned char*>(pin.c_str()), pin.length(),
             reinterpret_cast<const unsigned char*>(JWT_SALT), strlen(JWT_SALT),
             JWT_PBKDF2_ITERATIONS, static_cast<uint32_t>(outLen), out) == 0;
#else
  // ESP-IDF / Arduino-ESP32 mbedtls 2.x: PBKDF2 wants an md context, not md_info.
  mbedtls_md_context_t ctx;
  mbedtls_md_init(&ctx);
  const mbedtls_md_info_t* info = mbedtls_md_info_from_type(MBEDTLS_MD_SHA256);
  if (!info || mbedtls_md_setup(&ctx, info, 1) != 0) {
    mbedtls_md_free(&ctx);
    return false;
  }
  const int rc = mbedtls_pkcs5_pbkdf2_hmac(
      &ctx, reinterpret_cast<const unsigned char*>(pin.c_str()), pin.length(),
      reinterpret_cast<const unsigned char*>(JWT_SALT), strlen(JWT_SALT), JWT_PBKDF2_ITERATIONS,
      static_cast<uint32_t>(outLen), out);
  mbedtls_md_free(&ctx);
  return rc == 0;
#endif
}
}  // namespace

bool JwtManager::deriveKeyHex(const String& pin, String& outHex) {
  uint8_t key[JWT_KEY_BYTES];
  if (!pbkdf2Sha256(pin, key, JWT_KEY_BYTES)) return false;

  outHex = "";
  outHex.reserve(JWT_KEY_BYTES * 2);
  for (size_t i = 0; i < JWT_KEY_BYTES; ++i) {
    char buf[3];
    snprintf(buf, sizeof(buf), "%02x", key[i]);
    outHex += buf;
  }
  return true;
}

bool JwtManager::isValidSecretHex(const String& secretHex) {
  return Configuration::isValidSecretHex(secretHex);
}

bool JwtManager::loadSecretHex(JwtPurpose purpose, const String& secretHex) {
  if (!isValidSecretHex(secretHex)) {
    clearSecret(purpose);
    return false;
  }
  // Normalize to lowercase — HMAC uses the hex string as ASCII key material.
  String& secret = secretFor(purpose);
  secret = secretHex;
  secret.toLowerCase();
  return true;
}

bool JwtManager::ensureSecret(JwtPurpose purpose, const String& pin) {
  if (pin.length() != 8) {
    clearSecret(purpose);
    return false;
  }
  String hex;
  GPS2REST_DEBUG_PRINTLN(
      F("[jwt] deriving Rayhunter-compatible key on-device (slow; prefer host SET_JWT_SECRET)..."));
#if defined(GPS2REST_DEBUG) && GPS2REST_DEBUG
  Serial.flush();
#endif
  if (!deriveKeyHex(pin, hex)) return false;
  secretFor(purpose) = hex;
  GPS2REST_DEBUG_PRINTLN("[jwt] secret ready");
#if defined(GPS2REST_DEBUG) && GPS2REST_DEBUG
  Serial.flush();
#endif
  return true;
}

void JwtManager::clearSecret(JwtPurpose purpose) { secretFor(purpose) = ""; }

bool JwtManager::hasSecret(JwtPurpose purpose) { return secretFor(purpose).length() > 0; }

const String& JwtManager::secretHex(JwtPurpose purpose) { return secretFor(purpose); }

String JwtManager::b64UrlEncode(const uint8_t* data, size_t len) {
  size_t olen = 0;
  mbedtls_base64_encode(nullptr, 0, &olen, data, len);
  std::vector<unsigned char> buf(olen + 4);
  if (mbedtls_base64_encode(buf.data(), buf.size(), &olen, data, len) != 0) {
    return "";
  }
  String out;
  out.reserve(olen);
  for (size_t i = 0; i < olen; ++i) {
    char c = static_cast<char>(buf[i]);
    if (c == '+')
      c = '-';
    else if (c == '/')
      c = '_';
    else if (c == '=')
      continue;
    out += c;
  }
  return out;
}

bool JwtManager::b64UrlDecode(const String& in, uint8_t* out, size_t& outLen) {
  String stdB64 = in;
  for (size_t i = 0; i < stdB64.length(); ++i) {
    if (stdB64[i] == '-')
      stdB64[i] = '+';
    else if (stdB64[i] == '_')
      stdB64[i] = '/';
  }
  while (stdB64.length() % 4 != 0) stdB64 += '=';

  size_t olen = 0;
  int rc = mbedtls_base64_decode(out, outLen, &olen,
                                 reinterpret_cast<const unsigned char*>(stdB64.c_str()),
                                 stdB64.length());
  if (rc != 0) return false;
  outLen = olen;
  return true;
}

String JwtManager::signHs256(const String& signingInput, const String& secretAscii) {
  uint8_t hmac[32];
  const mbedtls_md_info_t* md = mbedtls_md_info_from_type(MBEDTLS_MD_SHA256);
  if (!md) return "";
  if (mbedtls_md_hmac(md, reinterpret_cast<const unsigned char*>(secretAscii.c_str()),
                      secretAscii.length(),
                      reinterpret_cast<const unsigned char*>(signingInput.c_str()),
                      signingInput.length(), hmac) != 0) {
    return "";
  }
  return b64UrlEncode(hmac, sizeof(hmac));
}

bool JwtManager::verifyHs256(const String& signingInput, const String& sigB64Url,
                             const String& secretAscii) {
  const String expected = signHs256(signingInput, secretAscii);
  if (expected.isEmpty() || expected.length() != sigB64Url.length()) return false;
  uint8_t diff = 0;
  for (size_t i = 0; i < expected.length(); ++i) {
    diff |= static_cast<uint8_t>(expected[i]) ^ static_cast<uint8_t>(sigB64Url[i]);
  }
  return diff == 0;
}

String JwtManager::newJti() {
  char buf[33];
  snprintf(buf, sizeof(buf), "%08x%08x%08x%08x", esp_random(), esp_random(), esp_random(),
           esp_random());
  return String(buf);
}

bool JwtManager::rememberJti(const String& jti, uint32_t exp) {
  const uint32_t now = nowUnix();
  purgeJtis(now);
  if (g_usedJtis.count(jti)) return false;
  g_usedJtis[jti] = exp;
  return true;
}

String JwtManager::createGpsToken(JwtPurpose purpose, double lat, double lon,
                                  uint32_t referenceNowUnix) {
  if (!hasSecret(purpose)) return "";
  uint32_t iat = 0;
  if (referenceNowUnix != 0) {
    const uint32_t margin = g_config.get().rayhunterTimeLatencyMarginSeconds;
    iat = referenceNowUnix > margin ? referenceNowUnix - margin : referenceNowUnix;
  } else {
    if (!TimeService::jwtReady()) {
      GPS2REST_DEBUG_PRINTLN(
          F("[jwt] token refused — clock not synchronized (waiting for NTP or GPS UTC)"));
      return "";
    }
    iat = nowUnix();
  }
  const uint32_t exp = iat + JWT_MAX_TOKEN_AGE_SECONDS;
  const String jti = newJti();

  JsonDocument header;
  header["alg"] = "HS256";
  header["typ"] = "JWT";
  String headerJson;
  serializeJson(header, headerJson);

  JsonDocument payload;
  payload["lat"] = lat;
  payload["lon"] = lon;
  payload["iat"] = iat;
  payload["exp"] = exp;
  payload["jti"] = jti;
  String payloadJson;
  serializeJson(payload, payloadJson);

  const String hB64 =
      b64UrlEncode(reinterpret_cast<const uint8_t*>(headerJson.c_str()), headerJson.length());
  const String pB64 =
      b64UrlEncode(reinterpret_cast<const uint8_t*>(payloadJson.c_str()), payloadJson.length());
  const String signingInput = hB64 + "." + pB64;
  const String sig = signHs256(signingInput, secretFor(purpose));
  if (sig.isEmpty()) return "";
  return signingInput + "." + sig;
}

JwtVerifyResult JwtManager::verifyBearer(JwtPurpose purpose, const String& authorizationHeader) {
  JwtVerifyResult result;
  if (!hasSecret(purpose)) {
    result.error = "JWT secret is not configured.";
    return result;
  }
  if (!authorizationHeader.startsWith("Bearer ") && !authorizationHeader.startsWith("bearer ")) {
    result.error = "A Bearer token is required.";
    return result;
  }
  String token = authorizationHeader.substring(authorizationHeader.indexOf(' ') + 1);
  token.trim();
  if (token.isEmpty()) {
    result.error = "A Bearer token is required.";
    return result;
  }

  const int d1 = token.indexOf('.');
  const int d2 = token.indexOf('.', d1 + 1);
  if (d1 < 0 || d2 < 0) {
    result.error = "Invalid token.";
    return result;
  }
  const String hB64 = token.substring(0, d1);
  const String pB64 = token.substring(d1 + 1, d2);
  const String sig = token.substring(d2 + 1);
  const String signingInput = hB64 + "." + pB64;
  if (!verifyHs256(signingInput, sig, secretFor(purpose))) {
    result.error = "Invalid token.";
    return result;
  }

  uint8_t payloadBuf[512];
  size_t payloadLen = sizeof(payloadBuf) - 1;
  if (!b64UrlDecode(pB64, payloadBuf, payloadLen)) {
    result.error = "Invalid token.";
    return result;
  }
  payloadBuf[payloadLen] = 0;

  JsonDocument payload;
  if (deserializeJson(payload, payloadBuf, payloadLen)) {
    result.error = "Invalid token.";
    return result;
  }

  if (payload["iat"].isNull() || payload["exp"].isNull() || payload["jti"].isNull()) {
    result.error = "Token lifetime is invalid.";
    return result;
  }

  const uint32_t iat = payload["iat"].as<uint32_t>();
  const uint32_t exp = payload["exp"].as<uint32_t>();
  const String jti = payload["jti"].as<const char*>();
  const uint32_t now = nowUnix();

  if (iat > now || exp <= iat || (exp - iat) > JWT_MAX_TOKEN_AGE_SECONDS) {
    result.error = "Token lifetime is invalid.";
    return result;
  }
  if (jti.isEmpty() || jti.length() > 128) {
    result.error = "Invalid token ID claim.";
    return result;
  }
  for (size_t i = 0; i < jti.length(); ++i) {
    const char c = jti[i];
    if (!(isalnum(static_cast<unsigned char>(c)) || c == '-' || c == '_')) {
      result.error = "Invalid token ID claim.";
      return result;
    }
  }
  if (!rememberJti(jti, exp)) {
    result.error = "Token has already been used.";
    return result;
  }

  if (!payload["mode"].isNull()) {
    result.hasMode = true;
    result.mode = payload["mode"].as<const char*>();
  }
  if (!payload["truncation_precision"].isNull()) {
    result.hasTruncation = true;
    result.truncationPrecision = payload["truncation_precision"].as<int>();
  }
  if (!payload["noise_radius_meters"].isNull()) {
    result.hasNoiseRadius = true;
    result.noiseRadiusMeters = payload["noise_radius_meters"].as<double>();
  }

  result.ok = true;
  return result;
}
