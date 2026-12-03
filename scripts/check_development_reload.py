"""Verify actual development mounts, three Rocket replicas and source-triggered restarts.

Uses a unique Docker project and dummy configuration/storage, never the running
application stack. Touches only main.rs mtime and restores it; code is unchanged.
Requires the development image built by `docker compose build backend-1`.
"""
import copy
import json
import os
from pathlib import Path
import subprocess
import tempfile
import time
from urllib.request import ProxyHandler, build_opener
import uuid

ROOT = Path(__file__).resolve().parents[1]


def command(args):
    return subprocess.check_output(args, text=True, stderr=subprocess.PIPE, timeout=600)


def main():
    dev = json.loads(command(["docker", "compose", "-f", str(ROOT / "docker-compose.yml"), "config", "--format", "json"]))
    fixture = json.loads(command(["docker", "compose", "-f", str(ROOT / "tests/integration/single_flight/compose.yml"), "config", "--format", "json"]))
    project = "weather-dev-check-" + uuid.uuid4().hex[:12]
    probe = ROOT / "backend/src/main.rs"
    original = probe.stat()
    ids = {}
    with tempfile.TemporaryDirectory(prefix="weather-dev-check-") as temporary:
        folder = Path(temporary)
        empty_env = folder / "test.env"
        empty_env.write_text("# Dummy development test environment\n")
        model = {"services": {}, "networks": fixture["networks"], "volumes": {}}
        for network in model["networks"].values():
            network.pop("name", None)
        for name in ("nginx", "redis", "postgres", "provider"):
            model["services"][name] = copy.deepcopy(fixture["services"][name])
        # Use the development NGINX config/mount, but the fixture's random ingress port.
        model["services"]["nginx"]["volumes"] = dev["services"]["nginx"]["volumes"]
        for index in range(1, 4):
            name = f"backend-{index}"
            service = copy.deepcopy(dev["services"][name])
            service.pop("build", None)
            service.pop("env_file", None)
            service["environment"] = fixture["services"][name]["environment"]
            service["depends_on"] = fixture["services"][name]["depends_on"]
            service["volumes"] = [volume for volume in service["volumes"]
                                  if volume["target"] not in {"/app/backend/Rocket.toml", "/app/backend/.env"}]
            service["environment"]["CARGO_NET_OFFLINE"] = "true"
            service["volumes"] += [
                {"type": "bind", "source": str(ROOT / "tests/integration/single_flight/Rocket.toml"), "target": "/app/backend/Rocket.toml", "read_only": True},
                {"type": "bind", "source": str(empty_env), "target": "/app/backend/.env", "read_only": True},
            ]
            for volume in service["volumes"]:
                if volume["type"] == "volume":
                    model["volumes"][volume["source"]] = {}
            model["services"][name] = service
        configuration = folder / "compose.json"
        configuration.write_text(json.dumps(model))
        prefix = ["docker", "compose", "-p", project, "-f", str(configuration)]

        def compose(*args):
            try:
                return command(prefix + list(args))
            except subprocess.CalledProcessError as error:
                # This generated project contains only dummy fixture credentials.
                raise RuntimeError(error.stderr.strip()) from None

        def pids():
            result = {}
            for name, identifier in ids.items():
                rows = command(["docker", "top", identifier, "-eo", "pid,comm"]).splitlines()[1:]
                matching = [row.split()[0] for row in rows if row.split()[-1] == "backend"]
                if len(matching) != 1:
                    return {}
                result[name] = matching[0]
            return result

        def ready(base, timeout=150):
            seen = set()
            until = time.monotonic() + timeout
            while time.monotonic() < until:
                try:
                    with build_opener(ProxyHandler({})).open(base + "/api-docs/openapi.json", timeout=3) as response:
                        response.read()
                        seen.add(response.headers.get("X-Backend-Instance"))
                    if seen == {"backend-1", "backend-2", "backend-3"} and pids():
                        return
                except OSError:
                    pass
                time.sleep(0.3)
            raise RuntimeError("All three development replicas did not become ready")

        try:
            compose("up", "-d", "--no-build")
            for index in range(1, 4):
                name = f"backend-{index}"
                ids[name] = compose("ps", "-q", name).strip()
            base = "http://" + compose("port", "nginx", "80").strip()
            ready(base)
            before = pids()
            print("PASS: actual development Compose mounts serve all three backend identities through NGINX", flush=True)
            os.utime(probe, None)
            until = time.monotonic() + 180
            while time.monotonic() < until:
                after = pids()
                if after and all(after[name] != before[name] for name in before):
                    ready(base)
                    break
                time.sleep(0.5)
            else:
                raise RuntimeError("Source edit did not restart all three Rocket processes")
            for name, identifier in ids.items():
                if compose("ps", "-q", name).strip() != identifier:
                    raise RuntimeError("Hot reload must not recreate containers")
            print("PASS: main.rs mtime change restarted all three Rocket processes without image rebuild or container recreation", flush=True)
        finally:
            try:
                compose("down", "--volumes", "--remove-orphans")
            finally:
                os.utime(probe, ns=(original.st_atime_ns, original.st_mtime_ns))


if __name__ == "__main__":
    try:
        main()
    except (OSError, RuntimeError, subprocess.SubprocessError) as error:
        # Configuration output and stderr are deliberately not printed: they may contain credentials.
        detail = str(error) if isinstance(error, RuntimeError) else type(error).__name__
        raise SystemExit(f"FAIL: {detail}") from None
