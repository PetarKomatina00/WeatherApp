# Step 6.1: Internal services without published host ports

Production Compose no longer publishes PostgreSQL (5432), Redis (6379), Python
(8002), or MCP (8003) on the host. Backend replicas explicitly use
`PYTHON_API_URL=http://python_claude:8002`, overriding any old host-based value in
the backend env_file. Existing PostgreSQL/Redis URLs and Python's MCP URL already
use Docker service names. All three backends still share one database and Redis.

Containers on the current common Compose network continue to use service DNS and
container ports. Publishing a host port is unnecessary for this traffic. EXPOSE
metadata is not a host-port binding and does not need to be removed. Network
segmentation, one HTTPS entry point, credentials and health checks are separate
steps; no such changes were made here. NGINX/frontend host ports remain as before.
Development Compose and its published ports are unchanged.

## Verification

```sh
python3 scripts/check_internal_ports.py
python3 scripts/check_internal_ports.py --runtime
```

The first command captures resolved Compose output without printing credentials.
It asserts no internal production host-port bindings, the three backends' service
URLs, Python's MCP URL, and preservation of development service ports.

The runtime command requires locally available application images. It creates a
unique project with dummy credentials, its own PostgreSQL volume, and an internal
network with no Internet egress. Real PostgreSQL, Redis, Python and MCP processes
start without publishing any host port. Rust image containers run `sleep`; probes
run inside each backend's network namespace. These verify DNS/TCP to PostgreSQL,
Redis PING/PONG, Python's HTTP OpenAPI response, and Python-to-MCP TCP connectivity.
Docker port bindings are inspected independently. No paid API requests are made.
Test containers, network and volume are removed in cleanup.

This is a network test, not proof of the Rust request handler, SQL queries,
Anthropic generation, MCP tool execution, or full weather flow. Normal running
services are not recreated or used by the test.

On December 8, 2026, the new check first failed against the old configuration
because PostgreSQL published a host port. Both configuration and isolated runtime
checks passed after the Compose change. Python syntax and git whitespace checks
also passed. The user's existing `pull_policy: never` remains untouched locally.

## Applying the change

This commit changes configuration, not existing running containers. Published
ports disappear only when the affected production services are recreated from
the updated file. Prepare the runtime environment described in
[browser-security.md](browser-security.md) before recreating application services.
Keep the existing postgres_data volume; do not use `down --volumes` to apply this
change. There is no database migration or credential rotation in step 6.1.

Host tools can no longer connect directly through these removed mappings. Use
`docker compose -f docker-compose-prod.yml exec postgres psql ...` or an explicitly
approved temporary loopback-only override when administrative access is needed.
The current common network still permits broad container-to-container traffic;
step 6.2 will address that separately.
