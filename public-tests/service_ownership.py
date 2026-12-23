#!/usr/bin/env python3
"""Verify failed duplicate cleanup never starts another service container."""

import json
import os
from pathlib import Path
import select
import subprocess
import sys
import tempfile
from role_cases import client
import time
from urllib.request import Request, urlopen


DOCKER_FIXTURE = """\
import json
import os
from pathlib import Path
import sys
import time

root = Path(os.environ["PLAB_TEST_ROOT"])
args = sys.argv[3:]  # --host <the intentionally absent socket>
command = args[0]
if command == "version":
    sys.exit(1)  # Keep passive monitoring out of this explicit start test.
with (root / "calls").open("a") as log:
    print(json.dumps(args), file=log)
if command == "ps":
    print("old" if any(arg.startswith("label=io.protocol-target-lab.purpose=") for arg in args) else "new\\nold")
elif command == "inspect":
    rows = json.loads((root / "inspect.json").read_text())
    print(json.dumps([rows[name] for name in args[1:]]))
elif command == "rm":
    (root / "removing").touch()
    deadline = time.monotonic() + 8
    while not (root / "release").exists() and time.monotonic() < deadline:
        time.sleep(0.02)
    sys.exit("simulated removal failure")
else:
    sys.exit(f"unexpected command: {command}")
"""


def exercise(binary: Path, root: Path) -> None:
    docker = root / "docker"
    docker.write_text(f"#!{sys.executable}\n{DOCKER_FIXTURE}")
    docker.chmod(0o700)
    config = root / "instances.json"
    env = dict(
        os.environ,
        PATH=f"{root}:{os.environ['PATH']}",
        PLAB_TEST_ROOT=str(root),
        PLAB_LISTEN="127.0.0.1:0",
        PLAB_ENV_FILE=str(root / "defaults"),
        PLAB_CONFIG_FILE=str(config),
        PLAB_DATA_DIR=str(root / "state"),
        PLAB_DOCKER_SOCKET=str(root / "absent-docker.sock"),
    )
    with subprocess.Popen(
        [str(binary), "serve"], env=env, stdout=subprocess.PIPE, text=True,
    ) as server:
        try:
            assert server.stdout is not None
            ready, _, _ = select.select([server.stdout], [], [], 10)
            assert ready, "manager did not announce its listener"
            event = json.loads(server.stdout.readline())
            assert event["event"] == "manager_ready", event
            endpoint = f"http://{event['listen']}/api/roles/http_server/invoke"
            owner = json.loads(config.read_text())["deployment_id"]
            labels = {
                "io.protocol-target-lab.deployment": owner,
                "io.protocol-target-lab.instance": "http-demo",
                "io.protocol-target-lab.role": "http_server",
                "io.protocol-target-lab.purpose": "service",
                "io.protocol-target-lab.managed": "true",
            }
            (root / "inspect.json").write_text(json.dumps({
                key: {
                    "Id": key, "Created": f"2026-12-10T02:00:0{second}Z",
                    "Config": {"Labels": labels}, "State": {"Running": False},
                } for key, second in (("old", 0), ("new", 1))
            }))
            def request(operation: str) -> Request:
                return Request(
                    endpoint,
                    data=json.dumps({"operation": operation, "input": None}).encode(),
                    headers={"Content-Type": "application/json"},
                )

            start = request("start")
            with urlopen(start, timeout=5) as response:
                assert json.load(response)["kind"] == "accepted"
            deadline = time.monotonic() + 5
            while not (root / "removing").exists() and time.monotonic() < deadline:
                time.sleep(0.02)
            assert (root / "removing").exists(), "older service was not selected for cleanup"
            with urlopen(start, timeout=5) as response:
                assert json.load(response)["kind"] == "rejected"
            (root / "release").touch()
            deadline = time.monotonic() + 5
            while time.monotonic() < deadline:
                with urlopen(request("status"), timeout=5) as response:
                    workspace = json.load(response)["data"]["workspace"]
                result = workspace["last_result"]
                if result and result["kind"] == "start":
                    assert result["success"] is False, result
                    assert "simulated removal failure" in result["error"], result
                    break
                time.sleep(0.02)
            else:
                raise AssertionError("manager did not report the failed cleanup")
            calls = [json.loads(line) for line in (root / "calls").read_text().splitlines()]
            assert [call for call in calls if call[0] == "rm"] == [["rm", "old"]], calls
            assert {call[0] for call in calls} <= {"ps", "inspect", "rm"}, calls

            client.check_ownership(root, event, labels, calls)
        finally:
            server.terminate()
            try:
                server.wait(timeout=5)
            except subprocess.TimeoutExpired:
                server.kill()
                server.wait(timeout=5)


if __name__ == "__main__":
    binary = Path("target/debug/protocol-target-lab").resolve(strict=True)
    with tempfile.TemporaryDirectory(prefix="plab-service-ownership-") as directory:
        exercise(binary, Path(directory))
