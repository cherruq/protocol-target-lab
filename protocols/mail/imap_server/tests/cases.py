"""IMAP Server acceptance cases."""


def configurations():
    yield "plain_readonly", {
        "bind_ip": "127.0.0.1",
        "port": 11143,
        "tls_enabled": False,
        "tls_port": 11993,
        "username": "labmail",
        "password": "labpass-imap",
        "allow_mailbox_write": False,
        "max_connections": 16,
    }
    yield "tls_writable", {
        "bind_ip": "127.0.0.1",
        "port": 11143,
        "tls_enabled": True,
        "tls_port": 11993,
        "username": "labmail",
        "password": "labpass-imap-tls",
        "allow_mailbox_write": True,
        "max_connections": 32,
    }


def verify(mode, workspace, invoke, run):
    status = invoke("verification.status")
    assert status["paths"] == ["imap"], status
    cases = status["cases"]
    if mode == "plain_readonly":
        assert "TLS" not in cases and "WRITE_ROUNDTRIP" not in cases, status
    else:
        assert "TLS" in cases and "WRITE_ROUNDTRIP" in cases, status
    report = run({"method": "ALL", "path": "imap"}, f"{mode}-all", workspace)
    assert report["passed"] is True, report
    if mode == "tls_writable":
        write_report = run({"method": "WRITE_ROUNDTRIP", "path": "imap"}, f"{mode}-write", workspace)
        assert write_report["passed"] is True, write_report
