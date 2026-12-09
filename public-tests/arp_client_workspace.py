#!/usr/bin/env python3
"""Integration checks for the ARP request workspace using an isolated deployment."""
import argparse
import json
import os
from pathlib import Path
import socket
import subprocess
import tempfile
import time
from urllib.error import HTTPError, URLError
from urllib.request import Request, urlopen
import uuid

ENDPOINT = "/api/clients/arp-client"
TERMINAL = {"completed", "stopped", "failed"}


def wait_for(check, timeout=30):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        result = check()
        if result:
            return result
        time.sleep(0.04)
    raise AssertionError("timed out waiting for ARP workspace state")


def docker(*args):
    return subprocess.check_output(["docker", *args], text=True, timeout=20).strip()


class Deployment:
    def __init__(self, root, binary):
        self.root = root
        self.binary = binary
        self.config = root / "instances.json"
        self.data = root / "data"
        self.data.mkdir()
        with socket.socket() as probe:
            probe.bind(("127.0.0.1", 0))
            self.address = f"127.0.0.1:{probe.getsockname()[1]}"
        self.env = dict(os.environ, PLAB_LISTEN=self.address, PLAB_ENV_FILE=str(root / "defaults"),
                        PLAB_CONFIG_FILE=str(self.config), PLAB_DATA_DIR=str(self.data),
                        PLAB_ARP_CLIENT_IMAGE="protocol-target-lab/arp-client:0.3.0")
        self.process = None

    def start(self, binary=None):
        with (self.root / "manager.log").open("ab") as log:
            self.process = subprocess.Popen([str(binary or self.binary), "serve"], env=self.env,
                                            stdout=log, stderr=subprocess.STDOUT)
        def ready():
            assert self.process.poll() is None, (self.root / "manager.log").read_text()
            try:
                return self.call("/healthz")
            except (URLError, ConnectionError, TimeoutError):
                return None
        wait_for(ready)

    def stop(self):
        if self.process and self.process.poll() is None:
            self.process.terminate()
            try:
                self.process.wait(timeout=5)
            except subprocess.TimeoutExpired:
                self.process.kill()
                self.process.wait(timeout=5)

    def call(self, path, body=None, expected=200, method=None):
        data = json.dumps(body).encode() if body is not None else None
        request = Request("http://" + self.address + path, data=data,
                          headers={"Content-Type": "application/json"}, method=method)
        try:
            response = urlopen(request, timeout=12)
        except HTTPError as error:
            response = error
        with response:
            result = None if response.code == 204 else json.load(response)
            assert response.code == expected, (path, response.code, result)
            return result

    @property
    def deployment(self):
        return str(uuid.UUID(json.loads(self.config.read_text())["deployment_id"]))

    def containers(self):
        return docker("ps", "-aq", "--filter", f"label=io.protocol-target-lab.deployment={self.deployment}").split()

    def cleanup(self):
        self.stop()
        if self.config.exists():
            for item in self.containers():
                docker("rm", "-f", item)
            for network in docker("network", "ls", "-q", "--filter",
                                  f"label=io.protocol-target-lab.deployment={self.deployment}").split():
                docker("network", "rm", network)

    def current(self, run_id, predicate):
        def matches():
            run = self.call(f"{ENDPOINT}/runs/{run_id}")
            return run if predicate(run) else None
        return wait_for(matches)

    def submit(self, form, repeat=False, request_id=None, expected=202, session=None):
        return self.call(ENDPOINT + "/runs", {
            "form": form, "repeat": repeat, "request_id": request_id or str(uuid.uuid4()),
            "session_id": session or self.call(ENDPOINT)["session_id"],
        }, expected)


def check_runs(deployment):
    deployment.start()
    state = deployment.call(ENDPOINT)
    initial = state["last_form"]
    assert initial["count"] == 1 and state["current"] is None
    form = dict(initial, count=3, interval_ms=280, timeout_ms=220)
    invalid = dict(form, count=0)
    deployment.submit(invalid, expected=422)
    assert deployment.call(ENDPOINT)["last_form"] == initial
    assert deployment.containers() == []

    discovery = dict(form, server_mac=None)
    request_id = str(uuid.uuid4())
    single = deployment.submit(discovery, request_id=request_id)
    receipt = deployment.call(f"{ENDPOINT}/submissions/{request_id}")
    assert receipt["run_id"] == single["run_id"] and receipt["run_available"]
    assert deployment.submit(discovery, request_id=request_id) == single
    first = deployment.current(single["run_id"], lambda run: run["status"] in TERMINAL)
    assert first["status"] == "completed" and first["sent"] == 1, first
    assert first["attempts"][0]["status"] == "timeout", first
    assert deployment.call(ENDPOINT)["last_form"] == discovery

    more = deployment.submit(form, repeat=True)
    deployment.submit(dict(form, server_ip="198.18.1.25"), expected=409)
    results = deployment.current(more["run_id"], lambda run: run["status"] in TERMINAL)
    assert results["status"] == "completed" and results["sent"] == 3, results
    assert all(round_["status"] == "timeout" for round_ in results["attempts"])
    assert deployment.call(ENDPOINT)["last_form"] == form

    for while_pending in (False, True):
        next_run = deployment.submit(dict(form, interval_ms=1800, timeout_ms=650), repeat=True)["run_id"]
        deployment.current(next_run, lambda run: run["in_flight"] if while_pending
                           else not run["in_flight"] and len(run["attempts"]) == 1)
        deployment.call(f"{ENDPOINT}/runs/{next_run}/stop", {})
        stopped = deployment.current(next_run, lambda run: run["status"] in TERMINAL)
        assert stopped["status"] == "stopped" and stopped["sent"] == 1, stopped

    later = deployment.submit(dict(form, interval_ms=5000), repeat=True)["run_id"]
    deployment.current(later, lambda run: len(run["attempts"]) == 1)
    saved = deployment.call(ENDPOINT)["last_form"]
    deployment.stop()
    deployment.start()
    deployment.call(f"{ENDPOINT}/runs/{later}", expected=404)
    state = deployment.call(ENDPOINT)
    assert state["session_id"] != single["session_id"] and state["last_form"] == saved
    deployment.submit(form, session=single["session_id"], expected=409)
    print("ARP workbench lifecycle, stop, receipts and persistence passed")
    wait_for(lambda: not deployment.containers() and not deployment.call(ENDPOINT)["busy"])
    test_path = "/api/instances/" + deployment.call(ENDPOINT)["legacy"]["id"] + "/tests"
    def verification(method, parameters, status=202):
        return deployment.call(ENDPOINT + "/tests", {"method": method, "form": parameters}, status)
    verification("ALL", dict(initial, timeout_ms=100), 422)
    assert not deployment.containers()
    verification("ALL", dict(initial, source_mac="02:00:00:00:01:15"))
    deployment.submit(initial, expected=409)
    result = wait_for(lambda: (
        run if (run := deployment.call(test_path)["current"]) and run["status"] != "running" else None
    ), timeout=45)
    assert result["status"] == "passed" and result["cleanup_complete"], result
    assert len(result["report"]["checks"]) == 8, result
    cancelled = verification("ALL", initial)["test_id"]
    deployment.call(ENDPOINT + f"/tests/{cancelled}/stop", {}, 204)
    result = wait_for(lambda: (
        run if (run := deployment.call(test_path)["current"]) and run["status"] != "running" else None
    ))
    assert result["id"] == cancelled and result["cleanup_complete"] and "取消" in result["error"], result
    assert not deployment.containers()
    print("ARP independent verification, mutual exclusion, cancellation and cleanup passed")
    conflict = []
    labels = ["--label", f"io.protocol-target-lab.deployment={deployment.deployment}",
              "--label", f"io.protocol-target-lab.instance=arp-task-{deployment.deployment}",
              "--label", "io.protocol-target-lab.managed=true",
              "--label", "io.protocol-target-lab.arp-client-task=1"]
    try:
        for _ in range(2):
            conflict.append(docker("create", *labels, "protocol-target-lab/arp-client:0.3.0"))
        deployment.submit(initial, expected=409)
        assert set(deployment.containers()) == {item[:12] for item in conflict}
    finally:
        for item in conflict:
            docker("rm", item)
    print("ARP ambiguous task ownership rejected without removing either container")


def check_upgrade(deployment, baseline):
    deployment.env["PLAB_ARP_CLIENT_IMAGE"] = "protocol-target-lab/arp-client:0.1.0"
    deployment.start(baseline)
    workspace = next(item for item in deployment.call("/api/protocols") if item["id"] == "arp-client")
    path = "/api/instances/" + workspace["workspace"]["id"]
    deployment.call(path + "/config", {"timeout_ms": 777}, expected=200, method="PATCH")
    deployment.call(path + "/start", {}, expected=202)
    def running():
        view = deployment.call(path)
        return view if view["status"] == "running" else None
    old = wait_for(running)
    old_cid = old["container_id"]
    deployment.call(path + "/config", {"timeout_ms": 888}, expected=200, method="PATCH")
    old = deployment.call(path)
    deployment.stop()
    deployment.env["PLAB_ARP_CLIENT_IMAGE"] = "protocol-target-lab/arp-client:0.3.0"
    deployment.start()
    adopted = wait_for(running)
    assert adopted["container_id"] == old_cid
    assert adopted["config"] == old["config"] and adopted["applied_config"] == old["applied_config"]
    state = deployment.call(ENDPOINT)
    assert state["legacy"]["enabled"] and state["last_form"]["timeout_ms"] == 888, state
    deployment.submit(state["last_form"], expected=409)

    network = docker("network", "ls", "-q", "--filter", f"label=io.protocol-target-lab.deployment={deployment.deployment}")
    foreign = docker("run", "-d", "--label", f"io.protocol-target-lab.deployment={deployment.deployment}",
                     "--network", network, "--entrypoint", "sleep", "protocol-target-lab/arp-client:0.3.0", "60")
    try:
        deployment.call(path + "/stop", {}, expected=202)
        wait_for(lambda: deployment.call(path)["status"] == "error")
        deployment.submit(state["last_form"], expected=409)
    finally:
        docker("rm", "-f", foreign)
    for _ in range(2):
        deployment.call(path + "/stop", {}, expected=202)
        wait_for(lambda: deployment.call(path)["status"] == "stopped")
    deployment.call(path + "/start", {}, expected=409)
    deployment.call(path + "/restart", {}, expected=409)
    accepted = deployment.submit(state["last_form"])
    done = deployment.current(accepted["run_id"], lambda run: run["status"] in TERMINAL)
    assert done["status"] == "completed" and done["sent"] == 1, done
    deployment.stop()
    deployment.start(baseline)
    assert not deployment.call(path)["enabled"]
    assert deployment.call(path)["config"] == old["config"]
    assert not deployment.containers()
    print("ARP legacy worker adoption, residual network gate and downgrade passed")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=lambda value: Path(value).resolve())
    parser.add_argument("--upgrade-from", type=lambda value: Path(value).resolve())
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="plab-arp-workspace-") as directory:
        instance = Deployment(Path(directory), args.binary)
        try:
            if args.upgrade_from:
                check_upgrade(instance, args.upgrade_from)
            else:
                check_runs(instance)
        finally:
            instance.cleanup()


if __name__ == "__main__":
    main()
