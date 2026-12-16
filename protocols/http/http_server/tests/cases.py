"""HTTP service acceptance cases."""
def configurations():
    for mode in ("http", "https"):
        yield mode, {"bind_ip": "127.0.0.1", "tls_enabled": mode == "https",
                     "response_length": 128, "response_mode": "fixed" if mode == "http" else "random"}


def verify(mode, workspace, invoke, run):
    paths = invoke("verification.status")["paths"]
    assert len(paths) == len(set(paths)) == 27
    for path in paths:
        run({"method": "ALL", "path": path}, mode + path.replace("/", "-"), workspace)


def check_saved(base_url):
    import json
    from urllib.request import Request, urlopen
    target = base_url + "/api/roles/http_server/invoke"
    update = Request(
        target,
        data=b'{"operation":"configure","input":{"response_length":128}}',
        headers={"Content-Type": "application/json"},
    )
    with urlopen(update, timeout=5) as response:
        reply = json.load(response)
        assert reply["kind"] == "result", reply
    snapshot = Request(
        target,
        data=b'{"operation":"status","input":null}',
        headers={"Content-Type": "application/json"},
    )
    with urlopen(snapshot, timeout=5) as response:
        workspace = json.load(response)["data"]["workspace"]
        assert workspace["config"]["response_length"] == 128, workspace
        assert workspace["applied_config"] is None and not workspace["enabled"], workspace
