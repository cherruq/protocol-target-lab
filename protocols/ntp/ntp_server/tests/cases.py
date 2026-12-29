"""NTP Server acceptance cases."""


def configurations():
    yield "standard_stratum2", {
        "bind_ip": "127.0.0.1",
        "port": 11230,
        "stratum": 2,
        "allow_cidr": "0.0.0.0/0",
        "ratelimit_enabled": False,
        "reference_id": "LOCL",
    }
    yield "ratelimited_stratum5", {
        "bind_ip": "127.0.0.1",
        "port": 11230,
        "stratum": 5,
        "allow_cidr": "127.0.0.0/8",
        "ratelimit_enabled": True,
        "reference_id": "LAB1",
    }


def verify(mode, workspace, invoke, run):
    status = invoke("verification.status")
    assert status["paths"] == ["ntp-udp"], status
    assert set(status["cases"]) == {"TIME_QUERY", "VERSION_COMPAT", "PROTOCOL_EDGE", "ALL"}, status
    report = run({"method": "ALL", "path": "ntp-udp"}, f"{mode}-all", workspace)
    assert report["passed"] is True, report
