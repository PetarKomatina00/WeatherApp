"""Check step 6.1; --runtime uses a disposable project and dummy credentials.

No normal services are recreated. Runtime probes make no paid provider requests.
Rust containers run sleep: this checks their network namespaces, not Rust HTTP.
"""
import argparse
import copy
import json
import os
from pathlib import Path
import subprocess
import tempfile
import time
import uuid
from urllib.parse import urlsplit

ROOT = Path(__file__).resolve().parents[1]
INTERNAL = ("postgres", "redis", "python_claude", "mcp_server")
BACKENDS = tuple(f"backend-{i}" for i in range(1, 4))


def command(args, timeout=180):
    environment = dict(os.environ)
    environment.update(DATABASE_URL="postgres://postgres:fixture@postgres:5432/weather_app_db",
                       POSTGRES_PASSWORD="fixture", CLIENT_SECRET="fixture",
                       ROCKET_SECRET_KEY="AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=")
    return subprocess.check_output(args, text=True, stderr=subprocess.PIPE, timeout=timeout, env=environment)


def configuration(filename):
    # Compose expands env_file credentials: capture output and never print it.
    return json.loads(command(["docker", "compose", "-f", str(ROOT / filename), "config", "--format", "json"]))


def check(config):
    services = config["services"]
    for name in INTERNAL + BACKENDS:
        if services[name].get("ports"):
            raise RuntimeError(f"Internal service publishes a host port: {name}")
    for name in BACKENDS:
        env = services[name]["environment"]
        if env.get("PYTHON_API_URL") != "http://python_claude:8002":
            raise RuntimeError(f"{name} must use Docker DNS for PYTHON_API_URL")
        if urlsplit(env["DATABASE_URL"]).hostname != "postgres":
            raise RuntimeError(f"{name} must use Docker DNS for PostgreSQL")
        for key in ("REDIS_URL", "REDIS_URL_DEV"):
            if urlsplit(env[key]).hostname != "redis":
                raise RuntimeError(f"{name} must use Docker DNS for Redis")
    if services["python_claude"]["environment"].get("MCP_SERVER_URL") != "http://mcp_server:8003/mcp":
        raise RuntimeError("Python must use Docker DNS for MCP_SERVER_URL")
    development = configuration("docker-compose.yml")
    if not all(development["services"][name].get("ports") for name in INTERNAL):
        raise RuntimeError("Development service ports must remain available")
    print("PASS: production internal services publish no host ports; DNS URLs and development ports are preserved", flush=True)


PROBE = r'''
import socket
from urllib.request import build_opener, ProxyHandler
for host, port in [('postgres',5432),('redis',6379),('python_claude',8002)]:
    socket.gethostbyname(host)
    with socket.create_connection((host,port),timeout=2) as connection:
        if host=='redis':
            connection.sendall(b'*1\r\n$4\r\nPING\r\n')
            assert connection.recv(64).startswith(b'+PONG')
with build_opener(ProxyHandler({})).open('http://python_claude:8002/openapi.json',timeout=2) as response:
    assert response.status==200
'''
MCP_PROBE = "import socket; socket.gethostbyname('mcp_server'); socket.create_connection(('mcp_server',8003),timeout=2).close()"


def runtime(config):
    project = "internal-ports-check-" + uuid.uuid4().hex[:12]
    model = {"services": {}, "networks": {"default": {"internal": True}}, "volumes": {"test_postgres": {}}}
    for name in INTERNAL + BACKENDS:
        original = config["services"][name]
        image = original.get("image", f"{config['name']}-{name}:latest")
        service = {"image": image, "pull_policy": "never", "ports": copy.deepcopy(original.get("ports", []))}
        if name in BACKENDS:
            service["command"] = ["sleep", "infinity"]
        elif name == "postgres":
            service["environment"] = {"POSTGRES_PASSWORD": "fixture-password", "POSTGRES_DB": "ports_test"}
            service["volumes"] = ["test_postgres:/var/lib/postgresql/data"]
        elif name == "python_claude":
            service["environment"] = {"ANTHROPIC_API_KEY": "fixture-only-not-a-real-key", "MCP_SERVER_URL": original["environment"]["MCP_SERVER_URL"]}
        elif name == "mcp_server":
            service["environment"] = {"WEATHER_API_KEY": "fixture-only-not-a-real-key"}
        model["services"][name] = service
    python_image = model["services"]["python_claude"]["image"]
    with tempfile.TemporaryDirectory(prefix=project) as folder:
        path = Path(folder) / "compose.json"
        path.write_text(json.dumps(model))
        prefix = ["docker", "compose", "-p", project, "-f", str(path)]
        try:
            command(prefix + ["up", "-d", "--no-build"])
            identifiers = {name: command(prefix + ["ps", "-q", name]).strip() for name in INTERNAL + BACKENDS}
            for name, identifier in identifiers.items():
                if not identifier:
                    raise RuntimeError(f"Test container missing: {name}")
                bindings = json.loads(command(["docker", "inspect", identifier, "--format", "{{json .HostConfig.PortBindings}}"] ))
                if bindings:
                    raise RuntimeError(f"Runtime host-port binding found: {name}")
            deadline = time.monotonic() + 60
            while True:
                try:
                    for name in BACKENDS:
                        command(["docker", "run", "--rm", "--network", f"container:{identifiers[name]}", "--entrypoint", "python", python_image, "-c", PROBE], timeout=15)
                    command(prefix + ["exec", "-T", "python_claude", "python", "-c", MCP_PROBE], timeout=15)
                    break
                except subprocess.CalledProcessError:
                    if time.monotonic() >= deadline:
                        raise RuntimeError("Internal DNS/connectivity probes did not become ready") from None
                    time.sleep(0.5)
            print("PASS: all three backend network namespaces reach PostgreSQL, Redis PING and Python HTTP; Python reaches MCP; no host ports published", flush=True)
        finally:
            command(prefix + ["down", "--volumes", "--remove-orphans"])


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--runtime", action="store_true")
    args = parser.parse_args()
    try:
        config = configuration("docker-compose-prod.yml")
        check(config)
        if args.runtime:
            runtime(config)
    except (RuntimeError, OSError, subprocess.SubprocessError) as error:
        # Raw Compose output may include credentials; do not echo command output.
        detail = str(error) if isinstance(error, RuntimeError) else type(error).__name__
        raise SystemExit(f"FAIL: {detail}") from None
