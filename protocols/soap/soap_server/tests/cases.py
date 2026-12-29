"""SOAP 1.1/1.2 server acceptance cases."""


def configurations():
    yield "both_plain", {
        "bind_ip": "127.0.0.1",
        "port": 18080,
        "tls_enabled": False,
        "tls_port": 18443,
        "service_path": "/soap",
        "soap_version": "both",
        "response_mode": "normal",
    }
    yield "soap11_only", {
        "bind_ip": "127.0.0.1",
        "port": 18080,
        "tls_enabled": False,
        "tls_port": 18443,
        "service_path": "/soap",
        "soap_version": "1.1",
        "response_mode": "normal",
    }
    yield "soap12_tls", {
        "bind_ip": "127.0.0.1",
        "port": 18080,
        "tls_enabled": True,
        "tls_port": 18443,
        "service_path": "/v1/soap",
        "soap_version": "1.2",
        "response_mode": "normal",
    }
    yield "soap_fault_mode", {
        "bind_ip": "127.0.0.1",
        "port": 18080,
        "tls_enabled": False,
        "tls_port": 18443,
        "service_path": "/soap",
        "soap_version": "both",
        "response_mode": "soap_fault",
    }
    yield "http_error_mode", {
        "bind_ip": "127.0.0.1",
        "port": 18080,
        "tls_enabled": False,
        "tls_port": 18443,
        "service_path": "/soap",
        "soap_version": "both",
        "response_mode": "http_error",
    }
    yield "malformed_xml_mode", {
        "bind_ip": "127.0.0.1",
        "port": 18080,
        "tls_enabled": False,
        "tls_port": 18443,
        "service_path": "/soap",
        "soap_version": "both",
        "response_mode": "malformed_xml",
    }


def verify(mode, workspace, invoke, run):
    status = invoke("verification.status")
    expected_path = "/v1/soap" if mode == "soap12_tls" else "/soap"
    assert status["paths"] == [expected_path], status
    cases = status["cases"]
    if mode == "both_plain":
        assert "SOAP11" in cases and "SOAP12" in cases and "TLS" not in cases, status
    elif mode == "soap11_only":
        assert "SOAP11" in cases and "SOAP12" not in cases and "TLS" not in cases, status
    elif mode == "soap12_tls":
        assert "SOAP12" in cases and "SOAP11" not in cases and "TLS" in cases, status
    report = run({"method": "ALL", "path": expected_path}, f"{mode}-all", workspace)
    assert report["passed"] is True, report
    assert len(report["checks"]) >= 6, report
