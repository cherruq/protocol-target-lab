"""RTCPv2 SR/SDES compound UDP structural receiver acceptance cases."""


def configurations():
    yield "default", {
        "bind_ip": "127.0.0.1",
        "port": 15005,
        "max_packet_size": 2048,
        "packet_profile": "sr-sdes",
    }
    yield "compact", {
        "bind_ip": "127.0.0.1",
        "port": 15007,
        "max_packet_size": 64,
        "packet_profile": "sr-sdes",
    }


def verify(mode, workspace, invoke, run):
    status = invoke("verification.status")
    assert status["paths"] == ["session"], status
    assert status["cases"] == [
        "SR_SDES",
        "REPORT_BLOCKS",
        "SDES_ITEMS",
        "PADDING",
        "ALL",
    ], status
    report = run({"method": "ALL", "path": "session"}, f"{mode}-all", workspace)
    assert len(report["checks"]) == 8, report
    assert all(
        check.get("response", {}).get("rtcp_reply_expected") is False
        and check.get("response", {}).get("observations")
        for check in report["checks"]
    ), report
