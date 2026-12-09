#!/usr/bin/env bash
# Refresh the native local PostgreSQL database from tmp/serbia-campsites.json.
# Run from the project root: ./local-dev/import-campsites.sh
# Stop local-dev/start.sh first: this command owns its temporary PostgreSQL session.
# Applies migrations, adds/updates campsites, and removes OSM records missing from
# the JSON snapshot. Other data sources are preserved; invalid/empty input is rejected.
# Stops PostgreSQL when finished, retaining the refreshed database on disk.
# This targets the native local database, not the PostgreSQL Docker container.
# Optional validation without database changes: ./local-dev/import-campsites.sh --dry-run
set -euo pipefail
SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
source "$SCRIPT_DIR/bootstrap.sh"
ensure_local_tools import "$@"
exec python3 "$SCRIPT_DIR/run.py" import "$@"
