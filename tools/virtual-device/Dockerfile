FROM python:3.12-slim

WORKDIR /app
COPY app/ /app/

ENV HTTP_HOST=0.0.0.0 \
    HTTP_PORT=8765 \
    PULL_ENABLED=1 \
    PUSH_ENABLED=1 \
    GPS_URL=http://ingest:8080/api/v2/gps \
    FREQUENCY_SECONDS=15 \
    JWT_ENABLED=1 \
    JWT_PIN=12345678 \
    PRIVACY_MODE=random_noise \
    GPS_LAT=40.7128 \
    GPS_LON=-74.0060

EXPOSE 8765
CMD ["python3", "device.py"]
