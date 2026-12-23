"""Telnet server acceptance cases."""


def configurations():
    yield "default", {
        "bind_ip": "127.0.0.1",
        "banner": "Protocol Target Lab Telnet",
        "max_connections": 16,
        "max_line_bytes": 4096,
    }
    yield "tight_bounds", {
        "bind_ip": "127.0.0.1",
        "banner": "Telnet 边界 " + "界" * 40,
        "max_connections": 1,
        "max_line_bytes": 64,
    }


def verify(mode, workspace, invoke, run):
    status = invoke("verification.status")
    assert status["paths"] == ["session"], status
    assert status["cases"] == [
        "CONNECT",
        "ECHO",
        "OPTIONS",
        "UNKNOWN_OPTION",
        "ALL",
    ], status
    report = run({"method": "ALL", "path": "session"}, f"{mode}-all", workspace)
    assert len(report["checks"]) == 8, report
