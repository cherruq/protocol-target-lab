"""BFD peer acceptance cases."""
def configurations():
    for mode in ("normal", "poll", "quiet", "wrong-your", "ttl254", "short"):
        scenario = {"mode": mode}
        if mode != "normal":
            scenario["after_up_ms"] = 1000
        if mode not in ("normal", "poll"):
            scenario["duration_ms"] = 4000
        yield mode, {"scenario": scenario}


def verify(mode, workspace, invoke, run):
    state = invoke("runtime")
    assert state["available"] and state["source_container_id"] == workspace["container_id"]
    report = run({"method": "ALL", "path": "session"}, mode, workspace)
    assert len(report["checks"]) == 2
    assert len({c["response"]["epoch_id"] for c in report["checks"]}) == 2
    assert report["applied_mode"] == mode
