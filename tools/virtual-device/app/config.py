import os


def _bool(name: str, default: bool) -> bool:
    raw = os.environ.get(name)
    if raw is None:
        return default
    return raw.strip().lower() in ("1", "true", "yes", "on")


def _float(name: str, default: float) -> float:
    raw = os.environ.get(name)
    return float(raw) if raw is not None else default


def _int(name: str, default: int) -> int:
    raw = os.environ.get(name)
    return int(raw) if raw is not None else default


class Settings:
    def __init__(self) -> None:
        self.host = os.environ.get("HTTP_HOST", "0.0.0.0")
        self.port = _int("HTTP_PORT", 8765)

        self.pull_enabled = _bool("PULL_ENABLED", True)
        self.push_enabled = _bool("PUSH_ENABLED", True)
        self.gps_url = os.environ.get("GPS_URL", "http://ingest:8080/api/v2/gps")
        self.frequency_seconds = _int("FREQUENCY_SECONDS", 15)

        self.jwt_enabled = _bool("JWT_ENABLED", True)
        self.jwt_pin = os.environ.get("JWT_PIN", "12345678")

        self.privacy_mode = os.environ.get("PRIVACY_MODE", "random_noise")
        self.truncation_precision = _int("TRUNCATION_PRECISION", 3)
        self.noise_radius_meters = _float("NOISE_RADIUS_METERS", 111.0)

        # Virtual GPS seed / motion
        self.gps_lat = _float("GPS_LAT", 40.7128)
        self.gps_lon = _float("GPS_LON", -74.0060)
        self.gps_speed_mps = _float("GPS_SPEED_MPS", 2.5)
        self.gps_tick_seconds = _float("GPS_TICK_SECONDS", 1.0)


settings = Settings()
