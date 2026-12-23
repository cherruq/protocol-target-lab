"""VXLAN ARP responder acceptance cases."""

MODES = (
    "normal",
    "silent",
    "wrong-vni",
    "clear-i",
    "wrong-eth-dst",
    "wrong-sha",
    "wrong-spa",
    "wrong-tha",
    "wrong-tpa",
    "short-header",
    "short-arp",
)


def configurations():
    for mode in MODES:
        yield mode, {"scenario": {"mode": mode}}


def verify(mode, workspace, invoke, run):
    state = invoke("runtime")
    assert state["available"] and state["source_container_id"] == workspace["container_id"]
    report = run({"method": "ALL", "path": "arp"}, mode, workspace)
    assert len(report["checks"]) == 8
    assert report["applied_mode"] == mode
    assert report["all_means_current_mode"] is True
