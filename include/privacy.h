#pragma once

#include <Arduino.h>
#include <ArduinoJson.h>

struct GpsFix {
  double latitude = 0.0;
  double longitude = 0.0;
  bool valid = false;
  uint32_t satellites = 0;
  double altitude_m = 0.0;
  bool altitude_valid = false;
  double speed_kmh = 0.0;
  bool speed_valid = false;
  double course_deg = 0.0;
  bool course_valid = false;
  double hdop = 0.0;
  bool hdop_valid = false;
  uint32_t age_ms = 0;  // age of location reading; 0xFFFFFFFF if unknown
};

class Privacy {
 public:
  static GpsFix apply(const GpsFix& input, const String& mode, int truncationPrecision,
                      double noiseRadiusMeters);

  static const char* modeName(const String& mode);
  static const char* anonymizationLabel(const String& mode);
  static String settingDetail(const String& mode, int truncationPrecision,
                              double noiseRadiusMeters);

  static void buildCurrentJson(JsonObject out, const String& mode, int truncationPrecision,
                               double noiseRadiusMeters);
  static void buildOptionsJson(JsonArray out);

 private:
  static GpsFix applyRandomNoise(const GpsFix& input, double radiusMeters);
  static GpsFix truncateCoordinates(const GpsFix& input, int precision);
};
