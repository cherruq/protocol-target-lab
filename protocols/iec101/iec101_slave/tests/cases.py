"""IEC 101 Slave acceptance cases."""


def configurations():
    yield "default", {
        "wire_profile": "iec101-unbalanced-dual",
        "bind_ip": "0.0.0.0",
        "serial": {"baud_rate": 9600, "data_bits": 8, "parity": "N", "stop_bits": 1},
        "single": {
            "port": 24741,
            "link_address": 1,
            "originator_address": 0,
            "common_address": 1,
            "single_char_ack": False,
            "point": {"ioa": 1, "value": True},
        },
        "double": {
            "port": 24742,
            "link_address": 4660,
            "originator_address": 7,
            "common_address": 513,
            "single_char_ack": False,
            "point": {"ioa": 1, "value": True},
        },
    }
    yield "boundary", {
        "wire_profile": "iec101-unbalanced-dual",
        "bind_ip": "127.0.0.1",
        "serial": {"baud_rate": 9600, "data_bits": 8, "parity": "N", "stop_bits": 1},
        "single": {
            "port": 24751,
            "link_address": 254,
            "originator_address": 0,
            "common_address": 254,
            "single_char_ack": True,
            "point": {"ioa": 255, "value": False},
        },
        "double": {
            "port": 24752,
            "link_address": 65534,
            "originator_address": 255,
            "common_address": 65534,
            "single_char_ack": True,
            "point": {"ioa": 16777215, "value": False},
        },
    }


def verify(mode, workspace, invoke, run):
    status = invoke("verification.status")
    assert status["paths"] == ["dual", "single", "double"], status
    assert status["cases"] == ["RESET_STATUS", "CLASS2", "GI", "STREAM", "ALL"], status
    report = run({"method": "ALL", "path": "dual"}, f"{mode}-all-dual", workspace)
    assert len(report["checks"]) == 16, report
