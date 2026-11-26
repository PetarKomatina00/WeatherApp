# Car routing

## Scope

The home page accepts origin and destination coordinates in decimal degrees and
shows a road route, distance, estimated driving duration, and a schematic SVG
preview. It does not require login or device GPS. No trip is saved.

Only car routing is supported. There is no city-name geocoding, weather analysis,
20 km sampling, truck restriction handling, traffic/closure ingestion, or navigation
map in this delivery. Duration is a provider estimate, not a live arrival guarantee.

## Provider and startup

The backend uses the [OSRM Route API](https://project-osrm.org/docs/v5.24.0/api/).
It requests one driving route with full GeoJSON geometry, and translates OSRM's
longitude/latitude arrays into named coordinate fields.

`OSRM_BASE_URL` is optional and defaults to `https://router.project-osrm.org` for
prototype use. Use a suitably operated car-profile OSRM instance for production;
the public demo is an external dependency with no application availability guarantee.
An administrator can set an HTTP(S) base URL, including a path prefix. The URL
must not contain credentials, query parameters, or fragments. No API key is needed
for the default demo. Coordinates are sent to the configured provider to calculate
the route; the new application code does not log them or persist the result.

Run the existing application through Docker Compose as described by the repository
configuration. Full backend startup still needs the existing PostgreSQL and OAuth
configuration; the routing endpoint itself does not access PostgreSQL, Redis, or
Auth0. `frontend/config.json` must point to the backend prefix, for example
`http://127.0.0.1:8000/backend`. The routing form appears on the home page.

Set `OSRM_BASE_URL` in the backend process environment (or backend `.env` used by
Compose). Recreate/restart the backend after changing its environment. No new
migration is required.

## HTTP contract

`POST /backend/routes/car`, with `Content-Type: application/json`:

```json
{
  "origin": {"latitude": 44.7866, "longitude": 20.4489},
  "destination": {"latitude": 43.3209, "longitude": 21.8958}
}
```

Success returns `distance_meters`, `duration_seconds`, `geometry` (an ordered
array of named `latitude`/`longitude` objects), and `provider` (`OSRM`). The road
endpoints may be snapped by the provider to its road network. Inputs must be
finite, in geographic range, and distinct; unknown request fields are rejected.

| Status | Meaning |
|---|---|
| 200 | Route calculated |
| 400 | Invalid JSON or coordinates |
| 404 | No route or no matching road segment |
| 502 | Invalid or oversized provider response |
| 503 | Provider unavailable or unreachable |
| 504 | Provider timeout |

Routing errors contain `code` and a user-facing `message`. Provider redirects
are not followed, response bodies are limited to 4 MiB, and requests time out
after 10 seconds. This public prototype endpoint has no application rate limiter;
add appropriate quotas before exposing it at scale. Swagger includes the contract.

## Verification and handoff

Commands:

```bash
cargo test --locked -p shared
cargo test --locked -p backend routing_route
cargo check --locked -p frontend --target wasm32-unknown-unknown
```

On November 2, 2026, shared validation tests, isolated backend routing HTTP tests
with a local fake OSRM server, and the frontend WASM check passed. The HTTP tests
exercise actual provider HTTP calls locally, but do not require a real database,
Redis, Auth0, or the public provider. Local socket binding required execution
outside the restricted sandbox. Existing project compiler warnings remain.

A separate live request to the default public OSRM server using its documented
Berlin sample coordinates succeeded. This verifies provider availability and
response shape, not full application integration. Docker Compose reported no
running services; integrated application startup and browser interaction were not
verified. No database migration or live login check was performed.

The user authorized implementation but has not yet reviewed/accepted the result.
No commit or push was made. Next: user code review and running the form against
the configured backend; then separately approve route sampling and timed forecasts.
