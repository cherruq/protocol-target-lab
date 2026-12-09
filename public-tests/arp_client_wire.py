#!/usr/bin/env python3
"""Count actual normal ARP frames on an isolated software link."""
from argparse import ArgumentParser
from contextlib import contextmanager
from hashlib import sha256
from pathlib import Path
from queue import Queue
import subprocess
import tempfile
import threading
import time
import uuid

from arp_client_workspace import Deployment, ENDPOINT, TERMINAL, docker, wait_for

CAPTURE = r"""
import socket, sys, time
interface, mac, ip = sys.argv[1:]
mac = bytes.fromhex(mac.replace(":", ""))
ip = socket.inet_aton(ip)
with socket.socket(socket.AF_PACKET, socket.SOCK_RAW, socket.htons(3)) as observed:
    print("ready", flush=True)
    while True:
        frame, meta = observed.recvfrom(2048)
        if meta[0] == interface and frame[6:12] == mac and frame[12:14] == b"\x08\x06" and frame[20:22] == b"\0\x01" and frame[28:32] == ip:
            print(time.monotonic(), flush=True)
"""


@contextmanager
def capture(interface, mac, ip):
    name = "plab-arp-capture-" + uuid.uuid4().hex[:12]
    process = subprocess.Popen(
        ["docker", "run", "--rm", "--name", name, "--network", "host",
         "--cap-drop", "ALL", "--cap-add", "NET_RAW", "--entrypoint", "python3",
         "protocol-target-lab/arp-client:0.2.0", "-c", CAPTURE, interface, mac, ip],
        stdout=subprocess.PIPE, text=True,
    )
    records = Queue()
    def collect():
        with process.stdout:
            for line in process.stdout:
                records.put(line.strip())
    threading.Thread(target=collect, daemon=True).start()
    try:
        assert records.get(timeout=12) == "ready"
        yield records
    finally:
        if process.poll() is None:
            docker("stop", "-t", "1", name)
        process.wait(timeout=8)


def check_link(deployment, host=None, peer=None):
    deployment.start()
    form = deployment.call(ENDPOINT)["last_form"]
    if host:
        assert host.startswith("pltarp") and peer.startswith("pltarp")
        form["link"] = {"mode": "host-interface", "interface": host}
        interface = peer
    else:
        key = f"{deployment.deployment}/arp-task-{deployment.deployment}"
        interface = "plarp" + sha256(key.encode()).hexdigest()[:10]
    form.update(source_ip="198.19.77.10" if host else "198.19.78.10", server_ip="198.19.77.20",
                timeout_ms=250, count=3, interval_ms=250)
    wait_for(lambda: not deployment.call(ENDPOINT)["busy"])
    with capture(interface, form["source_mac"], form["source_ip"]) as observed:
        for repeat, expected in ((False, 1), (True, 3)):
            run = deployment.submit(form, repeat=repeat)["run_id"]
            result = deployment.current(run, lambda run: run["status"] in TERMINAL)
            times = [float(observed.get(timeout=3)) for _ in range(expected)]
            assert result["status"] == "completed" and result["sent"] == expected, result
            assert all(t2 - t1 >= 0.48 for t1, t2 in zip(times, times[1:])), times
            assert observed.empty(), "additional frame"
            print(interface, "run", expected, "captured", "intervals", [
                round(t2 - t1, 3) for t1, t2 in zip(times, times[1:])
            ], flush=True)

        run = deployment.submit(dict(form, timeout_ms=1500, interval_ms=500), repeat=True)["run_id"]
        observed.get(timeout=8)
        deployment.call(f"{ENDPOINT}/runs/{run}/stop", {})
        result = deployment.current(run, lambda run: run["status"] in TERMINAL)
        assert result["status"] == "stopped" and result["sent"] == 1, result
        assert observed.empty(), "frame after stop"

        run = deployment.submit(dict(form, interval_ms=1700), repeat=True)["run_id"]
        observed.get(timeout=8)
        deployment.current(run, lambda run: len(run["attempts"]) == 1)
        deployment.stop()
        deployment.start()
        deployment.call(f"{ENDPOINT}/runs/{run}", expected=404)
        wait_for(lambda: not deployment.containers())
        time.sleep(1.8)
        assert observed.empty(), "interrupted task sent additional frames"
        print(interface, "stopped and interrupted requests each captured one frame", flush=True)


def main():
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=lambda value: Path(value).resolve())
    parser.add_argument("--host-link", nargs=2, metavar=("SOURCE", "PEER"))
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="plab-arp-wire-") as directory:
        deployment = Deployment(Path(directory), args.binary)
        try:
            check_link(deployment, *(args.host_link or (None, None)))
        finally:
            deployment.cleanup()


if __name__ == "__main__":
    main()
