# Local production-style HTTPS entry (step 6.3)

The production Compose now exposes only NGINX, on **loopback** ports 80 and
443. This is a local deployment, not a public AWS endpoint. Development Compose
and `nginx/backend.conf` retain their existing HTTP behavior.

- `https://localhost/` serves the frontend, including SPA routes such as `/lab`.
- `/backend/` preserves the full path and query string and uses three equal-weight
  upstreams (default round robin). Retries are disabled to avoid replaying writes.
- `/swagger-ui/` and `/api-docs/openapi.json` still reach the backend.
- HTTP redirects to the fixed `https://localhost` origin, preserving the request URI.
- Forwarded protocol is HTTPS. Client-supplied forwarding headers are overwritten.
- Lab responses are not buffered. An idle upstream still has a 60-second timeout.
- Access logs omit query strings; error logs suppress request-level errors, which
  may contain OAuth callback credentials. This trades detailed proxy diagnostics
  for credential protection.

Generate a 30-day self-signed certificate:

```sh
sh scripts/create_local_tls.sh
```

Files live in ignored `.runtime/tls/`; the script refuses to replace existing
files. Trust the certificate only for local testing, using your browser/OS local
trust workflow. For command-line verification, use `curl --cacert
.runtime/tls/localhost.crt https://localhost/`. Do not disable TLS verification as
a deployment solution. Regenerate after expiry; retain no old private key in Git.

Before starting, follow [runtime configuration](runtime-configuration.md).
In Auth0, configure callback `https://localhost/backend/auth0/callback`, logout
URL `https://localhost/`, and web origin `https://localhost`. The frontend loads
`/config.json` at runtime; Compose mounts a public file containing only
`{"backend_url":"/backend"}`. Secrets never belong in that file.

After configuring credentials and certificates:

```sh
docker compose --env-file .runtime/production.env -f docker-compose-prod.yml config --quiet
docker compose --env-file .runtime/production.env -f docker-compose-prod.yml up -d --build
```

Ports 80/443 must be available. Stop conflicting development services before
starting production. Do not run `down --volumes`: the existing database must be
preserved. Applying these changes recreates affected services; source edits alone
do not alter a running container's bindings.

## Verification

```sh
python3 scripts/check_production_edge.py
```

This uses the actual production NGINX configuration, a real TLS handshake with
certificate verification, three fixture backend processes and the actual frontend
NGINX SPA configuration. It asserts redirects, frontend configuration, `/lab`, API
path/query preservation, forwarded HTTPS and equal distribution over nine requests.
It creates a separate Docker network and random loopback ports and cleans up its
containers. It makes no OpenWeather/Auth0/Claude requests and does not recreate
application containers. Images `nginx:1.28-alpine` and
`weatherapp-python_claude:latest` must already be available.

This does not prove live Auth0 login or browser trust installation. Local HTTPS
is not a substitute for a publicly trusted certificate, a real domain and the
separate network segmentation planned in step 6.2.
