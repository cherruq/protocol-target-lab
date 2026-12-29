"""RIPv1 Router acceptance cases."""


def configurations():
    yield (
        "owned_l2_classful_default",
        {
            "subnet_cidr": "10.240.51.0/24",
            "router_ip": "10.240.51.2",
            "peer_ip": "10.240.51.3",
            "router_id": "10.240.51.2",
            "update_time": 5,
            "timeout_time": 30,
            "advertised_routes": ["192.168.101.0/24", "192.168.102.0/24"],
        },
    )
    yield (
        "owned_l2_mixed_classful",
        {
            "subnet_cidr": "10.240.54.0/24",
            "router_ip": "10.240.54.2",
            "peer_ip": "10.240.54.3",
            "router_id": "10.240.54.2",
            "update_time": 4,
            "timeout_time": 20,
            "advertised_routes": ["172.30.0.0/16", "192.168.108.0/24"],
        },
    )


def verify(name, workspace, invoke, run):
    state = invoke("runtime")
    assert state["available"] and state["source_container_id"] == workspace["container_id"]
    runtime = state["runtime"]
    assert runtime["protocol"] == "rip"
    assert runtime["rip_version"] == 1
    assert runtime["worker_ready_after_bind"] is True
    assert runtime["bird"]["ready"] is True

    report = run({"method": "ALL", "path": "rip-v1"}, name, workspace)
    assert report["passed"] is True
    assert len(report["checks"]) == 3
    assert report["summary"]["passed"] == 3
    assert report["summary"]["failed"] == 0
