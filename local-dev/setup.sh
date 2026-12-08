#!/usr/bin/env bash
# Install native development tools on Ubuntu/Debian as the invoking user.
set -euo pipefail
export PATH="${CARGO_HOME:-$HOME/.cargo}/bin:$PATH"
CHECK_ONLY=false
MODE=start
while (($#)); do
  case "$1" in
    --check) CHECK_ONLY=true ;;
    --mode) shift; MODE="${1:?Missing setup mode}" ;;
    --help) echo 'Usage: setup.sh [--check] [--mode start|import|validate]'; exit 0 ;;
    *) echo "Unknown setup option: $1" >&2; exit 2 ;;
  esac
  shift
done
case "$MODE" in start|import|validate) ;; *) echo 'Invalid setup mode' >&2; exit 2 ;; esac
if [[ "$(id -u)" == 0 ]]; then
  echo 'Run local-dev as your normal user, without sudo. Only package installation uses sudo.' >&2
  exit 1
fi
if [[ ! -f /etc/os-release ]]; then echo 'Automatic setup requires Ubuntu/Debian.' >&2; exit 1; fi
. /etc/os-release
case "${ID:-}:${ID_LIKE:-}" in ubuntu:*|debian:*|*:*debian*) ;; *) echo 'Automatic setup supports Ubuntu/Debian only; see local-dev/README.md.' >&2; exit 1 ;; esac
packages=(build-essential pkg-config libssl-dev libpq-dev ca-certificates curl python3)
if [[ "$MODE" != validate ]]; then packages+=(postgresql postgresql-client python3-venv); fi
if [[ "$MODE" == start ]]; then packages+=(redis-server); fi
missing=()
for package in "${packages[@]}"; do
  if [[ "$(dpkg-query -W -f='${Status}' "$package" 2>/dev/null || true)" != 'install ok installed' ]]; then missing+=("$package"); fi
done
need_rust=false; need_wasm=false; need_diesel=false; need_trunk=false
if ! command -v cargo >/dev/null || ! command -v rustup >/dev/null; then need_rust=true; fi
if [[ "$MODE" == start ]]; then
  if ! command -v rustup >/dev/null || ! rustup target list --installed | grep -qx wasm32-unknown-unknown; then need_wasm=true; fi
  if ! command -v trunk >/dev/null; then need_trunk=true; fi
fi
if [[ "$MODE" != validate ]] && ! command -v diesel >/dev/null; then need_diesel=true; fi
if ((${#missing[@]}==0)) && ! $need_rust && ! $need_wasm && ! $need_diesel && ! $need_trunk; then
  exit 0
fi
if $CHECK_ONLY; then
  ((${#missing[@]}==0)) || echo "Missing system packages: ${missing[*]}" >&2
  ! $need_rust || echo 'Missing Rust/Cargo toolchain.' >&2
  ! $need_wasm || echo 'Missing Rust WASM target.' >&2
  ! $need_diesel || echo 'Missing Diesel CLI.' >&2
  ! $need_trunk || echo 'Missing Trunk.' >&2
  exit 1
fi
if ((${#missing[@]})); then
  echo "Installing system packages (sudo required): ${missing[*]}"
  sudo apt-get update
  sudo apt-get install -y -- "${missing[@]}"
fi
if $need_rust; then
  echo 'Installing Rust toolchain for the current user…'
  installer="$(mktemp)"
  trap 'rm -f -- "$installer"' EXIT
  curl --proto '=https' --tlsv1.2 --fail --location https://sh.rustup.rs -o "$installer"
  sh "$installer" -y --profile minimal --default-toolchain stable --no-modify-path
  rm -f -- "$installer"
  trap - EXIT
fi
if $need_wasm; then rustup target add wasm32-unknown-unknown; fi
if $need_diesel; then cargo install diesel_cli --version '~2.2' --no-default-features --features postgres --locked; fi
if $need_trunk; then cargo install trunk --version 0.21.14 --locked; fi
echo 'Native development prerequisites installed.'
