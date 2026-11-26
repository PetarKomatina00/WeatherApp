"""Run the real NGINX + three Rocket replicas against an isolated counted mock.

Requires Docker Compose v2 and Python 3. Uses no real weather API credentials.
All containers, networks, and volumes created by this run are removed on exit.
"""

import argparse
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
import json
from pathlib import Path
import subprocess
import threading
import time
from urllib.request import ProxyHandler, build_opener
import uuid


ROOT = Path(__file__).resolve().parents[1]
COMPOSE = ROOT / "tests/integration/single_flight/compose.yml"
EXPECTED = {"backend-1", "backend-2", "backend-3"}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--skip-build", action="store_true",
                        help="Reuse the test image only when it already matches current source")
    args = parser.parse_args()
    project = "weather-flight-test-" + uuid.uuid4().hex[:12]
    prefix = ["docker", "compose", "-p", project, "-f", str(COMPOSE)]

    def compose(*arguments, capture=False):
        return subprocess.run(prefix + list(arguments), check=True, text=True,
                              stdout=subprocess.PIPE if capture else None,
                              timeout=1200).stdout

    def provider_calls(city):
        # The mock has no host port. Query it inside its own container.
        output = compose("exec", "-T", "provider", "python", "-c",
                         "import urllib.request; print(urllib.request.urlopen('http://127.0.0.1:8080/calls', timeout=2).read().decode())",
                         capture=True)
        return json.loads(output).get(city, 0)

    try:
        if not args.skip_build:
            compose("build", "backend-1")
        compose("up", "-d", "--no-build")
        published = compose("port", "nginx", "80", capture=True).strip()
        if not published.startswith("127.0.0.1:") or not published.rsplit(":", 1)[-1].isdigit():
            raise RuntimeError("NGINX must publish a valid loopback port")
        base = "http://" + published

        def request(path):
            # Ignore workstation HTTP_PROXY settings for loopback traffic.
            with build_opener(ProxyHandler({})).open(base + path, timeout=25) as response:
                return response.headers.get("X-Backend-Instance"), json.load(response)

        deadline = time.monotonic() + 90
        seen = set()
        while time.monotonic() < deadline:
            try:
                instance, _ = request("/api-docs/openapi.json")
                if instance in EXPECTED:
                    seen.add(instance)
                if seen == EXPECTED:
                    break
            except (OSError, ValueError):
                pass
            time.sleep(0.2)
        else:
            raise RuntimeError(f"Replicas did not become ready; observed {sorted(seen)}")

        city = "integration-" + uuid.uuid4().hex
        if provider_calls(city) != 0:
            raise RuntimeError("Test must start without prior provider calls")

        def batch():
            barrier = threading.Barrier(30, timeout=10)

            def fetch(_):
                barrier.wait()
                return request("/backend/fetch/" + city)

            with ThreadPoolExecutor(max_workers=30) as executor:
                return list(executor.map(fetch, range(30)))

        first = batch()
        counts = Counter(instance for instance, _ in first)
        if set(counts) != EXPECTED or any(count != 10 for count in counts.values()):
            raise RuntimeError(f"Expected round robin distribution 10/10/10: {dict(counts)}")
        expected = {
            "id": 123, "name": city, "cod": 200, "timezone": 0,
            "coord": {"lon": 20.0, "lat": 44.0},
            "sys": {"sunrise": 100, "sunset": 200},
            "main": {"temp": 21.5, "feels_like": 20.0, "temp_min": 19.0,
                     "temp_max": 23.0, "humidity": 55},
        }
        if any(body != expected for _, body in first):
            raise RuntimeError("Cold-cache responses differ from the provider payload")
        if provider_calls(city) != 1:
            raise RuntimeError("Expected exactly one upstream call for 30 cold-cache requests")
        print(f"PASS cold cache: 30 HTTP 200 responses, replicas={dict(sorted(counts.items()))}, provider calls=1", flush=True)

        cached = batch()
        if any(instance not in EXPECTED or body != expected for instance, body in cached):
            raise RuntimeError("Cached responses differ from the published result")
        if provider_calls(city) != 1:
            raise RuntimeError("Cache-hit requests must not call the provider again")
        print("PASS warm cache: 30 HTTP 200 responses, provider calls still=1", flush=True)
    finally:
        # Unique project name: never shuts down the user's regular Compose stack.
        compose("down", "--volumes", "--remove-orphans")


if __name__ == "__main__":
    try:
        main()
    except (OSError, RuntimeError, subprocess.SubprocessError) as error:
        raise SystemExit(f"FAIL: {error}") from None
