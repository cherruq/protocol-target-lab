"""FTP Server acceptance cases."""


def configurations():
    yield "readonly_anon", {
        "bind_ip": "127.0.0.1",
        "port": 12121,
        "passive_port_start": 21200,
        "passive_port_end": 21215,
        "masquerade_address": "",
        "banner": "Protocol Target Lab FTP readonly ready.",
        "anonymous_enabled": True,
        "allow_write": False,
        "max_file_bytes": 16384,
    }
    yield "writable_auth_only", {
        "bind_ip": "127.0.0.1",
        "port": 12121,
        "passive_port_start": 21200,
        "passive_port_end": 21215,
        "masquerade_address": "198.51.100.10",
        "banner": "Protocol Target Lab FTP writable ready.",
        "anonymous_enabled": False,
        "allow_write": True,
        "username": "labftp",
        "password": "labpass-verify",
        "max_file_bytes": 8192,
    }


def verify(mode, workspace, invoke, run):
    status = invoke("verification.status")
    assert status["paths"] == ["ftp"], status
    cases = status["cases"]
    if mode == "readonly_anon":
        assert "WRITE_ROUNDTRIP" not in cases, status
    elif mode == "writable_auth_only":
        assert "WRITE_ROUNDTRIP" in cases, status

    report = run({"method": "ALL", "path": "ftp"}, f"{mode}-all", workspace)
    assert report["passed"] is True, report
    assert len(report["checks"]) == 4, report

    if mode == "writable_auth_only":
        write_report = run(
            {"method": "WRITE_ROUNDTRIP", "path": "ftp"},
            f"{mode}-write",
            workspace,
        )
        assert write_report["passed"] is True, write_report
        assert len(write_report["checks"]) == 1, write_report
