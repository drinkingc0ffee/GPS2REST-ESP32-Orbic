/*
 * GPS UART smoke test — ESP32-C3 SuperMini (HW-466AB)
 *
 * Validates wiring only:
 *   GPS TX -> GPIO4 (ESP RX)
 *   GPS RX -> GPIO5 (ESP TX, optional)
 *   GND    -> GND
 *   VCC    -> 3V3 (or 5V if module requires it; keep ESP RX at 3.3V levels)
 *
 * Success criteria (serial @ 115200 over USB-C):
 *   1) "chars from GPS" count increases
 *   2) NMEA lines like $GPRMC / $GPGGA appear
 *   3) After outdoor/sky view: TinyGPS reports a valid lat/lon
 */

#include <Arduino.h>
#include <HardwareSerial.h>
#include <TinyGPSPlus.h>

#ifndef GPS_UART_NUM
#define GPS_UART_NUM 1
#endif
#ifndef GPS_RX_PIN
#define GPS_RX_PIN 4
#endif
#ifndef GPS_TX_PIN
#define GPS_TX_PIN 5
#endif
#ifndef GPS_BAUD
#define GPS_BAUD 9600
#endif

HardwareSerial GpsSerial(GPS_UART_NUM);
TinyGPSPlus gps;

uint32_t charsSeen = 0;
uint32_t lastStatusMs = 0;
String lineBuf;

void setup() {
  Serial.begin(115200);
  delay(800);
  Serial.println();
  Serial.println(F("=== GPS UART smoke test (no GPS2REST) ==="));
  Serial.printf("UART%d  RX=GPIO%d  TX=GPIO%d  baud=%d\n", GPS_UART_NUM, GPS_RX_PIN, GPS_TX_PIN,
                GPS_BAUD);
  Serial.println(F("Waiting for NMEA from GPS module..."));
  Serial.println(F("(No fix yet is OK indoors — look for $GPxxx lines first.)"));
  Serial.println();

  GpsSerial.begin(GPS_BAUD, SERIAL_8N1, GPS_RX_PIN, GPS_TX_PIN);
  lastStatusMs = millis();
}

void printStatus() {
  Serial.println(F("--- status ---"));
  Serial.printf("chars_from_gps=%lu  sentences_ok=%lu  failed_checksum=%lu\n",
                static_cast<unsigned long>(charsSeen),
                static_cast<unsigned long>(gps.passedChecksum()),
                static_cast<unsigned long>(gps.failedChecksum()));
  if (gps.location.isValid()) {
    Serial.printf("FIX lat=%.6f lon=%.6f sats=%d\n", gps.location.lat(), gps.location.lng(),
                  gps.satellites.value());
  } else {
    Serial.println(F("FIX: none yet (need sky view / antenna)"));
  }
  if (charsSeen == 0) {
    Serial.println(F("HINT: 0 chars — check GPS TX->GPIO4, common GND, module power, baud 9600"));
  }
  Serial.println();
}

void loop() {
  while (GpsSerial.available() > 0) {
    const char c = static_cast<char>(GpsSerial.read());
    charsSeen++;
    gps.encode(c);

    // Echo complete NMEA lines for wiring proof
    if (c == '\n') {
      lineBuf.trim();
      if (lineBuf.startsWith("$")) {
        Serial.print(F("NMEA "));
        Serial.println(lineBuf);
      }
      lineBuf = "";
    } else if (c != '\r') {
      if (lineBuf.length() < 120) lineBuf += c;
    }
  }

  if (millis() - lastStatusMs >= 5000) {
    lastStatusMs = millis();
    printStatus();
  }
}
