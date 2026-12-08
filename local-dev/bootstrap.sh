#!/usr/bin/env bash
# Sourced by launchers; preserve cargo's symlink name (rustup is a multicall binary).
export PATH="${CARGO_HOME:-$HOME/.cargo}/bin:$PATH"
ensure_local_tools() {
  local mode="$1"
  shift
  local argument
  for argument in "$@"; do
    case "$argument" in
      --help|-h) return 0 ;;
      --dry-run) mode=validate ;;
    esac
  done
  if ! bash "$SCRIPT_DIR/setup.sh" --check --mode "$mode"; then
    bash "$SCRIPT_DIR/setup.sh" --mode "$mode"
  fi
}
