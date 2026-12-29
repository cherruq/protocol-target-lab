"""SNTP Client unavailable-environment check."""
import json
from urllib.request import Request, urlopen


def check_unavailable(base_url):
    request = Request(
        base_url + "/api/roles/sntp_client/invoke",
        data=json.dumps({
            "operation": "send",
            "input": {
                "host": "127.0.0.1",
                "port": 123,
                "version": 4,
                "timeout_ms": 2000,
                "count": 1,
                "interval_ms": 0,
            },
        }).encode(),
        headers={"Content-Type": "application/json"},
    )
    with urlopen(request, timeout=5) as response:
        unavailable = json.load(response)
        assert unavailable["kind"] == "rejected", unavailable
        assert unavailable["data"]["code"] == "transport_unavailable", unavailable
