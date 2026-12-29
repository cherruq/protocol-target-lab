"""SNTP Server acceptance cases."""


def configurations():
    yield "sntp_stratum2", {
        "bind_ip": "127.0.0.1",
        "port": 11231,
        "stratum": 2,
        "allow_cidr": "0.0.0.0/0",
        "ratelimit_enabled": False,
        "reference_id": "LOCL",
    }
    yield "sntp_ratelimited_stratum3", {
        "bind_ip": "127.0.0.1",
        "port": 11231,
        "stratum": 3,
        "allow_cidr": "127.0.0.0/8",
        "ratelimit_enabled": True,
        "reference_id": "SNTP",
    }


def verify(mode, workspace, invoke, run):
    status = invoke("verification.status")
    assert status["paths"] == ["sntp-udp"], status
    assert set(status["cases"]) == {"TIME_QUERY", "VERSION_COMPAT", "PROTOCOL_EDGE", "ALL"}, status
    report = run({"method": "ALL", "path": "sntp-udp"}, f"{mode}-all", workspace)
    assert report["passed"] is True, report
