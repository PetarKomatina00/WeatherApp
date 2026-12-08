#!/bin/sh
# Local development certificate only; never use this self-signed key publicly.
set -eu
cd "$(dirname "$0")/.."
umask 077
mkdir -p .runtime/tls
if [ -e .runtime/tls/localhost.key ] || [ -e .runtime/tls/localhost.crt ]; then
    echo 'Certificate files already exist; refusing to overwrite.' >&2
    exit 1
fi
openssl req -x509 -newkey rsa:2048 -sha256 -nodes -days 30 \
    -subj /CN=localhost \
    -addext 'subjectAltName=DNS:localhost,IP:127.0.0.1' \
    -keyout .runtime/tls/localhost.key -out .runtime/tls/localhost.crt
