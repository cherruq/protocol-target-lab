"""LLDP Agent acceptance cases."""


def configurations():
    yield (
        "owned_l2_tx_rx",
        {
            "system_name": "plab-lldp-agent",
            "system_description": "Protocol Target Lab LLDP Agent",
            "port_description": "lab-data-0",
            "tx_interval": 5,
            "tx_hold": 4,
            "receive_only": False,
        },
    )
    yield (
        "owned_l2_rx_only",
        {
            "system_name": "plab-lldp-rxonly",
            "system_description": "LLDP Receive Only Mode",
            "port_description": "lab-rx-0",
            "tx_interval": 3,
            "tx_hold": 4,
            "receive_only": True,
        },
    )


def verify(name, workspace, invoke, run):
    state = invoke("runtime")
    assert state["available"] and state["source_container_id"] == workspace["container_id"]
    runtime = state["runtime"]
    assert runtime["protocol"] == "lldp"
    assert runtime["worker_ready_after_bind"] is True
    assert runtime["lldpd"]["ready"] is True

    report = run({"method": "ALL", "path": "lldp"}, name, workspace)
    assert report["passed"] is True
    assert len(report["checks"]) == 3
    assert report["summary"]["passed"] == 3
    assert report["summary"]["failed"] == 0
