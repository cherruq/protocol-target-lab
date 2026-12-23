"""RTPv2 UDP structural receiver acceptance cases."""


def configurations():
    yield "default", {
        "bind_ip": "127.0.0.1",
        "port": 15004,
        "max_packet_size": 2048,
    }
    yield "compact", {
        "bind_ip": "127.0.0.1",
        "port": 15006,
        "max_packet_size": 256,
    }


def verify(mode, workspace, invoke, run):
    status = invoke("verification.status")
    assert status["paths"] == ["stream"], status
    assert status["cases"] == [
        "BASIC",
        "CSRC_EXTENSION",
        "PADDING",
        "SEQUENCE",
        "ALL",
    ], status
    report = run({"method": "ALL", "path": "stream"}, f"{mode}-all", workspace)
    assert len(report["checks"]) == 8, report
    assert all(
        check.get("response", {}).get("rtp_reply_expected") is False
        and check.get("response", {}).get("observations")
        for check in report["checks"]
    ), report
