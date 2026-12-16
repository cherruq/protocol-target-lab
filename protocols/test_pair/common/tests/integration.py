"""Run only against a disposable test-pair build with Docker available."""
import argparse
import json
import os
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory
import time
from urllib.request import Request, urlopen


def verify(base, binary, directory):
    client, server = "test_pair_client", "test_pair_server"

    def invoke(role, op, value=None, rejected=False):
        body = json.dumps({"operation": op, "input": value}).encode()
        request = Request(f"{base}/api/roles/{role}/invoke", data=body,
                          headers={"Content-Type": "application/json"})
        with urlopen(request, timeout=25) as response:
            result = json.load(response)
        assert result["kind"] == ("rejected" if rejected else "result"), result
        return result["data"]

    def cli(*args):
        command = [binary, "--url", base, *args]
        return json.loads(subprocess.check_output(command, timeout=25))["data"]

    assert {item["role_id"] for item in cli("protocols")} >= {server, client}
    env = cli("environment")["images"]
    assert env[client] == env[server] and env[client]["available"], env
    for role in (client, server):
        items = {e["id"] for s in cli("describe", role)["sections"] for e in s["items"]}
        assert "pair.overview" in items and role + ".overview" in items
        assert invoke(role, "status")["status"] == "stopped"
        invoke(role, "start", 256, rejected=True)
    try:
        subprocess.run(["node", Path(__file__).with_name("browser.mjs"), base], check=True, timeout=60)
        for role, side, expected in [(client, "client", 17), (server, "server", 29)]:
            for _ in range(30):
                lines = invoke(role, "logs").get("lines")
                if lines:
                    break
                time.sleep(.2)
            assert json.loads(lines) == {"source": side, "value": expected}, lines
        before = invoke(server, "status")
        other = invoke(client, "status")
        assert before["running"] and other["running"]
        assert before["image_id"] == other["image_id"] == env[client]["image_id"]
        assert before["container_id"] != other["container_id"]
        invoke(client, "start", 10, rejected=True)
        stop = Path(directory) / "stop.json"
        stop.write_text(json.dumps({"operation": "stop", "input": None}))
        assert cli("invoke", client, "--input", str(stop))["data"]["status"] == "stopped"
        assert invoke(server, "status") == before
        assert invoke(client, "start", 31)["container_id"] != other["container_id"]
        assert invoke(server, "status") == before
        invoke(server, "stop")
        assert invoke(client, "status")["value"] == "31"
        print("Shared immutable image, independent entry points, values, logs and restart verified")
    finally:
        for role in (client, server):
            invoke(role, "stop")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary")
    parser.add_argument("--url")
    args = parser.parse_args()
    with TemporaryDirectory() as temp:
        if args.url:
            verify(args.url, args.binary, temp)
        else:
            env = dict(os.environ, PLAB_DATA_DIR=temp, PLAB_CONFIG_FILE=temp + "/instances.json",
                       PLAB_ENV_FILE=temp + "/defaults", PLAB_LISTEN="127.0.0.1:0")
            with subprocess.Popen([args.binary, "serve"], env={**env, "PLAB_TEST_PAIR_IMAGE": "missing-pair:invalid"},
                                  stdout=subprocess.PIPE, text=True) as manager:
                try:
                    base = "http://" + json.loads(manager.stdout.readline())["listen"]
                    rows = json.loads(subprocess.check_output([args.binary, "--url", base, "protocols"]))["data"]
                    unavailable = {r["role_id"] for r in rows if not r["available"] and r["error"]}
                    assert {"test_pair_client", "test_pair_server"} <= unavailable, rows
                finally:
                    manager.terminate()
                    manager.wait(timeout=15)
            with subprocess.Popen([args.binary, "serve"], env=env, stdout=subprocess.PIPE, text=True) as manager:
                try:
                    verify("http://" + json.loads(manager.stdout.readline())["listen"], args.binary, temp)
                finally:
                    manager.terminate()
