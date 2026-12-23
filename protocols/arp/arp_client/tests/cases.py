import json
from urllib.request import Request, urlopen


def check_unavailable(base_url):
    request = Request(
        base_url + "/api/roles/arp_client/invoke",
        data=json.dumps({
            "operation": "send",
            "input": {
                "link": {"mode": "docker-bridge"},
                "source_mac": "02:00:00:00:01:10",
                "source_ip": "198.18.1.10",
                "server_mac": None,
                "server_ip": "198.18.1.20",
                "assigned_ip": None,
                "mode": "whois",
                "request_scenario": {"mode": "normal"},
                "timeout_ms": 1000,
                "count": 1,
                "interval_ms": 500,
            },
        }).encode(),
        headers={"Content-Type": "application/json"},
    )
    with urlopen(request, timeout=5) as response:
        unavailable = json.load(response)
        assert unavailable["kind"] == "rejected", unavailable
        assert unavailable["data"]["code"] == "transport_unavailable", unavailable
