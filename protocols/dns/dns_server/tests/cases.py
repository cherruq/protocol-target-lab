"""DNS server acceptance cases."""


def configurations():
    yield "default", {
        "bind_ip": "0.0.0.0",
        "port": 15353,
        "udp_enabled": True,
        "tcp_enabled": True,
        "records": [
            {
                "name": "device.test",
                "record_type": "A",
                "value": "192.0.2.28",
                "ttl": 60,
            }
        ],
    }
    yield "tls_multi_record", {
        "bind_ip": "127.0.0.1",
        "port": 15354,
        "udp_enabled": True,
        "tcp_enabled": True,
        "tls_enabled": True,
        "tls_port": 18530,
        "response_profile": "standard",
        "fixture_set": "final",
        "records": [
            {
                "name": "device.test",
                "record_type": "A",
                "value": "192.0.2.28",
                "ttl": 60,
            },
            {
                "name": "device.test",
                "record_type": "AAAA",
                "value": "2001:db8::28",
                "ttl": 120,
            },
        ],
    }
    yield "legacy_fixtures", {
        "bind_ip": "127.0.0.1",
        "port": 15355,
        "udp_enabled": True,
        "tcp_enabled": True,
        "tls_enabled": True,
        "tls_port": 18531,
        "response_profile": "legacy-fixtures",
        "fixture_set": "final",
        "records": [
            {
                "name": "device.test",
                "record_type": "A",
                "value": "192.0.2.28",
                "ttl": 60,
            }
        ],
    }


def verify(mode, workspace, invoke, run):
    status = invoke("verification.status")
    assert "ALL" in status["cases"], status
    assert "ALL" in status["paths"], status
    report = run({"method": "ALL", "path": "ALL"}, f"{mode}-all", workspace)
    assert report["passed"] is True, report
    assert report["checks"], report
