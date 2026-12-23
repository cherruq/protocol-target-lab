"""IGMP Member acceptance cases."""


def configurations():
    yield (
        "bridge_single_group",
        {
            "link": {"mode": "docker-bridge"},
            "groups": ["239.192.19.1"],
        },
    )
    yield (
        "bridge_multi_group",
        {
            "link": {"mode": "docker-bridge"},
            "groups": ["239.192.19.1", "239.192.19.2"],
        },
    )


def verify(name, workspace, invoke, run):
    state = invoke("runtime")
    assert state["available"] and state["source_container_id"] == workspace["container_id"]
    runtime = state["runtime"]
    assert runtime["protocol"] == "igmp"
    assert runtime["worker_ready_after_bind"] is True
    assert runtime["link_mode"] == "docker-bridge"
    groups = workspace["applied_config"]["groups"]
    assert [g["group"] for g in runtime["membership"]["groups"]] == groups
    report = run({"method": "ALL", "path": "membership"}, name, workspace)
    assert len(report["checks"]) == 4
    assert report["summary"]["actual_queries"] == 4
    assert report["summary"]["actual_reports"] == 2 * len(groups) + 2
