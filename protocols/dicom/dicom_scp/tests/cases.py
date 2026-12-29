"""DICOM SCP acceptance cases."""


def configurations():
    yield "plain_normal", {
        "bind_ip": "127.0.0.1",
        "port": 11112,
        "ae_title": "PLAB_SCP",
        "require_called_ae": False,
        "tls_enabled": False,
        "maximum_associations": 16,
        "maximum_pdu_size": 16384,
        "max_dataset_bytes": 16384,
        "response_mode": "normal",
    }
    yield "tls_strict_ae", {
        "bind_ip": "127.0.0.1",
        "port": 11112,
        "ae_title": "PLAB_TLS_SCP",
        "require_called_ae": True,
        "tls_enabled": True,
        "maximum_associations": 1,
        "maximum_pdu_size": 16384,
        "max_dataset_bytes": 16384,
        "response_mode": "normal",
    }
    yield "store_out_of_resources", {
        "bind_ip": "127.0.0.1",
        "port": 11112,
        "ae_title": "PLAB_SCP",
        "require_called_ae": False,
        "tls_enabled": False,
        "max_dataset_bytes": 16384,
        "response_mode": "store_out_of_resources",
    }
    yield "echo_error", {
        "bind_ip": "127.0.0.1",
        "port": 11112,
        "ae_title": "PLAB_SCP",
        "require_called_ae": False,
        "tls_enabled": False,
        "max_dataset_bytes": 16384,
        "response_mode": "echo_error",
    }


def verify(mode, workspace, invoke, run):
    status = invoke("verification.status")
    assert status["paths"] == ["dicom"], status
    cases = status["cases"]
    if mode == "tls_strict_ae":
        assert "AE_REJECT" in cases, status
    else:
        assert "AE_REJECT" not in cases, status
    report = run({"method": "ALL", "path": "dicom"}, f"{mode}-all", workspace)
    assert report["passed"] is True, report
    assert len(report["checks"]) >= 4, report
