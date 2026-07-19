#include "privacy.h"

#include <math.h>

#include "config.h"

namespace {
constexpr double kEarthRadiusMeters = 6371000.0;
constexpr double kDegToRad = PI / 180.0;
constexpr double kRadToDeg = 180.0 / PI;

String formatNoiseRadius(double meters) {
  return String("~") + String(static_cast<int>(meters)) + "m";
}

const char* truncationLabel(int precision) {
  switch (precision) {
    case 1:
      return "~11 km accuracy";
    case 2:
      return "~1.1 km accuracy";
    case 3:
      return "~110 m accuracy";
    case 4:
      return "~11 m accuracy";
    case 5:
      return "~1.1 m accuracy";
    case 6:
      return "~0.11 m accuracy";
    default:
      return "~110 m accuracy";
  }
}
}  // namespace

GpsFix Privacy::applyRandomNoise(const GpsFix& input, double radiusMeters) {
  GpsFix out = input;
  const double theta = (static_cast<double>(esp_random()) / UINT32_MAX) * 2.0 * PI;
  double u = static_cast<double>(esp_random()) / UINT32_MAX;
  if (u <= 0.0) u = 1e-12;
  const double r = -radiusMeters * log(1.0 - u);
  const double deltaLat = r * cos(theta);
  const double deltaLon = r * sin(theta);
  const double latOffset = deltaLat / kEarthRadiusMeters * kRadToDeg;
  const double lonOffset =
      deltaLon / (kEarthRadiusMeters * cos(input.latitude * kDegToRad)) * kRadToDeg;
  out.latitude = input.latitude + latOffset;
  out.longitude = input.longitude + lonOffset;
  return out;
}

GpsFix Privacy::truncateCoordinates(const GpsFix& input, int precision) {
  GpsFix out = input;
  const double factor = pow(10.0, precision);
  out.latitude = floor(input.latitude * factor) / factor;
  out.longitude = floor(input.longitude * factor) / factor;
  return out;
}

GpsFix Privacy::apply(const GpsFix& input, const String& mode, int truncationPrecision,
                      double noiseRadiusMeters) {
  if (!input.valid) return input;
  if (mode == PRIVACY_MODE_RANDOM_NOISE) {
    return applyRandomNoise(input, noiseRadiusMeters);
  }
  if (mode == PRIVACY_MODE_TRUNCATE) {
    return truncateCoordinates(input, truncationPrecision);
  }
  return input;  // original / full precision
}

const char* Privacy::modeName(const String& mode) {
  if (mode == PRIVACY_MODE_RANDOM_NOISE) return "Random Noise";
  if (mode == PRIVACY_MODE_TRUNCATE) return "Truncate Coordinates";
  if (mode == PRIVACY_MODE_ORIGINAL) return "Full Precision";
  return "Unknown";
}

const char* Privacy::anonymizationLabel(const String& mode) {
  if (mode == PRIVACY_MODE_RANDOM_NOISE) return "Better anonymization";
  if (mode == PRIVACY_MODE_TRUNCATE) return "Good anonymization";
  if (mode == PRIVACY_MODE_ORIGINAL) return "No anonymization";
  return "Unknown";
}

String Privacy::settingDetail(const String& mode, int truncationPrecision,
                              double noiseRadiusMeters) {
  if (mode == PRIVACY_MODE_RANDOM_NOISE) return formatNoiseRadius(noiseRadiusMeters);
  if (mode == PRIVACY_MODE_TRUNCATE) return truncationLabel(truncationPrecision);
  if (mode == PRIVACY_MODE_ORIGINAL) return "The GPS device actual Location";
  return "Unknown";
}

void Privacy::buildCurrentJson(JsonObject out, const String& mode, int truncationPrecision,
                               double noiseRadiusMeters) {
  out["name"] = modeName(mode);
  out["label"] = anonymizationLabel(mode);
  out["setting"] = settingDetail(mode, truncationPrecision, noiseRadiusMeters);
  out["mode"] = mode;
  out["truncation_precision"] = truncationPrecision;
  out["noise_radius_meters"] = noiseRadiusMeters;
}

void Privacy::buildOptionsJson(JsonArray out) {
  JsonObject noise = out.add<JsonObject>();
  noise["mode"] = PRIVACY_MODE_RANDOM_NOISE;
  noise["name"] = "Random Noise";
  noise["label"] = "Better anonymization";
  JsonObject noiseParams = noise["parameters"].to<JsonObject>();
  JsonObject noiseRadius = noiseParams["noise_radius_meters"].to<JsonObject>();
  noiseRadius["type"] = "number";
  noiseRadius["unit"] = "m";
  noiseRadius["default"] = DEFAULT_NOISE_RADIUS_METERS;
  noiseRadius["min"] = MIN_NOISE_RADIUS_METERS;
  noiseRadius["max"] = MAX_NOISE_RADIUS_METERS;

  JsonObject trunc = out.add<JsonObject>();
  trunc["mode"] = PRIVACY_MODE_TRUNCATE;
  trunc["name"] = "Truncate Coordinates";
  trunc["label"] = "Good anonymization";
  JsonObject truncParams = trunc["parameters"].to<JsonObject>();
  JsonObject truncPrec = truncParams["truncation_precision"].to<JsonObject>();
  truncPrec["type"] = "integer";
  truncPrec["default"] = 3;
  truncPrec["min"] = 1;
  truncPrec["max"] = 6;
  JsonArray choices = truncPrec["options"].to<JsonArray>();
  for (int p = 1; p <= 6; ++p) {
    JsonObject c = choices.add<JsonObject>();
    c["precision"] = p;
    c["setting"] = truncationLabel(p);
  }

  JsonObject full = out.add<JsonObject>();
  full["mode"] = PRIVACY_MODE_ORIGINAL;
  full["name"] = "Full Precision";
  full["label"] = "No anonymization";
  full["setting"] = "The GPS device actual Location";
  full["parameters"].to<JsonObject>();
}
