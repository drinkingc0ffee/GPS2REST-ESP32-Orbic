#pragma once

#include "privacy.h"

class GpsClient {
 public:
  // Mode 2 (push): POST privacy-filtered fix to configured host.
  // Uses JWT Bearer unless JWT is explicitly disabled.
  static bool sendFix(const GpsFix& raw);
};
