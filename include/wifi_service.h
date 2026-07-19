#pragma once

// Non-blocking Wi-Fi station connect / retry, plus helpers for USB config.
void wifiServiceBegin();
void wifiServiceLoop();
void wifiRequestReconnect();
const char* wifiStatusText();
