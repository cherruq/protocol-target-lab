"""Modbus TCP Client unavailable-environment check."""
import json
from urllib.request import Request, urlopen


def check_unavailable(base_url):
    request = Request(
        base_url + "/api/roles/modbus_tcp_client/invoke",
        data=json.dumps({
            "operation": "send",
            "input": {
                "host": "127.0.0.1",
                "port": 502,
                "unit_id": 1,
                "function_code": "fc03_read_holding_registers",
                "address": 0,
                "quantity": 4,
                "write_value": 0,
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
