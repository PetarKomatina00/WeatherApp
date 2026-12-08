# Runtime configuration (step 6.4)

An image contains executable code and safe defaults. Deployment-specific values
are supplied when creating containers. Previously the production image copied the
developer's `Rocket.toml`, including an OAuth client secret, and Compose embedded
the database password. Changing credentials could require a rebuild, and someone
with the image could retrieve the secret. The current production image copies
only `config/Rocket.production.toml` (listen address and port).

`backend/Rocket.toml` is excluded from the root Docker build context; development
images receive the same safe defaults and development Compose can still mount the
local file. The OAuth client secret is read from `CLIENT_SECRET` at startup.
Its committed local-file copy has been removed. Root and Python build contexts
exclude `.env` files. `.runtime/` is excluded from Git and root image builds.

**Rotate the Auth0 client secret that existed in the tracked Rocket configuration.**
Removing it now does not erase previous commits or old image layers. This change
does not rewrite Git history or revoke credentials on your behalf.

## Supply runtime values

```sh
mkdir -p .runtime
chmod 700 .runtime
cp .env.example .runtime/production.env
chmod 600 .runtime/production.env
```

Edit that file locally. Generate `ROCKET_SECRET_KEY` using `openssl rand -base64
32`. The key must remain identical on all three backends and stable across
restarts: otherwise one instance cannot decrypt another's authentication cookies.
Changing it logs existing users out. Never paste generated keys into issue logs.

`POSTGRES_PASSWORD` must match the **existing** database password. It initializes a
new PostgreSQL volume but does not change a role password in an existing volume.
Set `DATABASE_URL` to the same credentials using hostname `postgres` and database
`weather_app_db`. Percent-encode reserved characters in the URL password. Runtime
backends, Rocket's pool and migration process use that same URL. Credential
rotation and separate database roles require a separately planned migration.

Use an Auth0 **application client secret**, not an access token, for
`CLIENT_SECRET`. Production Compose explicitly supplies these four required
variables and rejects absent/empty values. It also enforces production cookie
policy and the local HTTPS public URLs. Existing `backend/.env` still provides
other provider settings (`AUTH0_DOMAIN`, `CLIENT_ID`, `AUDIENCE`,
`WEATHER_API_KEY`, `WEATHER_API_URL` when needed). Keep that file private;
production overrides take precedence. Python and MCP keep their private runtime
`env_file` inputs. Claude application behavior is unchanged.

Always pass the runtime file to production commands:

```sh
docker compose --env-file .runtime/production.env -f docker-compose-prod.yml config --quiet
docker compose --env-file .runtime/production.env -f docker-compose-prod.yml up -d --build
```

Use `config --quiet`, not an unredacted `config` output in a shared terminal/log:
Compose's resolved output and Docker inspection can reveal environment secrets.
Environment variables are a first deployment step, not a secret vault. On AWS,
supply runtime secrets through Secrets Manager/SSM and the task execution role;
do not bake this local env file into an image or upload it to Git. AWS provisioning
and secret-file adapters are outside this local step.

## Verification and limitations

```sh
python3 scripts/check_runtime_configuration.py
python3 scripts/check_internal_ports.py
python3 scripts/check_production_edge.py
cargo check -p backend --offline
```

Configuration checks use dummy values, capture resolved Compose output without
printing credentials, reject each missing required variable and verify all three
instances share the supplied key, OAuth secret and database URL. They do not
validate real provider credentials, rotate existing database passwords or test
an AWS secret store. The edge test uses fixture backends; live login needs the
Auth0 configuration and browser certificate trust described in
[local HTTPS](local-https.md).

Verified on December 8, 2026: both configuration scripts passed; the isolated
HTTPS edge integration passed; `cargo check -p backend --offline` passed; seven
`web_security_test` tests passed serially; the production backend Docker target
built successfully. Inspection of the resulting fixture image confirmed the
three-line safe Rocket configuration and absence of `/app/.env`. Existing Rust
warnings remain. The running application stack was not redeployed. Network
segmentation (6.2), image pinning/readiness (6.5), AWS deployment and live Auth0
login remain separate work; do not treat these checks as their verification.
