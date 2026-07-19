#pragma once

#include "privacy.h"

// Local REST API (never accepts JWT PIN or WiFi secrets):
//   GET  /                   — activity dashboard (HTML, auto-refresh)
//   GET  /status             — activity JSON (last push, log)
//   GET  /time               — current Unix UTC time as plain text
//   GET  /location           — pull privacy-filtered GPS (JWT unless disabled)
//   GET  /privacy            — current privacy settings
//   GET  /privacy/settings   — options + current (JWT unless disabled)
//   POST /privacy/settings   — change mode / parameters (JWT unless disabled)
// JWT PIN provisioning: USB serial only (see UsbConfig / config app).
class PrivacyServer {
 public:
  using FixProvider = GpsFix (*)();

  static void begin(FixProvider getFix);
  static void loop();
};
