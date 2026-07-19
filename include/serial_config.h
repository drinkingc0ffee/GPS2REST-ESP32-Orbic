#pragma once

// USB/serial console provisioning (desktop config app).
// Named UsbConfig — Arduino core already defines enum SerialConfig.
class UsbConfig {
 public:
  static void begin();
  static void loop();  // drain Serial; handle one line commands
};
