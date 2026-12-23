"""MQTT broker acceptance cases."""


def configurations():
    yield "default", {
        "bind_ip": "0.0.0.0",
        "port": 18883,
        "max_connections": 32,
        "max_packet_size": 1048576,
    }
    yield "boundary", {
        "bind_ip": "127.0.0.1",
        "port": 18884,
        "max_connections": 2,
        "max_packet_size": 128,
    }


def verify(mode, workspace, invoke, run):
    status = invoke("verification.status")
    assert status["paths"] == ["plab/test"], status
    assert status["cases"] == [
        "MQTT311_QOS0",
        "MQTT311_QOS1",
        "MQTT311_QOS2",
        "MQTT5_QOS0",
        "MQTT5_QOS1",
        "MQTT5_QOS2",
        "ALL",
    ], status
    report = run({"method": "ALL", "path": "plab/test"}, f"{mode}-all", workspace)
    assert len(report["checks"]) == 12, report
