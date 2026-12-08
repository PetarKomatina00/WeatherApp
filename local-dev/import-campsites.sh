#!/usr/bin/env bash
set -euo pipefail
SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
source "$SCRIPT_DIR/bootstrap.sh"
ensure_local_tools import "$@"
exec python3 "$SCRIPT_DIR/run.py" import "$@"
