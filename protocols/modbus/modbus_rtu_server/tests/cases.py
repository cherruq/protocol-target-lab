"""Modbus RTU Server acceptance cases."""


def configurations():
    yield "normal_readonly", {
        "bind_ip": "127.0.0.1",
        "port": 15022,
        "unit_id": 1,
        "allow_write": False,
        "holding_register_seed": [100, 200, 300, 400],
        "max_connections": 16,
        "response_mode": "normal",
    }
    yield "normal_writable", {
        "bind_ip": "127.0.0.1",
        "port": 15022,
        "unit_id": 4,
        "allow_write": True,
        "holding_register_seed": [50, 60, 70],
        "max_connections": 4,
        "response_mode": "normal",
    }
    yield "illegal_function_fault", {
        "bind_ip": "127.0.0.1",
        "port": 15022,
        "unit_id": 1,
        "allow_write": False,
        "holding_register_seed": [100, 200],
        "max_connections": 8,
        "response_mode": "illegal_function",
    }


def verify(mode, workspace, invoke, run):
    status = invoke("verification.status")
    assert status["paths"] == ["modbus-rtu"], status
    report = run({"method": "ALL", "path": "modbus-rtu"}, f"{mode}-all", workspace)
    assert report["passed"] is True, report
    if mode == "normal_writable":
        wr = run({"method": "WRITE_ROUNDTRIP", "path": "modbus-rtu"}, f"{mode}-write", workspace)
        assert wr["passed"] is True, wr
