#!/usr/bin/env python3
"""Check task-type stopping and restart against a counted loopback target."""

from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import select
import subprocess
import tempfile
from threading import Event, Thread
import time
from urllib.request import Request, urlopen


def exercise(binary: Path, root: Path, target: ThreadingHTTPServer,
             paths: list[str], first_seen: Event, release: Event) -> None:
    env = dict(
        os.environ,
        PLAB_LISTEN="127.0.0.1:0",
        PLAB_ENV_FILE=str(root / "defaults"),
        PLAB_CONFIG_FILE=str(root / "instances.json"),
        PLAB_DATA_DIR=str(root / "state"),
    )

    def address(manager: subprocess.Popen[str]) -> str:
        assert manager.stdout is not None
        assert select.select([manager.stdout], [], [], 10)[0], "manager is not ready"
        event = json.loads(manager.stdout.readline())
        assert event["event"] == "manager_ready", event
        return f"http://{event['listen']}"

    def invoke(base: str, operation: str, payload: object = None) -> dict:
        request = Request(
            base + "/api/roles/http_client/invoke",
            data=json.dumps({"operation": operation, "input": payload}).encode(),
            headers={"Content-Type": "application/json"},
        )
        with urlopen(request, timeout=15) as response:
            return json.load(response)

    def launch() -> subprocess.Popen[str]:
        return subprocess.Popen([str(binary), "serve"], env=env, stdout=subprocess.PIPE, text=True)

    def stop(manager: subprocess.Popen[str]) -> None:
        if manager.poll() is None:
            manager.terminate()
            try:
                manager.wait(timeout=5)
            except subprocess.TimeoutExpired:
                manager.kill()
                manager.wait(timeout=5)

    def assert_clean():
        owner = (root / "state/deployment-id").read_text().strip()
        deadline = time.monotonic() + 6
        while True:
            ids = subprocess.check_output([
                "docker", "--host", "unix://" + env.get("PLAB_DOCKER_SOCKET", "/var/run/docker.sock"),
                "ps", "-aq", "--filter", "label=io.protocol-target-lab.deployment=" + owner,
                "--filter", "label=io.protocol-target-lab.purpose=http-client-request",
            ], text=True, timeout=5)
            if not ids.strip():
                return
            assert time.monotonic() < deadline, f"residual HTTP Client worker: {ids}"
            time.sleep(.15)

    request = {
        "method": "GET", "base_url": f"http://127.0.0.1:{target.server_port}",
        "relative_url": "/held", "headers": [], "body": "",
        "timeout_ms": 8000, "count": 4, "interval_ms": 1500,
    }
    with launch() as manager:
        try:
            base = address(manager)
            accepted = invoke(base, "send", request)
            assert accepted == {
                "kind": "accepted", "data": {"task_type": "send", "durability_unconfirmed": False},
            }, accepted
            assert first_seen.wait(5), "loopback target did not receive the first request"
            busy = invoke(base, "send", request)
            assert (busy["kind"], busy["data"]["code"]) == ("rejected", "busy"), busy
            input_file = root / "stop.json"
            input_file.write_text('{"operation":"stop","input":null}')
            cli = json.loads(subprocess.check_output(
                [str(binary), "--url", base, "invoke", "http_client", "--input", str(input_file)],
                text=True, timeout=5,
            ))
            assert cli["data"]["data"] == {"task_type": "send", "stopping": True}, cli
            release.set()
            deadline = time.monotonic() + 5
            while time.monotonic() < deadline:
                current = invoke(base, "status")["data"]["current"]
                if current["status"] == "stopped":
                    break
                time.sleep(.03)
            assert (current["status"], current["received"]) == ("stopped", 1), current
            assert {"request_id", "run_id", "session_id"}.isdisjoint(current), current
            assert paths == ["/held"], paths
            assert_clean()

            first_seen.clear()
            accepted = invoke(base, "send", {**request, "relative_url": "/interrupted"})
            assert accepted["kind"] == "accepted", accepted
            assert first_seen.wait(5), paths
            manager.kill()
            manager.wait(timeout=5)

            with launch() as restarted:
                try:
                    base = address(restarted)
                    time.sleep(1.8)  # More than one repeat interval.
                    assert invoke(base, "status")["data"]["current"] is None
                    assert paths == ["/held", "/interrupted"], paths
                    assert_clean()
                finally:
                    stop(restarted)
        finally:
            release.set()
            stop(manager)


def main() -> None:
    paths: list[str] = []
    first_seen, release = Event(), Event()

    class Target(BaseHTTPRequestHandler):
        def do_GET(self) -> None:
            paths.append(self.path)
            first_seen.set()
            if self.path == "/held":
                release.wait(8)
            self.send_response(204)
            self.end_headers()

        def log_message(self, format: str, *args: object) -> None:
            pass

    binary = Path("target/debug/protocol-target-lab").resolve(strict=True)
    with tempfile.TemporaryDirectory(prefix="plab-client-lifecycle-") as directory:
        with ThreadingHTTPServer(("127.0.0.1", 0), Target) as target:
            thread = Thread(target=target.serve_forever, daemon=True)
            thread.start()
            try:
                exercise(binary, Path(directory), target, paths, first_seen, release)
            finally:
                target.shutdown()
                thread.join(timeout=5)


if __name__ == "__main__":
    main()
