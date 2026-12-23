"""PROFINET DCP/PTCP Target acceptance cases."""


def configurations():
    yield (
        "owned_l2_good",
        {
            "ptcp_n": {"mac": "02:00:00:00:86:21", "scenario": {"mode": "good"}},
            "ptcp_f": {
                "mac": "02:00:00:00:86:22",
                "scenario": {"mode": "good"},
                "truncated_follow_up_size": 37,
            },
        },
    )
    yield (
        "owned_l2_faults",
        {
            "ptcp_n": {
                "mac": "02:00:00:00:86:21",
                "scenario": {"mode": "old-seq-first"},
            },
            "ptcp_f": {
                "mac": "02:00:00:00:86:22",
                "scenario": {"mode": "good"},
                "truncated_follow_up_size": 37,
            },
        },
    )


def verify(name, workspace, invoke, run):
    state = invoke("runtime")
    assert state["available"] and state["source_container_id"] == workspace["container_id"]
    runtime = state["runtime"]
    assert runtime["protocol"] == "profinet"
    assert runtime["worker_ready_after_bind"] is True
    assert runtime["components"]["dcp"]["ready"] is True
    assert runtime["components"]["ptcp_n"]["ready"] is True
    assert runtime["components"]["ptcp_f"]["ready"] is True

    report = run({"method": "ALL", "path": "suite"}, name, workspace)
    assert report["passed"] is True
    assert len(report["checks"]) == 24
    assert report["summary"]["actual_requests"] == 26
    assert report["summary"]["unexpected_responses"] == 0
    if workspace["applied_config"]["ptcp_n"]["scenario"]["mode"] == "good":
        assert report["summary"]["matched_responses"] == 20
        assert report["summary"]["other_node_responses"] == 6
    else:
        assert report["summary"]["matched_responses"] == 22
        assert report["summary"]["other_node_responses"] == 8
