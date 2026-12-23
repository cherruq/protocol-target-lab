import json
from urllib.request import Request, urlopen


def check_unavailable(base_url):
    request = Request(
        base_url + "/api/roles/http_client/invoke",
        data=json.dumps({
            "operation": "send",
            "input": {
                "method": "GET", "base_url": base_url, "relative_url": "/healthz",
                "headers": [], "body": "", "timeout_ms": 1000,
                "count": 1, "interval_ms": 0,
            },
        }).encode(),
        headers={"Content-Type": "application/json"},
    )
    with urlopen(request, timeout=5) as response:
        unavailable = json.load(response)
        assert unavailable["kind"] == "rejected", unavailable
        assert unavailable["data"]["code"] == "transport_unavailable", unavailable


def check_ownership(root, event, labels, calls):
    worker_labels = dict(labels)
    worker_labels["io.protocol-target-lab.purpose"] = "http-client-request"
    (root / "inspect.json").write_text(json.dumps({
        "old": {"Id": "old", "Config": {"Labels": worker_labels}},
    }))
    endpoint = f"http://{event['listen']}/api/roles/http_client/invoke"
    send = Request(
        endpoint,
        data=json.dumps({
            "operation": "send", "input": {
                "method": "GET", "base_url": f"http://{event['listen']}",
                "relative_url": "/healthz", "headers": [], "body": "",
                "timeout_ms": 1000, "count": 1, "interval_ms": 0,
            },
        }).encode(),
        headers={"Content-Type": "application/json"},
    )
    with urlopen(send, timeout=5) as response:
        result = json.load(response)
    assert result["kind"] == "rejected", result
    assert result["data"]["code"] == "transport_unavailable", result
    calls_after = [json.loads(line) for line in (root / "calls").read_text().splitlines()]
    # A service with a request-purpose label alone is ambiguous.
    assert [call[0] for call in calls_after[len(calls):]] == ["ps", "inspect"]
    worker_labels.pop("io.protocol-target-lab.managed")
    worker_labels.pop("io.protocol-target-lab.instance")
    worker_labels["io.protocol-target-lab.role"] = "http_client"
    # Conflicting service/verification scope must block a request even
    # when its deployment, role and request-purpose labels match.
    for key, value in (("instance", "http-demo"), ("test", "true"), ("role", "-".join(("http", "client")))):
        mixed = {**worker_labels, "io.protocol-target-lab." + key: value}
        (root / "inspect.json").write_text(json.dumps({
            "old": {"Id": "old", "Config": {"Labels": mixed}},
        }))
        with urlopen(send, timeout=5) as response:
            assert json.load(response)["data"]["code"] == "transport_unavailable"
        after = [json.loads(line) for line in (root / "calls").read_text().splitlines()]
        assert [call[0] for call in after[len(calls_after):]] == ["ps", "inspect"]
        calls_after = after
    calls = calls_after
    (root / "inspect.json").write_text(json.dumps({
        "old": {"Id": "old", "Config": {"Labels": worker_labels}},
    }))
    with urlopen(send, timeout=5) as response:
        assert json.load(response)["data"]["code"] == "transport_unavailable"
    calls_after = [json.loads(line) for line in (root / "calls").read_text().splitlines()]
    assert [call[0] for call in calls_after[len(calls):]] == ["ps", "inspect", "rm"]
    assert calls_after[-1] == ["rm", "-f", "old"], calls_after
