#!/usr/bin/env python3
"""Bounded DICOM SCP worker backed by unmodified pynetdicom and pydicom."""
from __future__ import annotations

import argparse
import fnmatch
import hashlib
import importlib.metadata
import json
import logging
import signal
import ssl
import sys
import threading
import time
from typing import Any

from pydicom.dataset import Dataset
from pydicom.uid import (
    ExplicitVRBigEndian,
    ExplicitVRLittleEndian,
    ImplicitVRLittleEndian,
)
from pynetdicom import AE, evt
from pynetdicom.pdu import P_DATA_TF
from pynetdicom.sop_class import (
    ComputedRadiographyImageStorage,
    CTImageStorage,
    DigitalXRayImageStorageForPresentation,
    EncapsulatedPDFStorage,
    MRImageStorage,
    PatientRootQueryRetrieveInformationModelFind,
    RawDataStorage,
    SecondaryCaptureImageStorage,
    StudyRootQueryRetrieveInformationModelFind,
    UltrasoundImageStorage,
    Verification,
)

from dicom_config import tls_file, validate_config

PRINT_LOCK = threading.Lock()
BOUNDED_TEXT_LEN = 128

SUPPORTED_TRANSFER_SYNTAXES = [
    ImplicitVRLittleEndian,
    ExplicitVRLittleEndian,
    ExplicitVRBigEndian,
]

STORAGE_SOP_CLASSES = (
    SecondaryCaptureImageStorage,
    CTImageStorage,
    MRImageStorage,
    ComputedRadiographyImageStorage,
    UltrasoundImageStorage,
    DigitalXRayImageStorageForPresentation,
    EncapsulatedPDFStorage,
    RawDataStorage,
)

FIND_SOP_CLASSES = (
    PatientRootQueryRetrieveInformationModelFind,
    StudyRootQueryRetrieveInformationModelFind,
)

# Deterministic synthetic non-PHI study fixtures returned by C-FIND queries.
SYNTHETIC_STUDIES: tuple[dict[str, str], ...] = (
    {
        "PatientID": "PLAB-SYN-001",
        "PatientName": "LAB^SYNTHETIC^ONE",
        "StudyInstanceUID": "1.2.826.0.1.3680043.10.511.1.1001",
        "StudyDate": "20260115",
        "StudyTime": "093000",
        "AccessionNumber": "PLAB-ACC-001",
        "StudyID": "1001",
        "StudyDescription": "PLAB SYNTHETIC CT PHANTOM",
        "ModalitiesInStudy": "CT",
        "Modality": "CT",
    },
    {
        "PatientID": "PLAB-SYN-002",
        "PatientName": "LAB^SYNTHETIC^TWO",
        "StudyInstanceUID": "1.2.826.0.1.3680043.10.511.1.1002",
        "StudyDate": "20260116",
        "StudyTime": "141500",
        "AccessionNumber": "PLAB-ACC-002",
        "StudyID": "1002",
        "StudyDescription": "PLAB SYNTHETIC MR PHANTOM",
        "ModalitiesInStudy": "MR",
        "Modality": "MR",
    },
)


def emit(event: str, **fields: object) -> None:
    """Emit a single-line structured JSON event on stdout (never call from signal handler)."""
    line = json.dumps(
        {"time_ns": time.time_ns(), "event": event, **fields},
        separators=(",", ":"),
        ensure_ascii=False,
    )
    with PRINT_LOCK:
        print(line, flush=True)


def bounded(value: object, limit: int = BOUNDED_TEXT_LEN) -> str:
    text = str(value)
    return text.encode("utf-8", errors="replace")[:limit].decode("utf-8", errors="replace")


def peer_info(assoc: Any) -> list[object] | None:
    try:
        req = assoc.requestor
        addr = getattr(req, "address", None)
        port = getattr(req, "port", None)
        if addr is not None:
            return [bounded(addr, 64), int(port) if isinstance(port, int) else 0]
    except Exception:
        pass
    return None


def ae_title_str(value: object) -> str:
    if isinstance(value, bytes):
        return bounded(value.decode("ascii", errors="replace").strip(), 32)
    return bounded(str(value).strip(), 32)


def package_version(name: str, fallback: str) -> str:
    try:
        return importlib.metadata.version(name)
    except importlib.metadata.PackageNotFoundError:
        return fallback


def make_tls_context() -> ssl.SSLContext:
    context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    context.minimum_version = ssl.TLSVersion.TLSv1_2
    context.load_cert_chain(
        certfile=str(tls_file("lab.crt")),
        keyfile=str(tls_file("lab.key")),
    )
    return context


def suppress_library_logs() -> None:
    """Silence noisy pynetdicom/pydicom stderr logging; structured JSON goes to stdout."""
    for name in ("pynetdicom", "pydicom"):
        logger = logging.getLogger(name)
        logger.handlers.clear()
        logger.addHandler(logging.NullHandler())
        logger.setLevel(logging.CRITICAL)
        logger.propagate = False


def _dicom_match(pattern: str, candidate: str, *, case_insensitive: bool = False) -> bool:
    pat = pattern.strip()
    if not pat or pat == "*":
        return True
    if case_insensitive:
        return fnmatch.fnmatchcase(candidate.lower(), pat.lower())
    return fnmatch.fnmatchcase(candidate, pat)


def match_synthetic_studies(identifier: Dataset) -> list[Dataset]:
    """Match incoming C-FIND identifier against the deterministic synthetic fixture studies."""
    query_level = str(getattr(identifier, "QueryRetrieveLevel", "STUDY") or "STUDY").strip().upper()
    if query_level not in ("PATIENT", "STUDY", "SERIES", "IMAGE"):
        query_level = "STUDY"

    q_patient_id = str(getattr(identifier, "PatientID", "") or "").strip()
    q_patient_name = str(getattr(identifier, "PatientName", "") or "").strip()
    q_study_uid = str(getattr(identifier, "StudyInstanceUID", "") or "").strip()
    q_accession = str(getattr(identifier, "AccessionNumber", "") or "").strip()
    q_modality = str(
        getattr(identifier, "ModalitiesInStudy", "") or getattr(identifier, "Modality", "") or ""
    ).strip()

    matched: list[Dataset] = []
    for record in SYNTHETIC_STUDIES:
        if q_patient_id and not _dicom_match(q_patient_id, record["PatientID"]):
            continue
        if q_patient_name and not _dicom_match(
            q_patient_name, record["PatientName"], case_insensitive=True
        ):
            continue
        if q_study_uid and not _dicom_match(q_study_uid, record["StudyInstanceUID"]):
            continue
        if q_accession and not _dicom_match(q_accession, record["AccessionNumber"]):
            continue
        if q_modality and not _dicom_match(
            q_modality, record["ModalitiesInStudy"], case_insensitive=True
        ):
            continue

        ds = Dataset()
        ds.QueryRetrieveLevel = query_level
        ds.PatientID = record["PatientID"]
        ds.PatientName = record["PatientName"]
        if query_level != "PATIENT":
            ds.StudyInstanceUID = record["StudyInstanceUID"]
            ds.StudyDate = record["StudyDate"]
            ds.StudyTime = record["StudyTime"]
            ds.AccessionNumber = record["AccessionNumber"]
            ds.StudyID = record["StudyID"]
            ds.StudyDescription = record["StudyDescription"]
            ds.ModalitiesInStudy = record["ModalitiesInStudy"]
            ds.Modality = record["Modality"]
        matched.append(ds)
    return matched


def build_ae(config: dict[str, object]) -> tuple[AE, list[tuple[Any, Any]]]:
    ae_title = str(config["ae_title"])
    require_called_ae = bool(config["require_called_ae"])
    tls_enabled = bool(config["tls_enabled"])
    maximum_associations = int(config["maximum_associations"])  # type: ignore[arg-type]
    maximum_pdu_size = int(config["maximum_pdu_size"])  # type: ignore[arg-type]
    max_dataset_bytes = int(config["max_dataset_bytes"])  # type: ignore[arg-type]
    response_mode = str(config["response_mode"])

    ae = AE(ae_title=ae_title)
    ae.require_called_aet = require_called_ae
    ae.maximum_associations = maximum_associations
    ae.maximum_pdu_size = maximum_pdu_size
    ae.acse_timeout = 10
    ae.dimse_timeout = 10
    ae.network_timeout = 30

    ae.add_supported_context(Verification, SUPPORTED_TRANSFER_SYNTAXES)
    for sop_class in STORAGE_SOP_CLASSES:
        ae.add_supported_context(sop_class, SUPPORTED_TRANSFER_SYNTAXES)
    for sop_class in FIND_SOP_CLASSES:
        ae.add_supported_context(sop_class, SUPPORTED_TRANSFER_SYNTAXES)

    # Hard wire ceiling safely above max_dataset_bytes so moderately oversized datasets
    # (e.g. max_dataset_bytes + 2048) still reach handle_store and receive DICOM 0xA700,
    # while unbounded P-DATA-TF streams are aborted before exhausting container RAM.
    wire_pdata_limit = max_dataset_bytes + max(65536, maximum_pdu_size * 2)
    pdata_lock = threading.Lock()
    inflight_pdata_bytes: dict[int, int] = {}
    aborted_assocs: set[int] = set()

    def _reset_pdata(assoc: Any) -> None:
        with pdata_lock:
            inflight_pdata_bytes[id(assoc)] = 0

    def _clear_assoc_state(assoc: Any) -> None:
        assoc_id = id(assoc)
        with pdata_lock:
            inflight_pdata_bytes.pop(assoc_id, None)
            aborted_assocs.discard(assoc_id)

    def handle_pdu_recv(event: Any) -> None:
        pdu = getattr(event, "pdu", None)
        if not isinstance(pdu, P_DATA_TF):
            return
        assoc = event.assoc
        assoc_id = id(assoc)
        should_abort = False
        total = 0
        with pdata_lock:
            if assoc_id in aborted_assocs:
                return
            total = inflight_pdata_bytes.get(assoc_id, 0) + int(pdu.pdu_length)
            inflight_pdata_bytes[assoc_id] = total
            if total > wire_pdata_limit:
                aborted_assocs.add(assoc_id)
                should_abort = True
        if should_abort:
            emit(
                "pdata_limit_exceeded",
                peer=peer_info(assoc),
                calling_ae=ae_title_str(getattr(assoc.requestor, "ae_title", "")),
                bytes=total,
                wire_limit=wire_pdata_limit,
                max_dataset_bytes=max_dataset_bytes,
                action="abort",
            )
            try:
                assoc.abort(block=False)
            except Exception:
                pass

    def handle_dimse_recv(event: Any) -> None:
        _reset_pdata(event.assoc)

    def handle_accepted(event: Any) -> None:
        assoc = event.assoc
        _reset_pdata(assoc)
        req = assoc.requestor
        called = getattr(getattr(req, "primitive", None), "called_ae_title", ae_title)
        emit(
            "association_accepted",
            peer=peer_info(assoc),
            calling_ae=ae_title_str(getattr(req, "ae_title", "")),
            called_ae=ae_title_str(called),
            tls=tls_enabled,
        )

    def handle_rejected(event: Any) -> None:
        assoc = event.assoc
        _clear_assoc_state(assoc)
        req = assoc.requestor
        called = getattr(getattr(req, "primitive", None), "called_ae_title", "")
        emit(
            "association_rejected",
            peer=peer_info(assoc),
            calling_ae=ae_title_str(getattr(req, "ae_title", "")),
            called_ae=ae_title_str(called),
            tls=tls_enabled,
        )

    def handle_released(event: Any) -> None:
        assoc = event.assoc
        _clear_assoc_state(assoc)
        emit(
            "association_released",
            peer=peer_info(assoc),
            calling_ae=ae_title_str(getattr(assoc.requestor, "ae_title", "")),
        )

    def handle_aborted(event: Any) -> None:
        assoc = event.assoc
        _clear_assoc_state(assoc)
        emit(
            "association_aborted",
            peer=peer_info(assoc),
            calling_ae=ae_title_str(getattr(assoc.requestor, "ae_title", "")),
        )

    def handle_conn_close(event: Any) -> None:
        _clear_assoc_state(event.assoc)

    def handle_echo(event: Any) -> int:
        _reset_pdata(event.assoc)
        status = 0xC000 if response_mode == "echo_error" else 0x0000
        emit(
            "c_echo",
            peer=peer_info(event.assoc),
            calling_ae=ae_title_str(getattr(event.assoc.requestor, "ae_title", "")),
            status=f"0x{status:04X}",
            response_mode=response_mode,
        )
        return status

    def handle_store(event: Any) -> int:
        _reset_pdata(event.assoc)
        req = event.request
        sop_class_uid = bounded(getattr(req, "AffectedSOPClassUID", ""), 64)
        sop_instance_uid = bounded(getattr(req, "AffectedSOPInstanceUID", ""), 64)
        calling_ae = ae_title_str(getattr(event.assoc.requestor, "ae_title", ""))
        peer = peer_info(event.assoc)

        # Measure and hash raw encoded dataset bytes zero-copy BEFORE decoding so oversized
        # payloads are rejected immediately with 0xA700 without extra buffer copies or disk writes.
        raw_stream = getattr(req, "DataSet", None)
        if raw_stream is not None:
            with raw_stream.getbuffer() as view:
                dataset_bytes = view.nbytes
                digest = hashlib.sha256(view).hexdigest()
            try:
                raw_stream.truncate(0)
                raw_stream.seek(0)
            except Exception:
                pass
        else:
            dataset_bytes = 0
            digest = hashlib.sha256(b"").hexdigest()

        if dataset_bytes > max_dataset_bytes:
            emit(
                "c_store_rejected",
                peer=peer,
                calling_ae=calling_ae,
                sop_class_uid=sop_class_uid,
                sop_instance_uid=sop_instance_uid,
                bytes=dataset_bytes,
                limit=max_dataset_bytes,
                sha256=digest,
                status="0xA700",
                reason="max_dataset_bytes",
            )
            return 0xA700

        if response_mode == "store_out_of_resources":
            emit(
                "c_store_rejected",
                peer=peer,
                calling_ae=calling_ae,
                sop_class_uid=sop_class_uid,
                sop_instance_uid=sop_instance_uid,
                bytes=dataset_bytes,
                sha256=digest,
                status="0xA700",
                reason="response_mode",
            )
            return 0xA700

        emit(
            "c_store_accepted",
            peer=peer,
            calling_ae=calling_ae,
            sop_class_uid=sop_class_uid,
            sop_instance_uid=sop_instance_uid,
            bytes=dataset_bytes,
            sha256=digest,
            status="0x0000",
        )
        return 0x0000

    def handle_find(event: Any):
        _reset_pdata(event.assoc)
        identifier = event.identifier
        query_level = bounded(getattr(identifier, "QueryRetrieveLevel", "STUDY") or "STUDY", 32)
        matches = match_synthetic_studies(identifier)
        emit(
            "c_find",
            peer=peer_info(event.assoc),
            calling_ae=ae_title_str(getattr(event.assoc.requestor, "ae_title", "")),
            query_level=query_level,
            matches=len(matches),
        )
        for match_ds in matches:
            if event.is_cancelled:
                yield (0xFE00, None)
                return
            yield (0xFF00, match_ds)

    handlers: list[tuple[Any, Any]] = [
        (evt.EVT_PDU_RECV, handle_pdu_recv),
        (evt.EVT_DIMSE_RECV, handle_dimse_recv),
        (evt.EVT_ACCEPTED, handle_accepted),
        (evt.EVT_REJECTED, handle_rejected),
        (evt.EVT_RELEASED, handle_released),
        (evt.EVT_ABORTED, handle_aborted),
        (evt.EVT_CONN_CLOSE, handle_conn_close),
        (evt.EVT_C_ECHO, handle_echo),
        (evt.EVT_C_STORE, handle_store),
        (evt.EVT_C_FIND, handle_find),
    ]
    return ae, handlers


def serve(
    config: dict[str, object],
    *,
    bind_port: int | None = None,
    ready_callback=None,
    stop_event: threading.Event | None = None,
    install_signals: bool = True,
) -> None:
    suppress_library_logs()
    pynet_ver = package_version("pynetdicom", "3.0.4")
    pydicom_ver = package_version("pydicom", "3.0.2")
    tls_context = make_tls_context() if bool(config["tls_enabled"]) else None
    ae, handlers = build_ae(config)

    # Async-signal-safe stop flag: signal handler ONLY sets an integer, never acquires PRINT_LOCK.
    signal_state: dict[str, int | None] = {"num": None}

    def handle_signal(signum: int, _frame: object) -> None:
        signal_state["num"] = signum

    if install_signals:
        for sig in (signal.SIGTERM, signal.SIGINT):
            signal.signal(sig, handle_signal)

    listen_port = int(config["port"]) if bind_port is None else bind_port  # type: ignore[arg-type]
    server = ae.start_server(
        (str(config["bind_ip"]), listen_port),
        block=False,
        ssl_context=tls_context,
        evt_handlers=handlers,
    )
    assert server is not None

    # Suppress raw stderr tracebacks on malformed client sockets / TLS handshake failures.
    def _quiet_handle_error(_request: object, client_address: object) -> None:
        emit(
            "transport_error",
            peer=[bounded(client_address, 64)],
            tls=bool(config["tls_enabled"]),
        )

    server.handle_error = _quiet_handle_error  # type: ignore[method-assign]

    bound_port = int(server.server_address[1])
    emit(
        "dicom_scp_ready",
        implementation=f"pynetdicom {pynet_ver} + pydicom {pydicom_ver}",
        pynetdicom_version=pynet_ver,
        pydicom_version=pydicom_ver,
        bound_port=bound_port,
        config=config,
    )
    if ready_callback is not None:
        ready_callback(bound_port)

    try:
        while signal_state["num"] is None and not (stop_event is not None and stop_event.is_set()):
            time.sleep(0.05)
        if signal_state["num"] is not None:
            emit("shutdown_requested", signal=signal_state["num"])
    finally:
        # Stop accepting new associations first, then abort any remaining active associations.
        server.shutdown()
        for assoc in list(ae.active_associations):
            try:
                assoc.abort()
            except Exception:
                pass
        emit("dicom_scp_stopped", active=len(ae.active_associations))


def main() -> int:
    suppress_library_logs()
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--config-json", required=True, help="Validated DICOM SCP JSON configuration"
    )
    args = parser.parse_args()
    try:
        config = validate_config(json.loads(args.config_json))
        serve(config)
    except (ValueError, TypeError, OSError, ssl.SSLError) as exc:
        emit("configuration_error", error=bounded(exc, 512))
        return 2
    return 0


if __name__ == "__main__":
    sys.exit(main())
