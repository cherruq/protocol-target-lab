#!/usr/bin/env python3
"""Verify the published roles through the real Web catalog and CLI."""

import argparse
import json
import os
from pathlib import Path
import select
from role_cases import arp_client, client, modbus_tcp_client, ntp_client, sntp_client, server as server_cases
import subprocess
import tempfile
from urllib.error import HTTPError
from urllib.request import Request, urlopen


def check_catalog(binary: Path, root: Path) -> None:
    env = dict(
        os.environ,
        PLAB_LISTEN="127.0.0.1:0",
        PLAB_ENV_FILE=str(root / "defaults"),
        PLAB_CONFIG_FILE=str(root / "instances.json"),
        PLAB_DATA_DIR=str(root / "state"),
        PLAB_DOCKER_SOCKET=str(root / "absent-docker.sock"),
    )
    product = json.loads((Path(__file__).resolve().parent.parent / "product.json").read_text())
    expected_pairs = [(row["role_id"], row["protocol"]) for row in product["roles"]]
    expected_ids = [role_id for role_id, _ in expected_pairs]
    with subprocess.Popen(
        [str(binary), "serve"], env=env, stdout=subprocess.PIPE, text=True,
    ) as server:
        try:
            assert server.stdout is not None
            ready, _, _ = select.select([server.stdout], [], [], 10)
            assert ready, "manager did not announce its listener"
            event = json.loads(server.stdout.readline())
            assert event["event"] == "manager_ready", event
            base_url = "http://" + event["listen"]
            with urlopen(base_url + "/api/protocols", timeout=5) as response:
                web = json.load(response)
            cli = json.loads(subprocess.check_output(
                [str(binary), "--url", base_url, "protocols"],
                env=env, text=True, timeout=5,
            ))["data"]
            observed_catalogs = []
            for source, entries in (("Web", web), ("CLI", cli)):
                pairs = [(row["role_id"], row["protocol"]) for row in entries]
                assert pairs == expected_pairs, (
                    f"{source} exposes an unexpected catalog: {pairs} != {expected_pairs}"
                )
                assert {row["role_id"]: row["page"] for row in entries} == {
                    role_id: role_id for role_id in expected_ids
                }, f"{source} exposes invalid page bindings"
                catalog_rows = [
                    (
                        row["role_id"],
                        row["protocol"],
                        row["role"],
                        row["name"],
                        row["implementation"],
                    )
                    for row in entries
                ]
                for role_id, _, role, name, implementation in catalog_rows:
                    assert role in {"service", "client", "peer"}, (role_id, role)
                    assert name and name.strip(), role_id
                    assert (
                        isinstance(implementation, str)
                        and implementation
                        and implementation == implementation.strip()
                    ), (source, role_id, implementation)
                observed_catalogs.append(catalog_rows)
            assert observed_catalogs[0] == observed_catalogs[1], observed_catalogs
            expected = observed_catalogs[1]
            with urlopen(base_url + "/api/descriptions", timeout=5) as response:
                guidance = json.load(response)
            assert set(guidance["role_ids"]) == set(expected_ids), (
                f"Web guidance exposes an unexpected catalog: {guidance['role_ids']}"
            )
            with urlopen(base_url + "/api/assets", timeout=5) as response:
                inventory = json.load(response)
            assert set(inventory["roles"]) == set(expected_ids), inventory
            config = json.loads((root / "instances.json").read_text())
            expected_managed = {
                role_id for role_id, _, role, _, _ in expected if role != "client"
            }
            assert {item["role_id"] for item in config["instances"]} == expected_managed, config
            assert config["schema_version"] == 5
            legacy_ids = [role_id.replace("_", "-") for role_id in expected_ids] + [
                "http",
                "custom-ethernet-responder",
            ]
            for legacy in legacy_ids:
                invalid = subprocess.run(
                    [str(binary), "--url", base_url, "describe", legacy],
                    env=env, capture_output=True, text=True, timeout=5,
                )
                assert invalid.returncode and json.loads(invalid.stdout)["error"]["code"] == "invalid_arguments"
                obsolete = Request(
                    base_url + f"/api/roles/{legacy}/invoke",
                    data=b'{"operation":"start","input":null}',
                    headers={"Content-Type": "application/json"},
                )
                try:
                    with urlopen(obsolete, timeout=5):
                        raise AssertionError("obsolete ID reached dispatch")
                except HTTPError as error:
                    assert error.code == 404, error
            for role_id, protocol, role, name, _ in expected:
                help_text = json.loads(subprocess.check_output(
                    [str(binary), "--url", base_url, "describe", role_id],
                    env=env, text=True, timeout=5,
                ))["data"]
                assert (help_text["role_id"], help_text["protocol"], help_text["role"], help_text["name"]) == (
                    role_id, protocol, role, name,
                )
                schema = json.loads(subprocess.check_output(
                    [str(binary), "--url", base_url, "schema", role_id],
                    env=env, text=True, timeout=5,
                ))["data"]
                assert schema == help_text["configuration"]["schema"], role_id
                body = json.dumps(help_text["requests"]["status"]).encode()
                request = Request(
                    base_url + f"/api/roles/{role_id}/invoke",
                    data=body,
                    headers={"Content-Type": "application/json"},
                )
                with urlopen(request, timeout=5) as response:
                    status = json.load(response)
                assert status["kind"] == "result", status
                assert status["data"]["role_id"] == role_id, status
                assert "status" in status["data"], status
                input_file = root / "request.json"
                input_file.write_bytes(body)
                invoked = json.loads(subprocess.check_output(
                    [str(binary), "--url", base_url, "invoke", role_id, "--input", str(input_file)],
                    env=env, text=True, timeout=5,
                ))
                assert invoked["data"] == status, invoked
                if role == "client":
                    assert status["data"]["status"] == "environment-unavailable", status
                    assert status["data"]["error"], status
                else:
                    log_reply = json.loads(subprocess.check_output(
                        [str(binary), "--url", base_url, "logs", role_id],
                        env=env, text=True, timeout=5,
                    ))["data"]
                    with urlopen(base_url + f"/api/roles/{role_id}/logs", timeout=5) as stream:
                        assert stream.headers.get_content_type() == "text/event-stream"
                        frames = [stream.readline() for _ in range(2)]
                    assert frames[0].strip() == b"event: logs", frames
                    assert log_reply == json.loads(frames[1].removeprefix(b"data:")), frames
                    with urlopen(request, timeout=5) as response:
                        after = json.load(response)["data"]["workspace"]
                    before = status["data"]["workspace"]
                    for field in ("id", "enabled", "container_id", "current_operation"):
                        assert before[field] == after[field], (field, before, after)
            # A duplicate operation must not turn into a valid call on the CLI.
            input_file.write_text('{"operation":"start","operation":"status","input":null}')
            duplicate = subprocess.run(
                [str(binary), "--url", base_url, "invoke", "http_server", "--input", str(input_file)],
                env=env, capture_output=True, text=True, timeout=5,
            )
            assert duplicate.returncode == 4, duplicate
            assert json.loads(duplicate.stdout)["data"]["response"]["category"] == "before_dispatch"
            for body, expected_status in (
                (b'{"operation":"  ","input":null}', 422),
                (b'{"operation":"status","input":"' + b"x" * (2 * 1024 * 1024) + b'"}', 413),
            ):
                request = Request(
                    base_url + "/api/roles/http_client/invoke",
                    data=body,
                    headers={"Content-Type": "application/json"},
                )
                try:
                    with urlopen(request, timeout=5):
                        raise AssertionError("invalid invocation reached the module")
                except HTTPError as error:
                    assert error.code == expected_status, error
                    rejected = json.load(error)
                    assert rejected["kind"] == "error", rejected
                    assert rejected["category"] == "before_dispatch", rejected
                    assert rejected["code"] and rejected["message"], rejected
            request = Request(
                base_url + "/api/roles/http_client/invoke",
                data=b'{"operation":"not-an-operation","input":null}',
                headers={"Content-Type": "application/json"},
            )
            with urlopen(request, timeout=5) as response:
                assert json.load(response)["kind"] == "rejected"
            client.check_unavailable(base_url)
            arp_client.check_unavailable(base_url)
            modbus_tcp_client.check_unavailable(base_url)
            ntp_client.check_unavailable(base_url)
            sntp_client.check_unavailable(base_url)
            server_cases.check_saved(base_url)
            for path in (
                "/api/protocols/dns-server/description",
                "/api/clients/http_client",
                "/api/clients/http_client/runs/example",
                "/api/clients/http_client/submissions/example",
                "/api/clients/arp-client",
                "/api/instances",
                "/api/instances/http-demo",
            ):
                try:
                    with urlopen(base_url + path, timeout=5):
                        raise AssertionError(f"an obsolete route still works: {path}")
                except HTTPError as error:
                    assert error.code == 404, error
        finally:
            server.terminate()
            try:
                server.wait(timeout=5)
            except subprocess.TimeoutExpired:
                server.kill()
                server.wait(timeout=5)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, default=Path("target/debug/protocol-target-lab"))
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="plab-role-catalog-") as directory:
        check_catalog(args.binary.resolve(strict=True), Path(directory))


if __name__ == "__main__":
    main()
