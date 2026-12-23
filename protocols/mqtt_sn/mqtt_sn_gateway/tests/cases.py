"""MQTT-SN gateway acceptance cases."""


def configurations():
    yield "default", {
        "bind_ip": "0.0.0.0",
        "port": 1884,
        "discovery_group": "239.192.0.2",
        "discovery_port": 1885,
        "gateway_id": 1,
        "broker_host": "127.0.0.1",
        "broker_port": 28897,
        "predefined_topics": [{"topic_id": 1, "topic": "plab/predefined"}],
    }
    yield "boundary", {
        "bind_ip": "0.0.0.0",
        "port": 18840,
        "discovery_group": "239.192.0.9",
        "discovery_port": 18841,
        "gateway_id": 255,
        "broker_host": "127.0.0.1",
        "broker_port": 28899,
        "predefined_topics": [
            {"topic_id": 1, "topic": "plab/predefined/alpha"},
            {"topic_id": 65534, "topic": "x" * 128},
        ],
    }


def verify(mode, workspace, invoke, run):
    status = invoke("verification.status")
    assert status["paths"] == ["plab/test"], status
    assert status["cases"] == [
        "CONNECT",
        "REGISTER_PUBLISH",
        "PREDEFINED_PUBLISH",
        "DISCOVERY",
        "ALL",
    ], status
    report = run({"method": "ALL", "path": "plab/test"}, f"{mode}-all", workspace)
    assert len(report["checks"]) == 8, report
