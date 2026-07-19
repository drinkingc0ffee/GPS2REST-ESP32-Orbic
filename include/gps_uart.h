#pragma once

#include "privacy.h"

class GpsUart {
 public:
  void begin();
  void loop();  // call frequently to drain UART
  GpsFix latestFix() const { return fix_; }
  bool hasFix() const { return fix_.valid; }

 private:
  GpsFix fix_;
};
