"""Modbus TCP Server acceptance cases."""


def configurations():
    yield "normal_readonly", {
        "bind_ip": "127.0.0.1",
        "port": 15020,
        "unit_id": 1,
        "allow_write": False,
        "holding_register_seed": [100, 200, 300, 400],
        "max_connections": 16,
        "response_mode": "normal",
    }
    yield "normal_writable_single_slot", {
        "bind_ip": "127.0.0.1",
        "port": 15020,
        "unit_id": 7,
        "allow_write": True,
        "holding_register_seed": [11, 22, 33, 44, 55],
        "max_connections": 1,
        "response_mode": "normal",
    }
    yield "illegal_function_fault", {
        "bind_ip": "127.0.0.1",
        "port": 15020,
        "unit_id": 1,
        "allow_write": False,
        "holding_register_seed": [100, 200],
        "max_connections": 8,
        "response_mode": "illegal_function",
    }
    yield "slave_busy_fault", {
        "bind_ip": "127.0.0.1",
        "port": 15020,
        "unit_id": 1,
        "allow_write": False,
        "holding_register_seed": [100, 200],
        "max_connections": 8,
        "response_mode": "slave_busy",
    }


def verify(mode, workspace, invoke, run):
    status = invoke("verification.status")
    assert status["paths"] == ["modbus-tcp"], status
    cases = status["cases"]
    if mode == "normal_writable_single_slot":
        assert "WRITE_ROUNDTRIP" in cases, status
    else:
        assert "WRITE_ROUNDTRIP" not in cases, status
    report = run({"method": "ALL", "path": "modbus-tcp"}, f"{mode}-all", workspace)
    assert report["passed"] is True, report
    if mode == "normal_writable_single_slot":
        wr = run({"method": "WRITE_ROUNDTRIP", "path": "modbus-tcp"}, f"{mode}-write", workspace)
        assert wr["passed"] is True, wr
