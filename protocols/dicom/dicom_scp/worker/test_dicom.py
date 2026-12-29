"""Unit and live loopback tests for DICOM SCP worker (pynetdicom + pydicom) and client."""
from __future__ import annotations

import atexit
import io
import json
from pathlib import Path
import shutil
import sys
import tempfile
import threading
import time
import unittest
from unittest.mock import patch
import zipfile

# Extract vendored pure-Python wheels to a temp directory when running unit tests on a host
# without pynetdicom/pydicom installed (pydicom reads data/urls.json from real filesystem paths).
_THIRD_PARTY = Path(__file__).resolve().parent.parent / "image" / "third-party"
_WHEELS = sorted(_THIRD_PARTY.glob("*.whl"))
if _WHEELS:
    _EXTRACT_DIR = tempfile.mkdtemp(prefix="plab-dicom-unit-deps-")
    atexit.register(shutil.rmtree, _EXTRACT_DIR, True)
    for _whl in _WHEELS:
        with zipfile.ZipFile(_whl) as _zf:
            _zf.extractall(_EXTRACT_DIR)
    if _EXTRACT_DIR not in sys.path:
        sys.path.insert(0, _EXTRACT_DIR)

import client as dicom_client
import server as dicom_server
from dicom_config import validate_config


def base_config(**overrides: object) -> dict[str, object]:
    cfg: dict[str, object] = {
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
    cfg.update(overrides)
    return cfg


class DicomConfigTests(unittest.TestCase):
    def test_valid_config(self) -> None:
        cfg = validate_config(base_config(ae_title="MY SCP 01"))
        self.assertEqual(cfg["port"], 11112)
        self.assertEqual(cfg["ae_title"], "MY SCP 01")

    def test_rejects_invalid_and_unknown_fields(self) -> None:
        for key, value in [
            ("bind_ip", "224.0.0.1"),
            ("bind_ip", "255.255.255.255"),
            ("bind_ip", "not-an-ip"),
            ("port", 0),
            ("port", 65536),
            ("port", True),
            ("ae_title", ""),
            ("ae_title", " " * 4),
            ("ae_title", " LEADING"),
            ("ae_title", "TRAILING "),
            ("ae_title", "BAD\\SLASH"),
            ("ae_title", "BAD\tCTRL"),
            ("ae_title", "A" * 17),
            ("require_called_ae", "true"),
            ("tls_enabled", 1),
            ("maximum_associations", 0),
            ("maximum_associations", 65),
            ("maximum_pdu_size", 4095),
            ("maximum_pdu_size", 131073),
            ("max_dataset_bytes", 4095),
            ("max_dataset_bytes", 4194305),
            ("response_mode", "drop"),
        ]:
            with self.assertRaises(ValueError, msg=f"{key}={value!r}"):
                validate_config(base_config(**{key: value}))

        with self.assertRaises(ValueError):
            validate_config({**base_config(), "unknown_field": 1})


class RunningLoopbackScp:
    """Run the real pynetdicom SCP on an ephemeral loopback port."""

    def __init__(self, config: dict[str, object]) -> None:
        self.config = validate_config(config)
        self.port: int = 0
        self.logs = io.StringIO()
        self._ready = threading.Event()
        self._stop = threading.Event()
        self._error: BaseException | None = None
        self._thread = threading.Thread(target=self._run, daemon=True)

    def _run(self) -> None:
        def on_ready(port: int) -> None:
            self.port = port
            self._ready.set()

        try:
            with patch.object(sys, "stdout", self.logs):
                dicom_server.serve(
                    self.config,
                    bind_port=0,
                    ready_callback=on_ready,
                    stop_event=self._stop,
                    install_signals=False,
                )
        except BaseException as exc:
            self._error = exc
            self._ready.set()

    def __enter__(self) -> RunningLoopbackScp:
        self._thread.start()
        if not self._ready.wait(timeout=5.0):
            raise TimeoutError("DICOM loopback test SCP did not become ready")
        if self._error is not None:
            raise self._error
        return self

    def __exit__(self, *args: object) -> None:
        self._stop.set()
        self._thread.join(timeout=5.0)


class DicomLoopbackTests(unittest.TestCase):
    def test_normal_mode_echo_store_oversize_and_find(self) -> None:
        cfg = base_config(
            response_mode="normal",
            max_dataset_bytes=8192,
            require_called_ae=False,
            tls_enabled=False,
        )
        with RunningLoopbackScp(cfg) as srv:
            deadline = time.monotonic() + 20.0
            echo = dicom_client.check_c_echo("127.0.0.1", srv.port, cfg, deadline)
            self.assertTrue(echo["passed"], echo)
            self.assertEqual(echo["response"]["status"], "0x0000")

            store_checks = dicom_client.check_c_store("127.0.0.1", srv.port, cfg, deadline)
            self.assertEqual(len(store_checks), 2)
            self.assertTrue(store_checks[0]["passed"], store_checks[0])
            self.assertEqual(store_checks[0]["response"]["status"], "0x0000")
            self.assertTrue(store_checks[1]["passed"], store_checks[1])
            self.assertEqual(store_checks[1]["response"]["status"], "0xA700")

            find = dicom_client.check_c_find("127.0.0.1", srv.port, cfg, deadline)
            self.assertTrue(find["passed"], find)
            self.assertEqual(find["response"]["matched_patient_ids"], ["PLAB-SYN-001", "PLAB-SYN-002"])

        log_output = srv.logs.getvalue()
        self.assertIn("dicom_scp_ready", log_output)
        self.assertIn("c_store_accepted", log_output)
        self.assertIn("c_store_rejected", log_output)
        self.assertIn("dicom_scp_stopped", log_output)
        # Non-PHI logging check: PatientName from C-STORE must never be logged.
        self.assertNotIn("LAB^VERIFY^SCU", log_output)

    def test_fault_response_modes_store_out_of_resources_and_echo_error(self) -> None:
        for mode, expected_echo, expected_store in [
            ("store_out_of_resources", "0x0000", "0xA700"),
            ("echo_error", "0xC000", "0x0000"),
        ]:
            cfg = base_config(response_mode=mode, max_dataset_bytes=8192)
            with RunningLoopbackScp(cfg) as srv:
                deadline = time.monotonic() + 20.0
                echo = dicom_client.check_c_echo("127.0.0.1", srv.port, cfg, deadline)
                self.assertTrue(echo["passed"], echo)
                self.assertEqual(echo["response"]["status"], expected_echo)

                store_checks = dicom_client.check_c_store("127.0.0.1", srv.port, cfg, deadline)
                for item in store_checks:
                    self.assertTrue(item["passed"], item)
                self.assertEqual(store_checks[0]["response"]["status"], expected_store)

                find = dicom_client.check_c_find("127.0.0.1", srv.port, cfg, deadline)
                self.assertTrue(find["passed"], find)

    def test_tls_require_called_ae_and_single_association_slot_sequential(self) -> None:
        cfg = base_config(
            ae_title="PLAB_TLS_SCP",
            require_called_ae=True,
            tls_enabled=True,
            maximum_associations=1,
            max_dataset_bytes=8192,
            response_mode="normal",
        )
        with RunningLoopbackScp(cfg) as srv:
            deadline = time.monotonic() + 25.0
            echo = dicom_client.check_c_echo("127.0.0.1", srv.port, cfg, deadline)
            self.assertTrue(echo["passed"], echo)
            self.assertTrue(echo["response"]["tls"])

            store_checks = dicom_client.check_c_store("127.0.0.1", srv.port, cfg, deadline)
            for item in store_checks:
                self.assertTrue(item["passed"], item)

            find = dicom_client.check_c_find("127.0.0.1", srv.port, cfg, deadline)
            self.assertTrue(find["passed"], find)

            reject = dicom_client.check_ae_reject("127.0.0.1", srv.port, cfg, deadline)
            self.assertTrue(reject["passed"], reject)
            self.assertEqual(
                reject["response"]["a_associate_rj"],
                {"result": 1, "source": 1, "reason": 7},
            )

            # Verify another C-ECHO still succeeds immediately after AE_REJECT on 1-slot SCP.
            echo_after = dicom_client.check_c_echo("127.0.0.1", srv.port, cfg, deadline)
            self.assertTrue(echo_after["passed"], echo_after)

    def test_concurrent_association_limit_and_patient_root_find(self) -> None:
        from pydicom.dataset import Dataset
        from pynetdicom.sop_class import (
            PatientRootQueryRetrieveInformationModelFind,
            Verification,
        )

        cfg = base_config(maximum_associations=1)
        with RunningLoopbackScp(cfg) as srv:
            deadline = time.monotonic() + 15.0
            # Hold 1 active association; a simultaneous 2nd association must receive A-ASSOCIATE-RJ (2,3,2).
            assoc1, _ = dicom_client.associate_with_retry(
                "127.0.0.1", srv.port, "PLAB_SCP", [Verification], False, 16384, deadline
            )
            self.assertTrue(assoc1.is_established)
            try:
                assoc2, rej = dicom_client._associate_once(
                    "127.0.0.1", srv.port, "PLAB_SCP", [Verification], False, 16384
                )
                try:
                    self.assertFalse(assoc2.is_established)
                    self.assertTrue(assoc2.is_rejected)
                    self.assertEqual(rej, {"result": 2, "source": 3, "reason": 2})
                finally:
                    dicom_client._release_or_abort(assoc2)
            finally:
                dicom_client._release_or_abort(assoc1)

            # Once slot is released, Patient Root C-FIND must succeed.
            assoc3, _ = dicom_client.associate_with_retry(
                "127.0.0.1",
                srv.port,
                "PLAB_SCP",
                [PatientRootQueryRetrieveInformationModelFind],
                False,
                16384,
                deadline,
            )
            self.assertTrue(assoc3.is_established)
            try:
                query = Dataset()
                query.QueryRetrieveLevel = "PATIENT"
                query.PatientID = "PLAB-SYN-*"
                query.PatientName = ""
                found = []
                for status, ident in assoc3.send_c_find(
                    query, PatientRootQueryRetrieveInformationModelFind
                ):
                    if status and int(status.Status) in (0xFF00, 0xFF01) and ident is not None:
                        found.append(str(ident.PatientID))
                self.assertEqual(sorted(found), ["PLAB-SYN-001", "PLAB-SYN-002"])
            finally:
                dicom_client._release_or_abort(assoc3)

    def test_wire_cap_aborts_unbounded_pdata_stream_and_recovers_slot(self) -> None:
        from pynetdicom.sop_class import SecondaryCaptureImageStorage

        cfg = base_config(
            maximum_associations=1,
            maximum_pdu_size=16384,
            max_dataset_bytes=4096,
        )
        # Wire ceiling = 4096 + max(65536, 32768) = 69632 bytes.
        with RunningLoopbackScp(cfg) as srv:
            deadline = time.monotonic() + 20.0
            # First verify moderate oversize (> max_dataset_bytes, <= wire ceiling) still gets clean 0xA700.
            store_checks = dicom_client.check_c_store("127.0.0.1", srv.port, cfg, deadline)
            self.assertTrue(store_checks[1]["passed"], store_checks[1])
            self.assertEqual(store_checks[1]["response"]["status"], "0xA700")

            # Now send a stream exceeding the wire P-DATA-TF ceiling (~140 KiB > 69632 B).
            huge_ds = dicom_client.build_synthetic_sc_dataset(payload_bytes=140000)
            assoc, _ = dicom_client.associate_with_retry(
                "127.0.0.1",
                srv.port,
                "PLAB_SCP",
                [SecondaryCaptureImageStorage],
                False,
                16384,
                deadline,
            )
            self.assertTrue(assoc.is_established)
            try:
                status = assoc.send_c_store(huge_ds)
                # Association must be aborted before completing C-STORE (empty/missing status).
                self.assertTrue(
                    status is None or "Status" not in status,
                    f"expected aborted C-STORE without status, got {status!r}",
                )
            finally:
                dicom_client._release_or_abort(assoc)

            # Verify server remains healthy and single association slot recovers cleanly.
            echo_after = dicom_client.check_c_echo("127.0.0.1", srv.port, cfg, deadline)
            self.assertTrue(echo_after["passed"], echo_after)

        log_output = srv.logs.getvalue()
        self.assertIn("pdata_limit_exceeded", log_output)


if __name__ == "__main__":
    unittest.main()
