"""RIPv2 Router acceptance cases."""


def configurations():
    yield (
        "owned_l2_vlsm_no_auth",
        {
            "subnet_cidr": "10.240.52.0/24",
            "router_ip": "10.240.52.2",
            "peer_ip": "10.240.52.3",
            "router_id": "10.240.52.2",
            "update_time": 5,
            "timeout_time": 30,
            "advertised_routes": ["192.168.201.0/24", "10.99.1.0/26"],
            "auth_mode": "none",
            "auth_password": "labripv2",
        },
    )
    yield (
        "owned_l2_vlsm_plaintext_auth",
        {
            "subnet_cidr": "10.240.53.0/24",
            "router_ip": "10.240.53.2",
            "peer_ip": "10.240.53.3",
            "router_id": "10.240.53.2",
            "update_time": 5,
            "timeout_time": 30,
            "advertised_routes": ["192.168.202.0/24", "10.99.2.0/26"],
            "auth_mode": "plaintext",
            "auth_password": "labripv2",
        },
    )


def verify(name, workspace, invoke, run):
    state = invoke("runtime")
    assert state["available"] and state["source_container_id"] == workspace["container_id"]
    runtime = state["runtime"]
    assert runtime["protocol"] == "rip"
    assert runtime["rip_version"] == 2
    assert runtime["worker_ready_after_bind"] is True
    assert runtime["bird"]["ready"] is True

    report = run({"method": "ALL", "path": "rip-v2"}, name, workspace)
    assert report["passed"] is True
    expected = 4 if name == "owned_l2_vlsm_plaintext_auth" else 3
    assert len(report["checks"]) == expected
    assert report["summary"]["passed"] == expected
    assert report["summary"]["failed"] == 0
