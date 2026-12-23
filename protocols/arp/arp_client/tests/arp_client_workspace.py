#!/usr/bin/env python3
"""Integration checks for the arp_client role over /api/roles/arp_client/invoke."""
import argparse
import json
import os
from pathlib import Path
import select
import subprocess
import tempfile
import time
from urllib.request import Request, urlopen

TERMINAL = {"completed", "stopped", "failed"}


def docker(*args):
    return subprocess.check_output(["docker", *args], text=True, timeout=20).strip()


def wait_for(predicate, timeout=20, interval=0.1):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        value = predicate()
        if value:
            return value
        time.sleep(interval)
    raise TimeoutError("condition not met before deadline")


class Deployment:
    def __init__(self, root: Path, binary: Path):
        self.root = root
        self.binary = binary
        self.process = None
        self.base_url = ""
        self.deployment = ""
        self.env = dict(
            os.environ,
            PLAB_LISTEN="127.0.0.1:0",
            PLAB_ENV_FILE=str(root / "defaults"),
            PLAB_CONFIG_FILE=str(root / "instances.json"),
            PLAB_DATA_DIR=str(root / "state"),
        )

    def start(self):
        self.process = subprocess.Popen(
            [str(self.binary), "serve"],
            env=self.env,
            stdout=subprocess.PIPE,
            text=True,
        )
        assert self.process.stdout is not None
        ready, _, _ = select.select([self.process.stdout], [], [], 10)
        assert ready, "manager did not become ready"
        event = json.loads(self.process.stdout.readline())
        assert event["event"] == "manager_ready", event
        self.base_url = "http://" + event["listen"]
        self.deployment = json.loads((self.root / "instances.json").read_text())["deployment_id"]
        wait_for(lambda: self.status()["status"] == "ready")

    def stop(self):
        if self.process is not None:
            self.process.terminate()
            try:
                self.process.wait(timeout=5)
            except subprocess.TimeoutExpired:
                self.process.kill()
                self.process.wait(timeout=5)
            self.process = None

    def cleanup(self):
        self.stop()
        if self.deployment:
            for cid in self.containers():
                subprocess.run(["docker", "rm", "-f", cid], check=False, timeout=20)
            nets = docker(
                "network", "ls", "-q",
                "--filter", f"label=io.protocol-target-lab.deployment={self.deployment}",
            )
            for nid in nets.split():
                subprocess.run(["docker", "network", "rm", nid], check=False, timeout=20)

    def containers(self):
        out = docker(
            "ps", "-aq",
            "--filter", f"label=io.protocol-target-lab.deployment={self.deployment}",
        )
        return out.split() if out else []

    def verification_peers(self):
        out = docker(
            "ps", "-aq",
            "--filter", f"label=io.protocol-target-lab.deployment={self.deployment}",
            "--filter", "label=io.protocol-target-lab.test=true",
        )
        return out.split() if out else []

    def networks(self):
        out = docker(
            "network", "ls", "-q",
            "--filter", f"label=io.protocol-target-lab.deployment={self.deployment}",
        )
        return out.split() if out else []

    def invoke(self, operation, payload=None, expected_kind="result"):
        req = Request(
            self.base_url + "/api/roles/arp_client/invoke",
            data=json.dumps({"operation": operation, "input": payload}).encode(),
            headers={"Content-Type": "application/json"},
        )
        with urlopen(req, timeout=15) as response:
            reply = json.load(response)
        assert reply["kind"] == expected_kind, reply
        return reply["data"]

    def status(self):
        return self.invoke("status")

    def default_form(self):
        return {
            "link": {"mode": "docker-bridge"},
            "source_mac": "02:00:00:00:01:10",
            "source_ip": "198.18.1.10",
            "server_mac": "02:00:00:00:01:20",
            "server_ip": "198.18.1.20",
            "assigned_ip": None,
            "mode": "whois",
            "request_scenario": {"mode": "normal"},
            "timeout_ms": 250,
            "count": 1,
            "interval_ms": 250,
        }

    def send(self, form, expected_kind="accepted"):
        return self.invoke("send", form, expected_kind=expected_kind)

    def wait_run(self, predicate, timeout=30):
        return wait_for(
            lambda: (run if (run := self.status()["current"]) and predicate(run) else None),
            timeout=timeout,
        )


def check_runs(deployment: Deployment):
    deployment.start()
    initial = deployment.default_form()
    deployment.send(initial)
    done = deployment.wait_run(lambda run: run["status"] in TERMINAL)
    assert done["status"] == "completed" and done["sent"] == 1, done
    assert not deployment.containers()

    # Independent inverse-responder verification + mutual exclusion
    deployment.invoke(
        "verification.start",
        {"method": "ALL", "form": initial},
        expected_kind="accepted",
    )
    deployment.send(initial, expected_kind="rejected")
    result = wait_for(
        lambda: (
            run
            if (run := deployment.invoke("verification.status")["current"])
            and run["status"] != "running"
            else None
        ),
        timeout=45,
    )
    assert result["status"] == "passed" and result["cleanup_complete"], result
    assert len(result["report"]["checks"]) == 8, result

    # Cancellation while a live verification peer container is running
    deployment.invoke(
        "verification.start",
        {"method": "ALL", "form": initial},
        expected_kind="accepted",
    )
    wait_for(deployment.verification_peers, timeout=15, interval=0.05)
    deployment.invoke("verification.stop")
    result = wait_for(
        lambda: (
            run
            if (run := deployment.invoke("verification.status")["current"])
            and run["status"] != "running"
            else None
        ),
        timeout=30,
    )
    assert result["cleanup_complete"], result
    assert result["status"] == "error" and "取消" in (result.get("error") or ""), result
    assert not deployment.containers(), deployment.containers()
    assert not deployment.networks(), deployment.networks()
    print("ARP finite runs, inverse verification, live-peer cancellation and cleanup passed")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=lambda value: Path(value).resolve())
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="plab-arp-workspace-") as directory:
        instance = Deployment(Path(directory), args.binary)
        try:
            check_runs(instance)
        finally:
            instance.cleanup()


if __name__ == "__main__":
    main()
