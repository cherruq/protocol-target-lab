"""DHCP Server acceptance cases."""


def configurations():
    yield (
        "owned_l2_authoritative",
        {
            "subnet_cidr": "10.240.67.0/24",
            "server_ip": "10.240.67.2",
            "pool_start": "10.240.67.50",
            "pool_end": "10.240.67.150",
            "lease_seconds": 300,
            "router_ip": "10.240.67.1",
            "dns_server_ip": "10.240.67.2",
            "domain_name": "dhcp.protocol-target-lab.test",
            "authoritative": True,
        },
    )
    yield (
        "owned_l2_non_authoritative_minimal",
        {
            "subnet_cidr": "10.240.68.0/24",
            "server_ip": "10.240.68.2",
            "pool_start": "10.240.68.20",
            "pool_end": "10.240.68.40",
            "lease_seconds": 180,
            "router_ip": "",
            "dns_server_ip": "",
            "domain_name": "",
            "authoritative": False,
        },
    )


def verify(name, workspace, invoke, run):
    state = invoke("runtime")
    assert state["available"] and state["source_container_id"] == workspace["container_id"]
    runtime = state["runtime"]
    assert runtime["protocol"] == "dhcp"
    assert runtime["worker_ready_after_bind"] is True
    assert runtime["dnsmasq"]["ready"] is True

    report = run({"method": "ALL", "path": "dhcp"}, name, workspace)
    assert report["passed"] is True
    assert len(report["checks"]) == 3
    assert report["summary"]["passed"] == 3
    assert report["summary"]["failed"] == 0
