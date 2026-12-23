"""IEC 104 Server acceptance cases."""


def configurations():
    yield "default", {
        "bind_ip": "0.0.0.0",
        "port": 2404,
        "max_connections": 16,
        "points": {
            "single": {"ca": 1, "ioa": 1, "value": False},
            "measured": {"ca": 1, "ioa": 100, "value": 12.5},
            "command": {"ca": 2, "ioa": 1},
        },
    }
    yield "boundary", {
        "bind_ip": "127.0.0.1",
        "port": 2405,
        "max_connections": 1,
        "points": {
            "single": {"ca": 65534, "ioa": 16777215, "value": True},
            "measured": {"ca": 65534, "ioa": 16777214, "value": 0.1},
            "command": {"ca": 1, "ioa": 1},
        },
    }


def verify(mode, workspace, invoke, run):
    status = invoke("verification.status")
    assert status["paths"] == ["station"], status
    assert status["cases"] == ["CONNECT", "GI", "READ", "COMMAND", "ALL"], status
    report = run({"method": "ALL", "path": "station"}, f"{mode}-all", workspace)
    assert len(report["checks"]) == 8, report
