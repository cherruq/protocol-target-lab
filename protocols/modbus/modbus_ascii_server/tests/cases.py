"""Modbus ASCII Server acceptance cases."""


def configurations():
    yield "normal_readonly", {
        "bind_ip": "127.0.0.1",
        "port": 15023,
        "unit_id": 1,
        "allow_write": False,
        "holding_register_seed": [100, 200, 300, 400],
        "max_connections": 16,
        "response_mode": "normal",
    }
    yield "normal_writable", {
        "bind_ip": "127.0.0.1",
        "port": 15023,
        "unit_id": 5,
        "allow_write": True,
        "holding_register_seed": [77, 88, 99],
        "max_connections": 4,
        "response_mode": "normal",
    }
    yield "slave_busy_fault", {
        "bind_ip": "127.0.0.1",
        "port": 15023,
        "unit_id": 1,
        "allow_write": False,
        "holding_register_seed": [100, 200],
        "max_connections": 8,
        "response_mode": "slave_busy",
    }


def verify(mode, workspace, invoke, run):
    status = invoke("verification.status")
    assert status["paths"] == ["modbus-ascii"], status
    report = run({"method": "ALL", "path": "modbus-ascii"}, f"{mode}-all", workspace)
    assert report["passed"] is True, report
    if mode == "normal_writable":
        wr = run({"method": "WRITE_ROUNDTRIP", "path": "modbus-ascii"}, f"{mode}-write", workspace)
        assert wr["passed"] is True, wr
