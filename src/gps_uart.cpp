#include "gps_uart.h"

#include <HardwareSerial.h>
#include <TinyGPSPlus.h>

#include "config.h"
#include "time_service.h"

namespace {
HardwareSerial GpsSerial(GPS_UART_NUM);
TinyGPSPlus gps;
}  // namespace

void GpsUart::begin() {
#if defined(FAKE_GPS_FIX) && FAKE_GPS_FIX
  fix_.latitude = FAKE_GPS_LAT;
  fix_.longitude = FAKE_GPS_LON;
  fix_.valid = true;
  fix_.satellites = 8;
  fix_.altitude_m = 12.0;
  fix_.altitude_valid = true;
  fix_.speed_kmh = 0.0;
  fix_.speed_valid = true;
  fix_.course_deg = 0.0;
  fix_.course_valid = true;
  fix_.hdop = 1.2;
  fix_.hdop_valid = true;
  fix_.age_ms = 0;
  Serial.printf("[gps] FAKE fix lat=%.6f lon=%.6f (network test build)\n", fix_.latitude,
                fix_.longitude);
#else
  GpsSerial.begin(GPS_BAUD, SERIAL_8N1, GPS_RX_PIN, GPS_TX_PIN);
  Serial.printf("[gps] UART%d on RX=%d TX=%d @ %d baud\n", GPS_UART_NUM, GPS_RX_PIN, GPS_TX_PIN,
                GPS_BAUD);
#endif
}

void GpsUart::loop() {
#if defined(FAKE_GPS_FIX) && FAKE_GPS_FIX
  // Keep injecting a valid fix so the send loop can exercise REST without UART GPS.
  fix_.latitude = FAKE_GPS_LAT;
  fix_.longitude = FAKE_GPS_LON;
  fix_.valid = true;
  fix_.satellites = 8;
  fix_.altitude_m = 12.0;
  fix_.altitude_valid = true;
  fix_.speed_kmh = 0.0;
  fix_.speed_valid = true;
  fix_.course_deg = 0.0;
  fix_.course_valid = true;
  fix_.hdop = 1.2;
  fix_.hdop_valid = true;
  fix_.age_ms = 0;
#else
  while (GpsSerial.available() > 0) {
    if (gps.encode(GpsSerial.read())) {
      if (gps.location.isValid()) {
        fix_.latitude = gps.location.lat();
        fix_.longitude = gps.location.lng();
        fix_.valid = true;
        fix_.age_ms = gps.location.age();
      }
      if (gps.date.isValid() && gps.time.isValid()) {
        TimeService::maybeSyncFromGps(
            gps.date.year(), gps.date.month(), gps.date.day(), gps.time.hour(), gps.time.minute(),
            gps.time.second(), max(gps.date.age(), gps.time.age()), gps.location.isValid());
      }
      if (gps.satellites.isValid()) {
        fix_.satellites = gps.satellites.value();
      }
      if (gps.altitude.isValid()) {
        fix_.altitude_m = gps.altitude.meters();
        fix_.altitude_valid = true;
      }
      if (gps.speed.isValid()) {
        fix_.speed_kmh = gps.speed.kmph();
        fix_.speed_valid = true;
      }
      if (gps.course.isValid()) {
        fix_.course_deg = gps.course.deg();
        fix_.course_valid = true;
      }
      if (gps.hdop.isValid()) {
        fix_.hdop = gps.hdop.hdop();
        fix_.hdop_valid = true;
      }
    }
  }
#endif
}
