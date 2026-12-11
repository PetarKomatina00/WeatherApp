#!/usr/bin/env bash
set -euo pipefail
# Refreshing/importing the campsite JSON is unrelated to forecast retention.
# This command previews expired forecast snapshots in the running PRIVATE native
# local-dev database. Add --apply to delete snapshots older than 48 hours.
# It never starts/stops PostgreSQL and never targets the Docker database.
SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
exec python3 "$SCRIPT_DIR/run.py" cleanup "$@"
