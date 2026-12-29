"""SMTP Server acceptance cases."""


def configurations():
    yield "starttls_accept", {
        "bind_ip": "127.0.0.1",
        "port": 12525,
        "hostname": "mail.protocol-target-lab.test",
        "starttls_enabled": True,
        "auth_mode": "none",
        "response_mode": "accept",
        "max_message_bytes": 16384,
    }
    yield "auth_required_starttls", {
        "bind_ip": "127.0.0.1",
        "port": 12525,
        "hostname": "auth.protocol-target-lab.test",
        "starttls_enabled": True,
        "auth_mode": "required",
        "username": "labuser",
        "password": "labpass-verify",
        "response_mode": "accept",
        "max_message_bytes": 16384,
    }
    yield "plain_reject_rcpt", {
        "bind_ip": "127.0.0.1",
        "port": 12525,
        "hostname": "reject.protocol-target-lab.test",
        "starttls_enabled": False,
        "auth_mode": "optional",
        "response_mode": "reject_rcpt",
    }
    yield "plain_tempfail_data", {
        "bind_ip": "127.0.0.1",
        "port": 12525,
        "hostname": "tempfail.protocol-target-lab.test",
        "starttls_enabled": False,
        "auth_mode": "none",
        "response_mode": "tempfail_data",
    }


def verify(mode, workspace, invoke, run):
    status = invoke("verification.status")
    assert status["paths"] == ["smtp"], status
    cases = status["cases"]
    if mode == "starttls_accept":
        assert "STARTTLS" in cases and "AUTH" not in cases, status
    elif mode == "auth_required_starttls":
        assert "STARTTLS" in cases and "AUTH" in cases, status
    elif mode == "plain_reject_rcpt":
        assert "STARTTLS" not in cases and "AUTH" in cases, status
    elif mode == "plain_tempfail_data":
        assert "STARTTLS" not in cases and "AUTH" not in cases, status
    report = run({"method": "ALL", "path": "smtp"}, f"{mode}-all", workspace)
    assert report["passed"] is True, report
    assert len(report["checks"]) >= 3, report
