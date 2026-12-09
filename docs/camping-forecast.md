# Campsite forecast API

Authenticated POST `/backend/camping/forecast` accepts `campsite_id`, `arrival`
and exclusive `departure`. The existing User guard and trusted browser Origin
are required before database/provider access. Supply `X-Weather-Request: 1`.

Arrival is today in Europe/Belgrade, departure is later and at most 366 days away.
Coordinates come from PostgreSQL. The server-side WEATHER_API_KEY accesses the
OpenWeather five-day/three-hour product, without One Call. Optional
CAMPING_FORECAST_API_URL overrides the forecast base URL for tests.

Apply the campsite_forecast_snapshots migration through the existing local or
Compose migration runner. Retrieved snapshots preserve timestamps, temperature,
weather IDs, rain/snow amounts, precipitation probability, wind and thunderstorm
presence. Fresh snapshots are reused for 15 minutes.

Responses mark requested stay dates available, partial or unavailable using actual
forecast timestamps and Serbian timezone/DST. Five rolling days may intersect six
calendar dates. Missing future weather remains unknown. No warning thresholds,
booking availability or weather-based ranking is inferred.

Run `cargo test -p backend camping_forecast`. The ignored HTTP/PostgreSQL test
requires TEST_FORECAST_DATABASE_URL and uses a controlled HTTP provider.
The frontend presentation is delivered separately.
