"""Check round-robin distribution against the actual backend through NGINX.

Uses only Python's standard library. Keep other API traffic stopped during the
check; browser requests and other clients consume upstream turns as well.
"""

import argparse
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
from http.client import HTTPConnection, HTTPSConnection
from urllib.parse import urlsplit


EXPECTED = {"backend-1", "backend-2", "backend-3"}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--base-url", default="http://127.0.0.1:8000")
    args = parser.parse_args()
    base = urlsplit(args.base_url)
    if (
        base.scheme not in {"http", "https"}
        or not base.hostname
        or base.username is not None
        or base.password is not None
        or base.path not in {"", "/"}
        or base.query
        or base.fragment
    ):
        parser.error("--base-url must be an HTTP(S) origin without credentials or a path")

    connection_type = HTTPSConnection if base.scheme == "https" else HTTPConnection

    def request(_):
        connection = connection_type(base.hostname, base.port, timeout=10)
        try:
            # Existing endpoint: no provider requests, cache mutation, or login.
            connection.request("GET", "/api-docs/openapi.json")
            response = connection.getresponse()
            instance = response.getheader("X-Backend-Instance")
            response.read()
            if response.status != 200:
                raise RuntimeError(f"Expected HTTP 200, received {response.status}")
            if instance not in EXPECTED:
                raise RuntimeError("Missing or unexpected X-Backend-Instance header")
            return instance
        finally:
            connection.close()

    def report(label, instances):
        counts = Counter(instances)
        print(f"{label}: {dict(sorted(counts.items()))}")
        expected_count = len(instances) // len(EXPECTED)
        if set(counts) != EXPECTED or any(count != expected_count for count in counts.values()):
            raise RuntimeError("Unequal distribution: ensure all replicas are healthy and other API traffic is stopped")

    sequential = [request(index) for index in range(30)]
    print("First 9 sequential responses:", " -> ".join(sequential[:9]))
    report("Sequential (30 requests)", sequential)
    with ThreadPoolExecutor(max_workers=6) as executor:
        concurrent = list(executor.map(request, range(90)))
    report("Concurrent (90 requests, 6 workers)", concurrent)
    print("PASS: all three instances returned HTTP 200 with equal distribution")

    # Check observable API behavior separately, after distribution is measured.
    for method, path, body, expected_status in [
        ("GET", "/api-docs/openapi.json", None, 200),
        ("GET", "/backend/does-not-exist", None, 404),
        ("POST", "/backend/routes/car", "{}", 404),
    ]:
        connection = connection_type(base.hostname, base.port, timeout=10)
        try:
            connection.request(method, path, body=body, headers={
                "Origin": "http://127.0.0.1:8001",
                "Content-Type": "application/json",
            })
            response = connection.getresponse()
            response.read()
            if response.status != expected_status:
                raise RuntimeError(f"{method} check expected {expected_status}, received {response.status}")
            if response.getheader("X-Backend-Instance") not in EXPECTED:
                raise RuntimeError("API response is missing its backend identity")
            exposed = response.getheader("Access-Control-Expose-Headers", "").lower().split(",")
            if "x-backend-instance" not in {header.strip() for header in exposed}:
                raise RuntimeError("CORS does not expose the backend identity")
        finally:
            connection.close()
    print("PASS: GET 200/404, retired route POST 404, and browser-visible instance headers")


if __name__ == "__main__":
    try:
        main()
    except (OSError, RuntimeError) as error:
        raise SystemExit(f"FAIL: {error}") from None
