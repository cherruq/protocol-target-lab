"""Opt-in destructive configuration test for a disposable installation on loopback."""
import argparse
import json
from pathlib import Path
import subprocess
import tempfile
import time
from urllib.request import Request, urlopen
from role_cases import MATRICES


def matrix(role, port, output, binary):
    base = f"http://127.0.0.1:{port}"
    output.mkdir(parents=True, exist_ok=True)

    def invoke(operation, payload=None, *, cli=False, accepted=False):
        body = json.dumps({"operation": operation, "input": payload})
        if cli:
            with tempfile.NamedTemporaryFile("w", suffix=".json") as request:
                request.write(body)
                request.flush()
                response = subprocess.run(
                    [binary, "--url", base, "invoke", role, "--input", request.name],
                    capture_output=True, text=True, timeout=20,
                )
                assert response.returncode == 0, response.stdout or response.stderr
                reply = json.loads(response.stdout)["data"]
        else:
            request = Request(base + f"/api/roles/{role}/invoke", data=body.encode(),
                              headers={"Content-Type": "application/json"})
            with urlopen(request, timeout=20) as response:
                reply = json.load(response)
        assert reply["kind"] == ("accepted" if accepted else "result"), reply
        return reply["data"]

    def lifecycle(op):
        invoke(op, cli=True, accepted=True)
        deadline = time.monotonic() + 45
        while time.monotonic() < deadline:
            current = invoke("status")["workspace"]
            if not current["current_operation"]:
                result = current["last_result"]
                assert result["kind"] == op and result["success"], result
                assert current["status"] == ("stopped" if op == "stop" else "running"), current
                return current
            time.sleep(.35)
        raise TimeoutError(op)

    def verify(payload, label, workspace):
        invoke("verification.start", payload, cli=True, accepted=True)
        deadline = time.monotonic() + 145
        while time.monotonic() < deadline:
            current = invoke("verification.status")["current"]
            if current and current["status"] != "running":
                (output / f"{label}.json").write_text(json.dumps(current, indent=2))
                assert current["source_container_id"] == workspace["container_id"]
                assert current["applied_config"] == workspace["applied_config"]
                assert current["cleanup_complete"] and current["status"] == "passed", str(current)[:1200]
                checks = current["report"]["checks"]
                assert checks and all(check["passed"] for check in checks)
                print(label, len(checks), "checks passed, cleanup confirmed", flush=True)
                return current["report"]
            time.sleep(.45)
        raise TimeoutError(label)

    previous = invoke("status")["workspace"]
    cases = MATRICES[role]
    for mode, patch in cases.configurations():
        invoke("configure", patch)
        saved = invoke("status", cli=True)["workspace"]
        assert saved["applied_config"] == previous["applied_config"]
        assert all(saved["config"][key] == value for key, value in patch.items())
        previous = lifecycle("restart" if saved["enabled"] else "start")
        assert previous["applied_config"] == saved["config"]
        assert invoke("connection", cli=True)
        cases.verify(mode, previous, invoke, verify)
        assert invoke("logs", cli=True)["lines"]
    lifecycle("stop")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("role", choices=MATRICES)
    parser.add_argument("--port", required=True, type=int)
    parser.add_argument("--output", required=True, type=Path)
    parser.add_argument("--binary", default="target/debug/protocol-target-lab")
    args = parser.parse_args()
    matrix(args.role, args.port, args.output, args.binary)
