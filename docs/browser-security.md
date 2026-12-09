# Browser authentication security

## Scope

This step secures OAuth login/callback, session cookies, logout, CORS and Lab
writes. Claude routes, prompts, logs and message handling are explicitly deferred.
This does not make the whole application production ready.

## Configuration before restarting

### Administrative tools

Load Balancer Lab and API logs require the exact `admin` value in the verified
access token's `https://rust-weather-api.com/roles` array. Missing roles and values
such as `user`, `superadmin`, `non-admin` or `ADMIN` grant no administrative access.
The Auth0 Action must place this claim in the access token; role changes require
a fresh login/token.

Lab authorization delegates to the existing `User` guard and `Claims::is_admin()`;
its verified subject still owns each run. All session, run, indexed-request and
event-stream endpoints enforce this rule. API logs retain `AdminGuard`. Guests
receive 401 and authenticated non-admins receive 403. The claims endpoint preserves
its original fields and adds the backend-computed `is_admin` boolean; navigation
uses this boolean instead of treating every successful claims request as admin.
Direct frontend URLs display an access-denied message without exposing data.

Verified December 9, 2026: all seven RSA fixture/HTTP authorization tests passed,
including both PostgreSQL-backed logs tests and denial on every Lab operation.
The release browser suite verified hidden admin navigation for a regular user,
403 on direct Lab access, and visible navigation/working Lab behavior for an admin.
These tests use controlled identities, not a live Auth0 account.

`WebSecurity` loads public URLs once at startup. Production is the default.
`SECURITY_MODE` accepts only `production` or `development`.

Example production values in the backend's runtime environment:

```dotenv
SECURITY_MODE=production
PUBLIC_FRONTEND_URL=https://camping.example.com/
PUBLIC_BACKEND_URL=https://camping.example.com/backend
AUTH0_DOMAIN=your-tenant.auth0.com
CLIENT_ID=your-auth0-client-id
AUDIENCE=your-api-audience
```

The existing OAuth client secret must still be configured for rocket_oauth2; do
not publish it. All replicas must use the same strong `ROCKET_SECRET_KEY` so
private cookies work across replicas. No credentials were changed in this step.

`FRONTEND_URL` is accepted as a fallback for `PUBLIC_FRONTEND_URL` only. Backend
callback URL is derived as `PUBLIC_BACKEND_URL + /auth0/callback`; provider
endpoints and client ID are derived from the same runtime configuration rather
than the old hardcoded tenant. Register that exact callback in Auth0 Allowed
Callback URLs and the normalized frontend URL (including the root `/`) in Allowed
Logout URLs. Align frontend `config.json` with the public backend URL.

Production URLs must use HTTPS. HTTP in development is restricted to loopback
hosts. Keep frontend and backend on the same site: the same host with different
ports locally, or an application domain with same-site subdomains in production.
Unrelated CloudFront/ELB default domains are not a supported cross-site-cookie
setup under SameSite=Lax; use a shared custom domain or one public origin.

Allowed CORS origins default to the configured frontend/backend origins. Add
explicit origins through comma-separated `CORS_ALLOWED_ORIGINS` when necessary.
Wildcards, credentials embedded in URLs and origins containing paths are rejected.
Use one consistent hostname locally; mixing localhost and 127.0.0.1 changes cookie
and SameSite behavior.

Development Compose sets `SECURITY_MODE=development` and public URLs on
127.0.0.1. Containers must be recreated to receive new environment variables:

```sh
docker compose up -d --force-recreate backend-1 backend-2 backend-3
```

The frontend still reloads through Trunk in development. For production, set the
runtime configuration first, rebuild backend/frontend, then recreate the replicas
and frontend using the production Compose file. No deployment was performed by
this change; existing running services were not replaced.

## Behavior and decisions

- Access tokens remain encrypted private cookies with path `/`, no Domain,
  explicit HttpOnly and SameSite=Lax. Secure is enabled for production and HTTPS.
- Cookie lifetime follows `expires_in`, capped at one day, with one-hour fallback.
  Token expiry is still validated independently on authenticated requests.
- OAuth state cookies receive the same attribute policy and a ten-minute lifetime.
  rocket_oauth2 continues to verify and consume state before exchanging the code;
  the application does not implement a second OAuth state protocol.
- Callback code, access token and cookie jar are not printed. Unused legacy OAuth
  helper logs that printed token/userinfo response bodies were removed too.
- Rocket request logging is configured at critical level because its normal
  request log includes OAuth query strings. NGINX already omits query strings.
  Sanitized structured observability can be added separately; Claude logging
  remains an explicitly deferred issue.
- OAuth/private identity/log responses use private, no-store caching; auth responses
  also set Referrer-Policy=no-referrer and X-Content-Type-Options=nosniff.
- The unused `/backend/auth0/api/token` endpoint is removed. The browser does not
  need a raw access token to use private-cookie authentication.
- Logout is POST, guarded by BrowserWrite, and returns a server-built Auth0 logout
  URL as JSON after removing the path-matched private cookie. The frontend then
  navigates to that URL. GET no longer mutates the session. Logout is idempotent
  even if the access token is expired; it does not require valid JWT claims.
- BrowserWrite requires a custom header (X-Weather-Request: 1, or existing
  X-Lab-Request: 1) and an exact trusted Origin. If Origin is absent, a trusted
  Referer origin can be used; an explicitly untrusted or null Origin never falls
  back to Referer. Missing source information is rejected.
- LabWrite delegates to BrowserWrite. Browser JavaScript supplies Origin naturally;
  CLI clients must send an allowed Origin and the custom header. Public weather
  requests and Claude endpoints are not changed by this guard.

This custom-header defense relies on the exact credentialed CORS allowlist. It
is not a synchronizer-token mechanism and does not protect against XSS or a
compromised trusted origin. SameSite is an additional defense, not the sole check.

## Verification

Tests are separate in `backend/src/tests/web_security_test.rs`. They exercise
real Rocket OAuth guards, encrypted cookies, headers, CORS, logout and LabWrite.
Only OAuth authorization/token exchange is replaced by a local fixture adapter.
They do not prove live Auth0 console configuration, real TLS termination, or a
full production login.

```sh
cargo test --locked -p backend web_security_test
cargo test --locked -p backend admin_guard_test
cargo test --locked -p backend lab_auth
cargo check --locked -p frontend --target wasm32-unknown-unknown
```

For checking captured logs, run the OAuth tests with `--nocapture --test-threads=1`.
Rocket's process-global logger can be reset by parallel test servers; serial tests
model the single application initialization and avoid that test-only interference.

Verified on December 7, 2026: seven browser-security/OAuth fixture tests passed,
including real LabWrite, missing/wrong/replayed state, cookie flags, encrypted
values, POST-only logout and configured CORS. Serialized captured logs contained
none of the fixture callback code, access token or client secret. Four admin unit
checks and three existing Lab authentication tests passed; the two PostgreSQL
admin integration checks were not rerun in this step. Frontend WASM checking,
Docker/Trunk release build and the Chromium fixture suite passed. Browser coverage
includes POST + custom header + actual browser Origin, logout error/retry and
navigation to the returned URL. Both application Compose files and the isolated
weather test Compose validated. Live Auth0, real HTTPS and a full distributed
backend run were not exercised; production runtime URLs must be set before use.
