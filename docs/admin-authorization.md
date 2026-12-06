# Admin authorization for API logs

## Contract

`GET /backend/api/logs?limit=10` requires a private `access_token` cookie with a
valid RS256 JWT for the configured Auth0 issuer and audience. `AdminGuard`
delegates authentication to `User`, then checks only the exact, case-sensitive
`admin` role in the `https://rust-weather-api.com/roles` array.

- Missing or invalid authentication: HTTP 401.
- Valid user without that role, including an absent custom claim: HTTP 403.
- An administrator: HTTP 200 and the existing database result.
- An administrator with a limit outside 0..=100: HTTP 400.

An unnamespaced `roles` claim, permissions, `superadmin`, and uppercase `ADMIN`
do not grant access. The claim URL is a JWT namespace, not a URL fetched by the
guard. Roles are trusted only after signature, issuer, audience, expiration and
subject validation. The per-request cache stores that verified result; it is not
shared across requests or users. The guard runs before the database guard.

## Changes and first-problem review

The user's removal of the legacy `Bearer secret-token` bypass and existing limit
validation are preserved in this change. Tests prove the header no longer grants
access. Invalid JWT input and JWKS failures now return errors rather than
panicking in `validate_token`; JWKS HTTP has a bounded timeout/body and no redirects.
Decoded claims are no longer printed by the User guard.

This is not completion of the entire authentication-hardening plan. Lab and
legacy auth validators remain separate; shared JWKS caching/rotation policy,
UserProfile error handling, distinguishing infrastructure failures from invalid
credentials, OAuth cookie/logging changes and the other production problems are
outside this step. Production readiness is not claimed.

## Automated proof

Tests live in `backend/src/tests/admin_guard_test.rs`, separately from production
implementation. They use committed public test RSA fixtures, never real tokens.
A test-only request fairing supplies the result of the same signature/claims
validator using a local public key, replacing Auth0 JWKS lookup. Cookies, User,
AdminGuard, Rocket routing and (in database tests) the real logs handler/query
are exercised. A separate malformed-cookie test uses User with no fixture fairing.
No test identity injection or fixed-key authentication is installed in production.
Live Auth0 login and a running application's cookies are not verified by these tests.

```sh
cargo test --locked -p backend admin_guard_test
cargo test --locked -p backend lab_auth
```

The two PostgreSQL checks are explicitly ignored unless enabled. Use a disposable
PostgreSQL instance; do not point TEST_DATABASE_URL at production:

```sh
docker run -d --name weather-admin-guard-test \
  -e POSTGRES_PASSWORD=fixture-password -e POSTGRES_DB=admin_guard_test \
  -p 127.0.0.1:55432:5432 postgres:17
# Wait until this reports accepting connections:
docker exec weather-admin-guard-test pg_isready -U postgres -d admin_guard_test

docker exec -i weather-admin-guard-test psql -v ON_ERROR_STOP=1 -U postgres -d admin_guard_test < backend/migrations/2025-06-18-063716_create_api_logs/up.sql
docker exec -i weather-admin-guard-test psql -v ON_ERROR_STOP=1 -U postgres -d admin_guard_test < backend/migrations/2025-06-19-091601_add_default_to_logs_id/up.sql
docker exec -i weather-admin-guard-test psql -v ON_ERROR_STOP=1 -U postgres -d admin_guard_test < backend/migrations/2025-06-19-094253_add_default_now_to_timestamp/up.sql

TEST_DATABASE_URL=postgres://postgres:fixture-password@127.0.0.1:55432/admin_guard_test \
  cargo test --locked -p backend admin_guard_test -- --include-ignored

docker rm -f -v weather-admin-guard-test
```

Verification on December 6, 2026: all six admin tests passed, including both real
PostgreSQL checks, using a fresh isolated container with the existing migrations.
