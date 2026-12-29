#!/usr/bin/env python3
"""Independent bounded DICOM SCU verification client using pynetdicom and pydicom."""
from __future__ import annotations

import argparse
import json
import logging
import signal
import ssl
import sys
import time
from typing import Any

from pydicom.dataset import Dataset, FileMetaDataset
from pydicom.uid import ExplicitVRLittleEndian, ImplicitVRLittleEndian, generate_uid
from pynetdicom import AE, evt
from pynetdicom.sop_class import (
    SecondaryCaptureImageStorage,
    StudyRootQueryRetrieveInformationModelFind,
    Verification,
)

from dicom_config import tls_file, validate_config

METHODS = ("C_ECHO", "C_STORE", "C_FIND", "AE_REJECT", "ALL")
SESSION_PATH = "dicom"
DEADLINE_SECONDS = 30.0
TLS_SERVER_NAME = "protocol-target-lab.test"
CLIENT_AE_TITLE = "PLAB_SCU"


class Parser(argparse.ArgumentParser):
    def error(self, message: str) -> None:
        raise ValueError(message)


def suppress_library_logs() -> None:
    for name in ("pynetdicom", "pydicom"):
        logger = logging.getLogger(name)
        logger.handlers.clear()
        logger.addHandler(logging.NullHandler())
        logger.setLevel(logging.CRITICAL)
        logger.propagate = False


def remaining(deadline: float) -> float:
    left = deadline - time.monotonic()
    if left <= 0:
        raise TimeoutError("overall DICOM client deadline exceeded (30 seconds)")
    return min(5.0, left)


def make_client_tls_context() -> ssl.SSLContext:
    ctx = ssl.create_default_context(cafile=str(tls_file("lab.crt")))
    ctx.minimum_version = ssl.TLSVersion.TLSv1_2
    return ctx


def _build_scu_ae(contexts: list[Any], max_pdu: int) -> AE:
    ae = AE(ae_title=CLIENT_AE_TITLE)
    ae.acse_timeout = 5
    ae.dimse_timeout = 5
    ae.network_timeout = 10
    ae.connection_timeout = 5
    ae.maximum_pdu_size = max_pdu
    for sop_class in contexts:
        ae.add_requested_context(sop_class, [ExplicitVRLittleEndian, ImplicitVRLittleEndian])
    return ae


def _release_or_abort(assoc: Any) -> None:
    try:
        if assoc.is_established:
            assoc.release()
        elif assoc.is_alive():
            assoc.abort()
    except Exception:
        try:
            assoc.abort()
        except Exception:
            pass


def _associate_once(
    host: str,
    port: int,
    called_ae: str,
    contexts: list[Any],
    tls_enabled: bool,
    max_pdu: int,
) -> tuple[Any, dict[str, int] | None]:
    ae = _build_scu_ae(contexts, max_pdu)
    reject_info: dict[str, int] = {}

    def on_rejected(event: Any) -> None:
        prim = getattr(event.assoc.acceptor, "primitive", None)
        if prim is not None:
            reject_info["result"] = int(getattr(prim, "result", -1))
            reject_info["source"] = int(getattr(prim, "result_source", -1))
            reject_info["reason"] = int(getattr(prim, "diagnostic", -1))

    tls_args = (make_client_tls_context(), TLS_SERVER_NAME) if tls_enabled else None
    assoc = ae.associate(
        host,
        port,
        ae_title=called_ae,
        max_pdu=max_pdu,
        tls_args=tls_args,
        evt_handlers=[(evt.EVT_REJECTED, on_rejected)],
    )
    return assoc, (reject_info if reject_info else None)


def associate_with_retry(
    host: str,
    port: int,
    called_ae: str,
    contexts: list[Any],
    tls_enabled: bool,
    max_pdu: int,
    deadline: float,
) -> tuple[Any, dict[str, int] | None]:
    """Establish a DICOM association, retrying transient single-slot (2,3,2) teardown briefly."""
    # Workaround: pynetdicom tracks maximum_associations via live acceptor threads, so
    # immediately after assoc.release() on maximum_associations=1 the previous acceptor
    # thread may still be finishing teardown for a few milliseconds and emit A-ASSOCIATE-RJ
    # (result=2 transient, source=3 presentation, reason=2 local-limit-exceeded). Retry
    # only that exact transient code within a bounded 1.5s window; never retry permanent
    # rejections like (1,1,7) or TLS/network errors.
    retry_until = min(deadline, time.monotonic() + 1.5)
    delay = 0.03
    while True:
        remaining(deadline)
        assoc, reject_info = _associate_once(
            host, port, called_ae, contexts, tls_enabled, max_pdu
        )
        is_transient_limit = (
            assoc.is_rejected
            and reject_info is not None
            and reject_info.get("result") == 2
            and reject_info.get("source") == 3
            and reject_info.get("reason") == 2
        )
        if not is_transient_limit or time.monotonic() >= retry_until:
            return assoc, reject_info
        _release_or_abort(assoc)
        time.sleep(delay)
        delay = min(0.1, delay * 1.5)


def run_check(
    name: str,
    request_summary: dict[str, object],
    fn,
) -> dict[str, object]:
    started = time.monotonic()
    result: dict[str, object] = {
        "name": name,
        "passed": False,
        "request": request_summary,
        "response": {},
    }
    try:
        result["response"] = fn()
        result["passed"] = True
    except Exception as exc:
        result["error"] = str(exc)[:512]
    result["seconds"] = round(time.monotonic() - started, 6)
    return result


def build_synthetic_sc_dataset(payload_bytes: int = 256) -> Dataset:
    """Build a deterministic non-PHI Secondary Capture DICOM dataset."""
    file_meta = FileMetaDataset()
    file_meta.TransferSyntaxUID = ExplicitVRLittleEndian
    file_meta.MediaStorageSOPClassUID = SecondaryCaptureImageStorage
    sop_instance_uid = generate_uid(prefix="1.2.826.0.1.3680043.10.511.9.")
    file_meta.MediaStorageSOPInstanceUID = sop_instance_uid

    ds = Dataset()
    ds.file_meta = file_meta
    ds.SOPClassUID = SecondaryCaptureImageStorage
    ds.SOPInstanceUID = sop_instance_uid
    ds.StudyInstanceUID = "1.2.826.0.1.3680043.10.511.1.1001"
    ds.SeriesInstanceUID = "1.2.826.0.1.3680043.10.511.2.1001"
    ds.PatientID = "PLAB-SYN-VERIFY"
    ds.PatientName = "LAB^VERIFY^SCU"
    ds.Modality = "OT"
    ds.StudyDate = "20260115"
    ds.StudyTime = "100000"
    ds.SamplesPerPixel = 1
    ds.PhotometricInterpretation = "MONOCHROME2"
    ds.Rows = 16
    ds.Columns = 16
    ds.BitsAllocated = 8
    ds.BitsStored = 8
    ds.HighBit = 7
    ds.PixelRepresentation = 0
    # Ensure even length per DICOM OB/OW VR rules.
    even_len = payload_bytes + (payload_bytes % 2)
    ds.PixelData = bytes([0x5A]) * even_len
    return ds


def check_c_echo(
    host: str, port: int, config: dict[str, object], deadline: float
) -> dict[str, object]:
    ae_title = str(config["ae_title"])
    tls_enabled = bool(config["tls_enabled"])
    max_pdu = int(config["maximum_pdu_size"])  # type: ignore[arg-type]
    response_mode = str(config["response_mode"])
    expected_status = 0xC000 if response_mode == "echo_error" else 0x0000

    def _run() -> dict[str, object]:
        assoc, reject_info = associate_with_retry(
            host, port, ae_title, [Verification], tls_enabled, max_pdu, deadline
        )
        try:
            if not assoc.is_established:
                raise ValueError(
                    f"DICOM association to {ae_title} failed (rejected={assoc.is_rejected}, detail={reject_info})"
                )
            status = assoc.send_c_echo()
            if status is None or "Status" not in status:
                raise ValueError("C-ECHO returned no DIMSE status")
            code = int(status.Status)
            if code != expected_status:
                raise ValueError(
                    f"C-ECHO expected 0x{expected_status:04X} for response_mode={response_mode}, got 0x{code:04X}"
                )
            return {
                "called_ae": ae_title,
                "tls": tls_enabled,
                "verified_server_name": TLS_SERVER_NAME if tls_enabled else None,
                "status": f"0x{code:04X}",
                "response_mode": response_mode,
            }
        finally:
            _release_or_abort(assoc)

    return run_check(
        f"C_ECHO/{response_mode}",
        {
            "dimse": "C-ECHO",
            "host": host,
            "port": port,
            "called_ae": ae_title,
            "tls": tls_enabled,
            "expected_status": f"0x{expected_status:04X}",
        },
        _run,
    )


def check_c_store(
    host: str, port: int, config: dict[str, object], deadline: float
) -> list[dict[str, object]]:
    ae_title = str(config["ae_title"])
    tls_enabled = bool(config["tls_enabled"])
    max_pdu = int(config["maximum_pdu_size"])  # type: ignore[arg-type]
    max_dataset_bytes = int(config["max_dataset_bytes"])  # type: ignore[arg-type]
    response_mode = str(config["response_mode"])
    expected_valid_status = 0xA700 if response_mode == "store_out_of_resources" else 0x0000

    checks: list[dict[str, object]] = []

    def _run_valid() -> dict[str, object]:
        ds = build_synthetic_sc_dataset(payload_bytes=256)
        assoc, reject_info = associate_with_retry(
            host,
            port,
            ae_title,
            [SecondaryCaptureImageStorage],
            tls_enabled,
            max_pdu,
            deadline,
        )
        try:
            if not assoc.is_established:
                raise ValueError(
                    f"DICOM association for C-STORE failed (rejected={assoc.is_rejected}, detail={reject_info})"
                )
            status = assoc.send_c_store(ds)
            if status is None or "Status" not in status:
                raise ValueError("C-STORE returned no DIMSE status")
            code = int(status.Status)
            if code != expected_valid_status:
                raise ValueError(
                    f"C-STORE expected 0x{expected_valid_status:04X} for response_mode={response_mode}, got 0x{code:04X}"
                )
            return {
                "sop_class_uid": str(SecondaryCaptureImageStorage),
                "status": f"0x{code:04X}",
                "response_mode": response_mode,
                "tls": tls_enabled,
            }
        finally:
            _release_or_abort(assoc)

    checks.append(
        run_check(
            f"C_STORE/valid-{response_mode}",
            {
                "dimse": "C-STORE",
                "sop_class": "SecondaryCaptureImageStorage",
                "called_ae": ae_title,
                "tls": tls_enabled,
                "expected_status": f"0x{expected_valid_status:04X}",
            },
            _run_valid,
        )
    )

    oversize_payload = max_dataset_bytes + 2048

    def _run_oversize() -> dict[str, object]:
        ds = build_synthetic_sc_dataset(payload_bytes=oversize_payload)
        assoc, reject_info = associate_with_retry(
            host,
            port,
            ae_title,
            [SecondaryCaptureImageStorage],
            tls_enabled,
            max_pdu,
            deadline,
        )
        try:
            if not assoc.is_established:
                raise ValueError(
                    f"DICOM association for oversized C-STORE failed (rejected={assoc.is_rejected}, detail={reject_info})"
                )
            status = assoc.send_c_store(ds)
            if status is None or "Status" not in status:
                raise ValueError("oversized C-STORE returned no DIMSE status")
            code = int(status.Status)
            if code != 0xA700:
                raise ValueError(
                    f"oversized C-STORE (> {max_dataset_bytes} bytes) expected 0xA700, got 0x{code:04X}"
                )
            return {
                "status": f"0x{code:04X}",
                "payload_bytes": oversize_payload,
                "max_dataset_bytes": max_dataset_bytes,
                "rejected_oversize": True,
            }
        finally:
            _release_or_abort(assoc)

    checks.append(
        run_check(
            "C_STORE/oversize-rejected-0xA700",
            {
                "dimse": "C-STORE",
                "payload_bytes": oversize_payload,
                "max_dataset_bytes": max_dataset_bytes,
                "expected_status": "0xA700",
            },
            _run_oversize,
        )
    )

    return checks


def check_c_find(
    host: str, port: int, config: dict[str, object], deadline: float
) -> dict[str, object]:
    ae_title = str(config["ae_title"])
    tls_enabled = bool(config["tls_enabled"])
    max_pdu = int(config["maximum_pdu_size"])  # type: ignore[arg-type]

    def _run() -> dict[str, object]:
        assoc, reject_info = associate_with_retry(
            host,
            port,
            ae_title,
            [StudyRootQueryRetrieveInformationModelFind],
            tls_enabled,
            max_pdu,
            deadline,
        )
        try:
            if not assoc.is_established:
                raise ValueError(
                    f"DICOM association for C-FIND failed (rejected={assoc.is_rejected}, detail={reject_info})"
                )
            query_all = Dataset()
            query_all.QueryRetrieveLevel = "STUDY"
            query_all.PatientID = ""
            query_all.PatientName = ""
            query_all.StudyInstanceUID = ""
            query_all.ModalitiesInStudy = ""

            all_matches: list[dict[str, str]] = []
            final_status: int | None = None
            for status, identifier in assoc.send_c_find(
                query_all, StudyRootQueryRetrieveInformationModelFind
            ):
                if status is None or "Status" not in status:
                    raise ValueError("C-FIND returned empty status")
                code = int(status.Status)
                if code in (0xFF00, 0xFF01):
                    if identifier is None:
                        raise ValueError("C-FIND Pending response missing identifier")
                    all_matches.append(
                        {
                            "patient_id": str(getattr(identifier, "PatientID", "")),
                            "study_uid": str(getattr(identifier, "StudyInstanceUID", "")),
                            "modality": str(getattr(identifier, "ModalitiesInStudy", "")),
                        }
                    )
                else:
                    final_status = code

            if final_status != 0x0000:
                raise ValueError(f"C-FIND final status expected 0x0000, got {final_status!r}")
            patient_ids = {item["patient_id"] for item in all_matches}
            if not {"PLAB-SYN-001", "PLAB-SYN-002"}.issubset(patient_ids):
                raise ValueError(f"C-FIND missing synthetic fixture studies: {all_matches}")

            # Verify selective filter matching as well on the same association.
            query_one = Dataset()
            query_one.QueryRetrieveLevel = "STUDY"
            query_one.PatientID = "PLAB-SYN-001"
            query_one.StudyInstanceUID = ""
            filtered_ids: list[str] = []
            filtered_final: int | None = None
            for status, identifier in assoc.send_c_find(
                query_one, StudyRootQueryRetrieveInformationModelFind
            ):
                if status is None or "Status" not in status:
                    raise ValueError("C-FIND filtered query returned empty status")
                code = int(status.Status)
                if code in (0xFF00, 0xFF01) and identifier is not None:
                    filtered_ids.append(str(getattr(identifier, "PatientID", "")))
                else:
                    filtered_final = code
            if filtered_final != 0x0000 or filtered_ids != ["PLAB-SYN-001"]:
                raise ValueError(
                    f"C-FIND filtered query unexpected: status={filtered_final!r} ids={filtered_ids}"
                )

            return {
                "final_status": "0x0000",
                "total_matches": len(all_matches),
                "matched_patient_ids": sorted(patient_ids),
                "filtered_patient_ids": filtered_ids,
                "tls": tls_enabled,
            }
        finally:
            _release_or_abort(assoc)

    return run_check(
        "C_FIND/study-root-fixtures",
        {
            "dimse": "C-FIND",
            "model": "StudyRootQueryRetrieveInformationModelFind",
            "called_ae": ae_title,
            "tls": tls_enabled,
        },
        _run,
    )


def check_ae_reject(
    host: str, port: int, config: dict[str, object], deadline: float
) -> dict[str, object]:
    ae_title = str(config["ae_title"])
    tls_enabled = bool(config["tls_enabled"])
    max_pdu = int(config["maximum_pdu_size"])  # type: ignore[arg-type]
    wrong_ae = "PLAB_WRONG_AE" if ae_title != "PLAB_WRONG_AE" else "PLAB_OTHER_AE"

    def _run() -> dict[str, object]:
        assoc, reject_info = associate_with_retry(
            host, port, wrong_ae, [Verification], tls_enabled, max_pdu, deadline
        )
        try:
            if assoc.is_established:
                raise ValueError(
                    f"SCP accepted mismatched Called AE Title {wrong_ae!r} (expected {ae_title!r})"
                )
            if not assoc.is_rejected or reject_info is None:
                raise ValueError(
                    f"expected DICOM A-ASSOCIATE-RJ for wrong Called AE Title {wrong_ae!r}, got rejected={assoc.is_rejected}"
                )
            if (
                reject_info.get("result") != 1
                or reject_info.get("source") != 1
                or reject_info.get("reason") != 7
            ):
                raise ValueError(
                    f"expected A-ASSOCIATE-RJ (result=1, source=1, reason=7 Called-AE-title-not-recognized), got {reject_info}"
                )
            return {
                "attempted_called_ae": wrong_ae,
                "configured_ae": ae_title,
                "rejected": True,
                "a_associate_rj": reject_info,
                "tls": tls_enabled,
            }
        finally:
            _release_or_abort(assoc)

    return run_check(
        "AE_REJECT/mismatched-called-ae-rejected",
        {
            "dimse": "A-ASSOCIATE-RQ",
            "attempted_called_ae": wrong_ae,
            "configured_ae": ae_title,
            "tls": tls_enabled,
            "expected_rj": {"result": 1, "source": 1, "reason": 7},
        },
        _run,
    )


def main() -> int:
    suppress_library_logs()
    started = time.monotonic()
    deadline = started + DEADLINE_SECONDS
    report: dict[str, object] = {"passed": False, "checks": []}

    def _timeout(_signum: int, _frame: object) -> None:
        raise TimeoutError("overall DICOM client deadline exceeded (30 seconds)")

    signal.signal(signal.SIGALRM, _timeout)
    signal.alarm(int(DEADLINE_SECONDS))
    try:
        parser = Parser(description=__doc__)
        parser.add_argument("--host", required=True)
        parser.add_argument("--port", type=int, required=True)
        parser.add_argument("--method", choices=METHODS, default="ALL")
        parser.add_argument("--path", default=SESSION_PATH)
        parser.add_argument("--config-json", required=True)
        parser.add_argument("--health", action="store_true")
        args = parser.parse_args()
        config = validate_config(json.loads(args.config_json))
        if not (1 <= args.port <= 65535):
            raise ValueError("port must be between 1 and 65535")
        if args.path != SESSION_PATH:
            raise ValueError(f"path must be {SESSION_PATH!r}")

        checks: list[dict[str, object]] = []
        require_called_ae = bool(config["require_called_ae"])

        if args.health:
            checks.append(check_c_echo(args.host, args.port, config, deadline))
        else:
            method = args.method
            if method == "AE_REJECT" and not require_called_ae:
                raise ValueError("AE_REJECT case requires require_called_ae=true")

            if method in ("C_ECHO", "ALL"):
                checks.append(check_c_echo(args.host, args.port, config, deadline))
            if method in ("C_STORE", "ALL"):
                checks.extend(check_c_store(args.host, args.port, config, deadline))
            if method in ("C_FIND", "ALL"):
                checks.append(check_c_find(args.host, args.port, config, deadline))
            if method == "AE_REJECT" or (method == "ALL" and require_called_ae):
                checks.append(check_ae_reject(args.host, args.port, config, deadline))

        report["checks"] = checks
    except Exception as exc:
        report["error"] = str(exc)[:512]
    finally:
        signal.alarm(0)

    checks_list: list[Any] = report["checks"]  # type: ignore[assignment]
    passed_count = sum(1 for c in checks_list if c.get("passed"))
    report["summary"] = {
        "total": len(checks_list),
        "passed": passed_count,
        "failed": len(checks_list) - passed_count,
    }
    report["passed"] = (
        bool(checks_list) and passed_count == len(checks_list) and "error" not in report
    )
    report["seconds"] = round(time.monotonic() - started, 6)
    raw = json.dumps(report, separators=(",", ":"), allow_nan=False)
    if len(raw.encode("utf-8")) > 524288:
        report = {
            "passed": False,
            "checks": [],
            "summary": report["summary"],
            "seconds": report["seconds"],
            "error": "client report exceeds 512 KiB",
        }
        raw = json.dumps(report, separators=(",", ":"))
    print(raw, flush=True)
    return 0 if report["passed"] else 1


if __name__ == "__main__":
    sys.exit(main())
