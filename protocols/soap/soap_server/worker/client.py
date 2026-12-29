#!/usr/bin/env python3
"""Independent bounded SOAP 1.1/1.2 + WSDL + TLS verification client."""
from __future__ import annotations

import argparse
import http.client
import json
import signal
import socket
import ssl
import sys
import time
from xml.etree import ElementTree as ET

from soap_protocol import (
    LAB_NS,
    SOAP11_CONTENT_TYPE,
    SOAP11_NS,
    SOAP12_CONTENT_TYPE,
    SOAP12_NS,
    WSDL_NS,
    WSDL_SOAP_NS,
    local_name,
    parse_content_type,
    parse_xml_safe,
    tls_file,
    validate_config,
)

METHODS = ("WSDL", "SOAP11", "SOAP12", "FAULT", "TLS", "ALL")
SOCKET_TIMEOUT = 3.0
DEADLINE_SECONDS = 30.0
PREVIEW_CHARS = 512


class Parser(argparse.ArgumentParser):
    def error(self, message: str) -> None:
        raise ValueError(message)


def remaining(deadline: float) -> float:
    left = deadline - time.monotonic()
    if left <= 0:
        raise TimeoutError("overall SOAP client deadline exceeded (30 seconds)")
    return min(SOCKET_TIMEOUT, left)


def connect_socket(host: str, port: int, timeout: float, use_tls: bool) -> socket.socket:
    raw = socket.create_connection((host, port), timeout=timeout)
    if not use_tls:
        return raw
    try:
        ctx = ssl.create_default_context(cafile=str(tls_file("lab.crt")))
        ctx.minimum_version = ssl.TLSVersion.TLSv1_2
        return ctx.wrap_socket(raw, server_hostname="protocol-target-lab.test")
    except BaseException:
        raw.close()
        raise


def http_exchange(
    host: str,
    port: int,
    method: str,
    target: str,
    headers: dict[str, str],
    body: bytes,
    deadline: float,
    use_tls: bool = False,
) -> dict[str, object]:
    timeout = remaining(deadline)
    conn = http.client.HTTPConnection(host, port, timeout=timeout)
    tls_info: dict[str, object] | None = None
    try:
        conn.sock = connect_socket(host, port, timeout, use_tls)
        if isinstance(conn.sock, ssl.SSLSocket):
            cipher = conn.sock.cipher()
            tls_info = {
                "version": conn.sock.version(),
                "cipher": cipher[0] if cipher else None,
                "verified_server_name": "protocol-target-lab.test",
            }
        wire_headers = {"Connection": "close", "Accept-Encoding": "identity", **headers}
        if body:
            wire_headers["Content-Length"] = str(len(body))
        conn.request(method, target, body=body if body else None, headers=wire_headers)
        resp = conn.getresponse()
        raw_body = resp.read(262145)
        if len(raw_body) > 262144:
            raise ValueError("SOAP response exceeded 256 KiB client read budget")
        resp_headers = {k.lower(): v for k, v in resp.getheaders()}
        return {
            "status": resp.status,
            "content_type": resp_headers.get("content-type", ""),
            "body": raw_body,
            "body_preview": raw_body.decode("utf-8", errors="replace")[:PREVIEW_CHARS],
            "body_length": len(raw_body),
            "tls": tls_info,
        }
    finally:
        conn.close()


def soap_envelope(version: str, body_xml: str) -> tuple[dict[str, str], bytes]:
    if version == "1.2":
        raw = (
            '<?xml version="1.0" encoding="utf-8"?>'
            f'<env:Envelope xmlns:env="{SOAP12_NS}">'
            f"<env:Body>{body_xml}</env:Body>"
            "</env:Envelope>"
        ).encode("utf-8")
        return {"Content-Type": SOAP12_CONTENT_TYPE}, raw
    raw = (
        '<?xml version="1.0" encoding="utf-8"?>'
        f'<soap:Envelope xmlns:soap="{SOAP11_NS}">'
        f"<soap:Body>{body_xml}</soap:Body>"
        "</soap:Envelope>"
    ).encode("utf-8")
    return {"Content-Type": SOAP11_CONTENT_TYPE}, raw


def find_body_child(root: ET.Element, expected_ns: str) -> ET.Element:
    if root.tag != f"{{{expected_ns}}}Envelope":
        raise ValueError(f"unexpected Envelope tag: {root.tag}")
    body = root.find(f"{{{expected_ns}}}Body")
    if body is None or len(body) != 1:
        raise ValueError("SOAP Body missing or does not contain exactly one element")
    return body[0]


def child_text(elem: ET.Element, name: str) -> str:
    for child in elem:
        if local_name(child.tag) == name:
            return child.text or ""
    raise ValueError(f"missing expected XML element <{name}>")


def verify_fault_response(resp: dict[str, object], expected_version: str, expected_sub: str | None = None) -> dict[str, object]:
    media, _ = parse_content_type(str(resp["content_type"]))
    raw = resp["body"]
    assert isinstance(raw, bytes)
    root = parse_xml_safe(raw, 262144)
    if expected_version == "1.2":
        if media != "application/soap+xml":
            raise ValueError(f"expected application/soap+xml for SOAP 1.2 Fault, got {media}")
        if resp["status"] not in (400, 500):
            raise ValueError(f"expected HTTP 400/500 for SOAP 1.2 Fault, got {resp['status']}")
        fault = find_body_child(root, SOAP12_NS)
        if fault.tag != f"{{{SOAP12_NS}}}Fault":
            raise ValueError(f"expected SOAP 1.2 Fault element, got {fault.tag}")
        code_el = fault.find(f"{{{SOAP12_NS}}}Code/{{{SOAP12_NS}}}Value")
        reason_el = fault.find(f"{{{SOAP12_NS}}}Reason/{{{SOAP12_NS}}}Text")
        if code_el is None or not (code_el.text or "").strip():
            raise ValueError("SOAP 1.2 Fault missing Code/Value")
        if reason_el is None or not (reason_el.text or "").strip():
            raise ValueError("SOAP 1.2 Fault missing Reason/Text")
        if expected_sub and expected_sub not in (code_el.text or ""):
            raise ValueError(f"expected fault code containing {expected_sub}, got {code_el.text}")
        return {"fault_code": code_el.text, "fault_reason": reason_el.text}

    if media != "text/xml":
        raise ValueError(f"expected text/xml for SOAP 1.1 Fault, got {media}")
    if resp["status"] != 500:
        raise ValueError(f"expected HTTP 500 for SOAP 1.1 Fault, got {resp['status']}")
    fault = find_body_child(root, SOAP11_NS)
    if fault.tag != f"{{{SOAP11_NS}}}Fault":
        raise ValueError(f"expected SOAP 1.1 Fault element, got {fault.tag}")
    code_text = child_text(fault, "faultcode")
    reason_text = child_text(fault, "faultstring")
    if expected_sub and expected_sub not in code_text:
        raise ValueError(f"expected faultcode containing {expected_sub}, got {code_text}")
    return {"fault_code": code_text, "fault_reason": reason_text}


def verify_non_normal_mode(resp: dict[str, object], mode: str, expected_version: str) -> dict[str, object]:
    if mode == "http_error":
        if resp["status"] != 503:
            raise ValueError(f"response_mode=http_error expected HTTP 503, got {resp['status']}")
        return {"mode": mode, "status": resp["status"]}
    if mode == "malformed_xml":
        if resp["status"] != 200:
            raise ValueError(f"response_mode=malformed_xml expected HTTP 200, got {resp['status']}")
        raw = resp["body"]
        assert isinstance(raw, bytes)
        try:
            parse_xml_safe(raw, 262144)
        except ValueError:
            return {"mode": mode, "status": 200, "xml_parse_failed_as_expected": True}
        raise ValueError("response_mode=malformed_xml returned valid XML unexpectedly")
    if mode == "soap_fault":
        info = verify_fault_response(resp, expected_version)
        return {"mode": mode, "status": resp["status"], **info}
    raise ValueError(f"unexpected non-normal mode: {mode}")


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


def check_wsdl(host: str, port: int, config: dict[str, object], deadline: float, use_tls: bool = False) -> dict[str, object]:
    service_path = str(config["service_path"])
    target = f"{service_path}?wsdl"
    scheme = "https" if use_tls else "http"

    def _run() -> dict[str, object]:
        resp = http_exchange(host, port, "GET", target, {}, b"", deadline, use_tls=use_tls)
        if resp["status"] != 200:
            raise ValueError(f"WSDL GET returned HTTP {resp['status']}")
        media, _ = parse_content_type(str(resp["content_type"]))
        if media != "text/xml":
            raise ValueError(f"WSDL expected text/xml, got {media}")
        raw = resp["body"]
        assert isinstance(raw, bytes)
        root = parse_xml_safe(raw, 262144)
        if root.tag != f"{{{WSDL_NS}}}definitions":
            raise ValueError(f"unexpected WSDL root tag: {root.tag}")
        ops = {
            op.attrib.get("name", "")
            for op in root.findall(f".//{{{WSDL_NS}}}portType/{{{WSDL_NS}}}operation")
        }
        if not {"Ping", "Echo", "Add"}.issubset(ops):
            raise ValueError(f"WSDL missing expected operations; found {sorted(ops)}")
        addr = root.find(f".//{{{WSDL_SOAP_NS}}}address")
        location = addr.attrib.get("location", "") if addr is not None else ""
        if not location.startswith(f"{scheme}://") or not location.endswith(service_path):
            raise ValueError(f"WSDL soap:address location mismatch: {location}")
        out: dict[str, object] = {
            "status": resp["status"],
            "content_type": resp["content_type"],
            "operations": sorted(ops),
            "endpoint_location": location,
            "bytes": resp["body_length"],
        }
        if resp["tls"]:
            out["tls"] = resp["tls"]
        return out

    return run_check(
        "TLS/wsdl" if use_tls else "WSDL/definitions",
        {"method": "GET", "scheme": scheme, "path": target, "port": port},
        _run,
    )


def check_soap_ops(
    host: str,
    port: int,
    config: dict[str, object],
    version: str,
    deadline: float,
    use_tls: bool = False,
    ping_only: bool = False,
) -> list[dict[str, object]]:
    service_path = str(config["service_path"])
    mode = str(config["response_mode"])
    env_ns = SOAP12_NS if version == "1.2" else SOAP11_NS
    expected_media = "application/soap+xml" if version == "1.2" else "text/xml"
    prefix = f"TLS/soap{version.replace('.', '')}" if use_tls else f"SOAP{version.replace('.', '')}"
    scheme = "https" if use_tls else "http"

    def post_op(op_name: str, inner: str) -> dict[str, object]:
        headers, raw = soap_envelope(version, inner)
        if version == "1.1":
            headers["SOAPAction"] = f'"{LAB_NS}#{op_name}"'
        else:
            headers["Content-Type"] = f'{SOAP12_CONTENT_TYPE}; action="{LAB_NS}#{op_name}"'
        return http_exchange(host, port, "POST", service_path, headers, raw, deadline, use_tls=use_tls)

    checks: list[dict[str, object]] = []

    def _ping() -> dict[str, object]:
        nonce = f"plab-{version}-ping"
        resp = post_op("Ping", f'<lab:Ping xmlns:lab="{LAB_NS}"><lab:nonce>{nonce}</lab:nonce></lab:Ping>')
        if mode != "normal":
            out = verify_non_normal_mode(resp, mode, version)
            if resp["tls"]:
                out["tls"] = resp["tls"]
            return out
        if resp["status"] != 200:
            raise ValueError(f"SOAP {version} Ping returned HTTP {resp['status']}")
        media, _ = parse_content_type(str(resp["content_type"]))
        if media != expected_media:
            raise ValueError(f"SOAP {version} Ping expected {expected_media}, got {media}")
        raw = resp["body"]
        assert isinstance(raw, bytes)
        child = find_body_child(parse_xml_safe(raw, 262144), env_ns)
        if local_name(child.tag) != "PingResponse":
            raise ValueError(f"unexpected response element: {child.tag}")
        if child_text(child, "status") != "pong":
            raise ValueError("Ping status was not pong")
        if child_text(child, "soapVersion") != version:
            raise ValueError("Ping soapVersion mismatch")
        if child_text(child, "nonce") != nonce:
            raise ValueError("Ping nonce mismatch")
        out: dict[str, object] = {
            "status": 200,
            "soap_version": version,
            "ping_status": "pong",
            "nonce": nonce,
            "server_time": child_text(child, "serverTime"),
        }
        if resp["tls"]:
            out["tls"] = resp["tls"]
        return out

    checks.append(
        run_check(
            f"{prefix}/Ping",
            {"method": "POST", "scheme": scheme, "path": service_path, "soap_version": version, "operation": "Ping"},
            _ping,
        )
    )
    if use_tls or ping_only:
        return checks

    def _echo() -> dict[str, object]:
        payload = f"soap-{version}-hello-lab"
        resp = post_op("Echo", f'<lab:Echo xmlns:lab="{LAB_NS}"><lab:message>{payload}</lab:message></lab:Echo>')
        if mode != "normal":
            return verify_non_normal_mode(resp, mode, version)
        if resp["status"] != 200:
            raise ValueError(f"SOAP {version} Echo returned HTTP {resp['status']}")
        raw = resp["body"]
        assert isinstance(raw, bytes)
        child = find_body_child(parse_xml_safe(raw, 262144), env_ns)
        if local_name(child.tag) != "EchoResponse":
            raise ValueError(f"unexpected response element: {child.tag}")
        echoed = child_text(child, "message")
        length = int(child_text(child, "length"))
        if echoed != payload or length != len(payload):
            raise ValueError("Echo response mismatch")
        return {"status": 200, "soap_version": version, "message": echoed, "length": length}

    def _add() -> dict[str, object]:
        resp = post_op("Add", f'<lab:Add xmlns:lab="{LAB_NS}"><lab:a>17</lab:a><lab:b>25</lab:b></lab:Add>')
        if mode != "normal":
            return verify_non_normal_mode(resp, mode, version)
        if resp["status"] != 200:
            raise ValueError(f"SOAP {version} Add returned HTTP {resp['status']}")
        raw = resp["body"]
        assert isinstance(raw, bytes)
        child = find_body_child(parse_xml_safe(raw, 262144), env_ns)
        if local_name(child.tag) != "AddResponse":
            raise ValueError(f"unexpected response element: {child.tag}")
        total = int(child_text(child, "sum"))
        if total != 42:
            raise ValueError(f"Add expected 42, got {total}")
        return {"status": 200, "soap_version": version, "sum": total}

    checks.append(
        run_check(
            f"{prefix}/Echo",
            {"method": "POST", "scheme": scheme, "path": service_path, "soap_version": version, "operation": "Echo"},
            _echo,
        )
    )
    checks.append(
        run_check(
            f"{prefix}/Add",
            {"method": "POST", "scheme": scheme, "path": service_path, "soap_version": version, "operation": "Add"},
            _add,
        )
    )
    return checks


def check_faults(host: str, port: int, config: dict[str, object], deadline: float) -> list[dict[str, object]]:
    service_path = str(config["service_path"])
    configured_version = str(config["soap_version"])
    mode = str(config["response_mode"])
    active_version = "1.2" if configured_version == "1.2" else "1.1"
    checks: list[dict[str, object]] = []

    def _unknown_op() -> dict[str, object]:
        headers, raw = soap_envelope(active_version, f'<lab:NoSuchOp xmlns:lab="{LAB_NS}"/>')
        resp = http_exchange(host, port, "POST", service_path, headers, raw, deadline)
        if mode != "normal":
            return verify_non_normal_mode(resp, mode, active_version)
        expected_code = "Sender" if active_version == "1.2" else "Client"
        return {"status": resp["status"], **verify_fault_response(resp, active_version, expected_code)}

    def _malformed_xml() -> dict[str, object]:
        ct = SOAP12_CONTENT_TYPE if active_version == "1.2" else SOAP11_CONTENT_TYPE
        resp = http_exchange(
            host,
            port,
            "POST",
            service_path,
            {"Content-Type": ct},
            b"<soap:Envelope><broken",
            deadline,
        )
        if mode != "normal":
            return verify_non_normal_mode(resp, mode, active_version)
        expected_code = "Sender" if active_version == "1.2" else "Client"
        return {"status": resp["status"], **verify_fault_response(resp, active_version, expected_code)}

    def _xxe_reject() -> dict[str, object]:
        ct = SOAP12_CONTENT_TYPE if active_version == "1.2" else SOAP11_CONTENT_TYPE
        ns = SOAP12_NS if active_version == "1.2" else SOAP11_NS
        payload = (
            '<?xml version="1.0" encoding="utf-8"?>'
            '<!DOCTYPE foo [<!ENTITY xxe "secret">]>'
            f'<env:Envelope xmlns:env="{ns}"><env:Body>'
            f'<lab:Echo xmlns:lab="{LAB_NS}"><lab:message>&xxe;</lab:message></lab:Echo>'
            "</env:Body></env:Envelope>"
        ).encode("utf-8")
        resp = http_exchange(host, port, "POST", service_path, {"Content-Type": ct}, payload, deadline)
        if mode != "normal":
            return verify_non_normal_mode(resp, mode, active_version)
        expected_code = "Sender" if active_version == "1.2" else "Client"
        info = verify_fault_response(resp, active_version, expected_code)
        if b"secret" in (resp["body"] if isinstance(resp["body"], bytes) else b""):
            raise ValueError("XXE entity was expanded unexpectedly")
        return {"status": resp["status"], "xxe_rejected": True, **info}

    checks.append(
        run_check(
            "FAULT/unknown-operation",
            {"method": "POST", "path": service_path, "case": "unknown-operation"},
            _unknown_op,
        )
    )
    checks.append(
        run_check(
            "FAULT/malformed-xml",
            {"method": "POST", "path": service_path, "case": "malformed-xml"},
            _malformed_xml,
        )
    )
    checks.append(
        run_check(
            "FAULT/xxe-rejected",
            {"method": "POST", "path": service_path, "case": "xxe-rejected"},
            _xxe_reject,
        )
    )

    if configured_version in ("1.1", "1.2"):
        other_version = "1.2" if configured_version == "1.1" else "1.1"

        def _version_mismatch() -> dict[str, object]:
            headers, raw = soap_envelope(other_version, f'<lab:Ping xmlns:lab="{LAB_NS}"/>')
            resp = http_exchange(host, port, "POST", service_path, headers, raw, deadline)
            if mode != "normal":
                return verify_non_normal_mode(resp, mode, configured_version)
            return {
                "status": resp["status"],
                **verify_fault_response(resp, configured_version, "VersionMismatch"),
            }

        checks.append(
            run_check(
                "FAULT/version-mismatch",
                {
                    "method": "POST",
                    "path": service_path,
                    "sent_version": other_version,
                    "configured_version": configured_version,
                },
                _version_mismatch,
            )
        )

    return checks


def main() -> int:
    started = time.monotonic()
    deadline = started + DEADLINE_SECONDS
    report: dict[str, object] = {"passed": False, "checks": []}

    def _timeout(_signum: int, _frame: object) -> None:
        raise TimeoutError("overall SOAP client deadline exceeded (30 seconds)")

    signal.signal(signal.SIGALRM, _timeout)
    signal.alarm(int(DEADLINE_SECONDS))
    try:
        parser = Parser(description=__doc__)
        parser.add_argument("--host", required=True)
        parser.add_argument("--port", type=int, required=True)
        parser.add_argument("--method", choices=METHODS, default="ALL")
        parser.add_argument("--path", default="/soap")
        parser.add_argument("--config-json", required=True)
        parser.add_argument("--health", action="store_true")
        args = parser.parse_args()
        config = validate_config(json.loads(args.config_json))
        if not (1 <= args.port <= 65535):
            raise ValueError("port must be between 1 and 65535")
        if args.path != config["service_path"]:
            raise ValueError(f"path must match applied service_path {config['service_path']}")

        checks: list[dict[str, object]] = []
        soap_version = str(config["soap_version"])
        tls_enabled = bool(config["tls_enabled"])
        tls_port = int(config["tls_port"])  # type: ignore[arg-type]

        if args.health:
            checks.append(check_wsdl(args.host, args.port, config, deadline, use_tls=False))
            active = "1.2" if soap_version == "1.2" else "1.1"
            checks.extend(
                check_soap_ops(
                    args.host,
                    args.port,
                    config,
                    active,
                    deadline,
                    use_tls=False,
                    ping_only=True,
                )
            )
            if tls_enabled:
                checks.append(check_wsdl(args.host, tls_port, config, deadline, use_tls=True))
                checks.extend(
                    check_soap_ops(
                        args.host,
                        tls_port,
                        config,
                        active,
                        deadline,
                        use_tls=True,
                        ping_only=True,
                    )
                )
        else:
            method = args.method
            if method == "SOAP11" and soap_version == "1.2":
                raise ValueError("SOAP11 case is unavailable when soap_version=1.2")
            if method == "SOAP12" and soap_version == "1.1":
                raise ValueError("SOAP12 case is unavailable when soap_version=1.1")
            if method == "TLS" and not tls_enabled:
                raise ValueError("TLS case requires tls_enabled=true")

            if method in ("WSDL", "ALL"):
                checks.append(check_wsdl(args.host, args.port, config, deadline, use_tls=False))
            if method == "SOAP11" or (method == "ALL" and soap_version in ("1.1", "both")):
                checks.extend(check_soap_ops(args.host, args.port, config, "1.1", deadline, use_tls=False))
            if method == "SOAP12" or (method == "ALL" and soap_version in ("1.2", "both")):
                checks.extend(check_soap_ops(args.host, args.port, config, "1.2", deadline, use_tls=False))
            if method in ("FAULT", "ALL"):
                checks.extend(check_faults(args.host, args.port, config, deadline))
            if method == "TLS" or (method == "ALL" and tls_enabled):
                active = "1.2" if soap_version == "1.2" else "1.1"
                checks.append(check_wsdl(args.host, tls_port, config, deadline, use_tls=True))
                checks.extend(check_soap_ops(args.host, tls_port, config, active, deadline, use_tls=True))

        report["checks"] = checks
    except Exception as exc:
        report["error"] = str(exc)[:512]
    finally:
        signal.alarm(0)

    checks_list = report["checks"]
    assert isinstance(checks_list, list)
    passed_count = sum(1 for c in checks_list if c.get("passed"))
    report["summary"] = {
        "total": len(checks_list),
        "passed": passed_count,
        "failed": len(checks_list) - passed_count,
    }
    report["passed"] = bool(checks_list) and passed_count == len(checks_list) and "error" not in report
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
