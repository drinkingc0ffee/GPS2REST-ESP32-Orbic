#pragma once

#include <Arduino.h>
#include <ArduinoJson.h>

struct JwtVerifyResult {
  bool ok = false;
  String error;
  // Extracted optional privacy claims
  bool hasMode = false;
  String mode;
  bool hasTruncation = false;
  int truncationPrecision = 3;
  bool hasNoiseRadius = false;
  double noiseRadiusMeters = 111.0;
};

enum class JwtPurpose {
  Push,
  Pull,
};

class JwtManager {
 public:
  // Derive + cache Rayhunter-compatible HMAC secret from 8-digit PIN (slow on-device).
  static bool ensureSecret(JwtPurpose purpose, const String& pin);
  // Load a host-derived Rayhunter secret (512 lowercase hex chars). Preferred path.
  static bool loadSecretHex(JwtPurpose purpose, const String& secretHex);
  static bool isValidSecretHex(const String& secretHex);
  static void clearSecret(JwtPurpose purpose);
  static bool hasSecret(JwtPurpose purpose);
  static const String& secretHex(JwtPurpose purpose);

  // Create a GPS token for the given independent direction. Returns empty on failure.
  // referenceNowUnix: when non-zero, use as "now" for iat/exp (Rayhunter /api/time).
  // When zero, use TimeService (ESP NTP/GPS clock).
  static String createGpsToken(JwtPurpose purpose, double lat, double lon,
                               uint32_t referenceNowUnix = 0);

  // Verify Authorization: Bearer <token> against the selected direction key.
  static JwtVerifyResult verifyBearer(JwtPurpose purpose, const String& authorizationHeader);

 private:
  static bool deriveKeyHex(const String& pin, String& outHex);
  static String b64UrlEncode(const uint8_t* data, size_t len);
  static bool b64UrlDecode(const String& in, uint8_t* out, size_t& outLen);
  static String signHs256(const String& signingInput, const String& secretAscii);
  static bool verifyHs256(const String& signingInput, const String& sigB64Url,
                          const String& secretAscii);
  static bool rememberJti(const String& jti, uint32_t exp);
  static String newJti();
};
