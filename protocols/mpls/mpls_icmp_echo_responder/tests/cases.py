"""MPLS ICMP Echo Responder acceptance cases."""


def configurations():
    yield (
        "bridge_normal",
        {
            "link": {"mode": "docker-bridge"},
            "label": 58,
            "reply_ttl": 64,
            "scenario": {"mode": "normal"},
        },
    )
    yield (
        "bridge_silent",
        {
            "link": {"mode": "docker-bridge"},
            "label": 100,
            "reply_ttl": 64,
            "scenario": {"mode": "silent"},
        },
    )
    yield (
        "bridge_short_ethernet_boundary",
        {
            "link": {"mode": "docker-bridge"},
            "label": 58,
            "reply_ttl": 64,
            "scenario": {"mode": "short-ethernet"},
        },
    )


def verify(name, workspace, invoke, run):
    state = invoke("runtime")
    assert state["available"] and state["source_container_id"] == workspace["container_id"]
    runtime = state["runtime"]
    assert runtime["protocol"] == "mpls"
    assert runtime["worker_ready_after_bind"] is True
    assert runtime["link_mode"] == "docker-bridge"
    assert runtime["filter"]["attached"] is True
    scenario = workspace["applied_config"]["scenario"]["mode"]
    assert runtime["scenario"] == scenario
    if scenario == "short-ethernet":
        report = run({"method": "TX_BOUNDARY", "path": "echo"}, name, workspace)
        assert report["verification_layer"] == "tx_boundary"
        assert len(report["checks"]) == 6
        assert report["summary"]["actual_requests"] == 18
        assert report["summary"]["actual_responses"] == 0
    else:
        report = run({"method": "ALL", "path": "echo"}, name, workspace)
        assert report["verification_layer"] == "ethernet_receive"
        assert len(report["checks"]) == 8
        assert report["summary"]["actual_requests"] == 8
        expected_responses = 0 if scenario == "silent" else 6
        assert report["summary"]["actual_responses"] == expected_responses
