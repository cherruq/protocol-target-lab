"""DL/T645 software meter acceptance cases."""

FIXTURE = {
    "mode": "fixture",
    "request_di": "07000001",
    "response_di": "070000FF",
    "operator": "00000000",
    "request_hex": "0001020304050607",
    "response_hex": "000102030405060708090a0b",
}


def configurations():
    yield "core", {
        "bind_ip": "127.0.0.1",
        "programming_key_enabled": False,
        "security": {"mode": "reject"},
    }
    yield "write_period", {
        "bind_ip": "127.0.0.1",
        "programming_key_enabled": True,
        "security": {"mode": "reject"},
    }
    yield "security_fixture", {
        "bind_ip": "127.0.0.1",
        "programming_key_enabled": False,
        "security": FIXTURE,
    }


def verify(mode, workspace, invoke, run):
    status = invoke("verification.status")
    assert status["paths"] == ["meter"], status
    cases = status["cases"]
    if mode == "core":
        assert "WRITE_PERIOD" not in cases and "SECURITY_FIXTURE" not in cases, status
    elif mode == "write_period":
        assert "WRITE_PERIOD" in cases and "SECURITY_FIXTURE" not in cases, status
    elif mode == "security_fixture":
        assert "SECURITY_FIXTURE" in cases and "WRITE_PERIOD" not in cases, status
    report = run({"method": "ALL", "path": "meter"}, f"{mode}-all", workspace)
    assert len(report["checks"]) == 8, report
    if mode == "write_period":
        write_report = run(
            {"method": "WRITE_PERIOD", "path": "meter"},
            f"{mode}-write",
            workspace,
        )
        assert len(write_report["checks"]) == 2, write_report
    elif mode == "security_fixture":
        fixture_report = run(
            {"method": "SECURITY_FIXTURE", "path": "meter"},
            f"{mode}-fixture",
            workspace,
        )
        assert len(fixture_report["checks"]) == 2, fixture_report
        assert all(
            check.get("response", {}).get("crypto_verified") is False
            for check in fixture_report["checks"]
        ), fixture_report
