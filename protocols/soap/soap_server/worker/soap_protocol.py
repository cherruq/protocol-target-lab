"""Pure Python standard-library SOAP 1.1 / 1.2 and WSDL 1.1 engine."""
from __future__ import annotations

from dataclasses import dataclass
from datetime import datetime, timezone
import ipaddress
from pathlib import Path
import re
from xml.etree import ElementTree as ET
from xml.parsers import expat
from xml.sax.saxutils import escape as xml_escape

SOAP11_NS = "http://schemas.xmlsoap.org/soap/envelope/"
SOAP12_NS = "http://www.w3.org/2003/05/soap-envelope"
LAB_NS = "http://protocol-target-lab.test/soap/v1"
WSDL_NS = "http://schemas.xmlsoap.org/wsdl/"
WSDL_SOAP_NS = "http://schemas.xmlsoap.org/wsdl/soap/"
XSD_NS = "http://www.w3.org/2001/XMLSchema"
XML_NS = "http://www.w3.org/XML/1998/namespace"

SOAP11_CONTENT_TYPE = "text/xml; charset=utf-8"
SOAP12_CONTENT_TYPE = "application/soap+xml; charset=utf-8"

SERVER_VERSION = "0.1.0"
MAX_XML_ELEMENTS = 1024
MAX_XML_DEPTH = 32
MAX_ECHO_CHARS = 4096
MAX_NONCE_CHARS = 128
INT64_MIN = -(1 << 63)
INT64_MAX = (1 << 63) - 1

VALID_SOAP_VERSIONS = ("1.1", "1.2", "both")
VALID_RESPONSE_MODES = ("normal", "soap_fault", "http_error", "malformed_xml")
SERVICE_PATH_RE = re.compile(r"^/(?:[A-Za-z0-9._-]+(?:/[A-Za-z0-9._-]+)*)?$")
_XML10_ILLEGAL_RE = re.compile(r"[\x00-\x08\x0b\x0c\x0e-\x1f]")
_IPV4_HOST_RE = re.compile(r"^(\d{1,3}(?:\.\d{1,3}){3})(?::(\d{1,5}))?$")
_IPV6_HOST_RE = re.compile(r"^\[([0-9A-Fa-f:.]+)\](?::(\d{1,5}))?$")
_REGNAME_HOST_RE = re.compile(
    r"^([A-Za-z0-9](?:[A-Za-z0-9-]{0,61}[A-Za-z0-9])?"
    r"(?:\.[A-Za-z0-9](?:[A-Za-z0-9-]{0,61}[A-Za-z0-9])?)*\.?)(?::(\d{1,5}))?$"
)

CONFIG_FIELDS = frozenset({
    "bind_ip",
    "port",
    "tls_enabled",
    "tls_port",
    "service_path",
    "soap_version",
    "response_mode",
    "max_connections",
    "max_body_bytes",
})


class XmlSecurityError(ValueError):
    """Raised when XML contains forbidden DOCTYPE/ENTITY or exceeds safety bounds."""


class XmlMalformedError(ValueError):
    """Raised when XML cannot be parsed safely."""


@dataclass(frozen=True)
class SoapHttpResponse:
    status: int
    content_type: str
    body: bytes
    soap_version: str | None = None
    operation: str | None = None
    fault_code: str | None = None


def _xml_escape_safe(text: str, entities: dict[str, str] | None = None) -> str:
    """Strip XML 1.0 illegal control characters before XML escaping."""
    cleaned = _XML10_ILLEGAL_RE.sub("", text)
    return xml_escape(cleaned, entities or {})


def validate_host_header(host_header: str | None) -> str | None:
    """Validate an HTTP Host header against RFC 9110 host[:port] authority syntax."""
    if not host_header:
        return None
    stripped = host_header.strip()
    if not stripped or len(stripped) > 255 or not stripped.isascii():
        return None
    if any(ord(ch) <= 0x20 or ord(ch) == 0x7F for ch in stripped):
        return None

    def _valid_port(port_str: str | None) -> bool:
        if port_str is None:
            return True
        if len(port_str) > 1 and port_str.startswith("0"):
            return False
        port = int(port_str)
        return 1 <= port <= 65535

    match = _IPV4_HOST_RE.fullmatch(stripped)
    if match:
        host, port_str = match.group(1), match.group(2)
        try:
            ipaddress.IPv4Address(host)
        except ValueError:
            return None
        return stripped if _valid_port(port_str) else None

    match = _IPV6_HOST_RE.fullmatch(stripped)
    if match:
        host, port_str = match.group(1), match.group(2)
        try:
            ipaddress.IPv6Address(host)
        except ValueError:
            return None
        return stripped if _valid_port(port_str) else None

    match = _REGNAME_HOST_RE.fullmatch(stripped)
    if match:
        host, port_str = match.group(1), match.group(2)
        if len(host.rstrip(".")) > 253:
            return None
        return stripped if _valid_port(port_str) else None

    return None


def tls_file(name: str) -> Path:
    beside = Path(__file__).resolve().parent / "tls" / name
    return beside if beside.exists() else Path(__file__).resolve().parents[4] / "shared" / "tls" / name


def validate_service_path(path: object) -> str:
    if not isinstance(path, str) or not (1 <= len(path) <= 128):
        raise ValueError("service_path must be a string of 1..128 characters")
    if not SERVICE_PATH_RE.fullmatch(path):
        raise ValueError("service_path must start with '/' and contain safe ASCII segments")
    parts = [part for part in path.split("/") if part]
    if any(part in (".", "..") for part in parts):
        raise ValueError("service_path must not contain dot segments")
    return path


def validate_config(raw: object) -> dict[str, object]:
    if not isinstance(raw, dict):
        raise ValueError("configuration must be a JSON object")
    keys = set(raw.keys())
    if keys != CONFIG_FIELDS:
        missing = sorted(CONFIG_FIELDS - keys)
        extra = sorted(keys - CONFIG_FIELDS)
        raise ValueError(f"configuration fields mismatch: missing={missing}, extra={extra}")

    bind_ip = raw["bind_ip"]
    if not isinstance(bind_ip, str):
        raise ValueError("bind_ip must be a string")
    try:
        ip = ipaddress.IPv4Address(bind_ip)
    except ValueError as exc:
        raise ValueError("bind_ip must be a valid IPv4 address") from exc
    if ip.is_multicast or bind_ip == "255.255.255.255":
        raise ValueError("bind_ip must be a unicast IPv4 address or 0.0.0.0")

    port = raw["port"]
    if type(port) is not int or not (1 <= port <= 65535):
        raise ValueError("port must be an integer between 1 and 65535")

    tls_enabled = raw["tls_enabled"]
    if type(tls_enabled) is not bool:
        raise ValueError("tls_enabled must be a boolean")

    tls_port = raw["tls_port"]
    if type(tls_port) is not int or not (1 <= tls_port <= 65535):
        raise ValueError("tls_port must be an integer between 1 and 65535")
    if tls_enabled and tls_port == port:
        raise ValueError("tls_port must differ from port when tls_enabled is true")

    service_path = validate_service_path(raw["service_path"])

    soap_version = raw["soap_version"]
    if soap_version not in VALID_SOAP_VERSIONS:
        raise ValueError(f"soap_version must be one of {VALID_SOAP_VERSIONS}")

    response_mode = raw["response_mode"]
    if response_mode not in VALID_RESPONSE_MODES:
        raise ValueError(f"response_mode must be one of {VALID_RESPONSE_MODES}")

    max_connections = raw["max_connections"]
    if type(max_connections) is not int or not (1 <= max_connections <= 128):
        raise ValueError("max_connections must be an integer between 1 and 128")

    max_body_bytes = raw["max_body_bytes"]
    if type(max_body_bytes) is not int or not (1024 <= max_body_bytes <= 1048576):
        raise ValueError("max_body_bytes must be an integer between 1024 and 1048576")

    return {
        "bind_ip": str(ip),
        "port": port,
        "tls_enabled": tls_enabled,
        "tls_port": tls_port,
        "service_path": service_path,
        "soap_version": soap_version,
        "response_mode": response_mode,
        "max_connections": max_connections,
        "max_body_bytes": max_body_bytes,
    }


def parse_xml_safe(raw_body: bytes, max_body_bytes: int) -> ET.Element:
    """Parse XML with expat rejecting DOCTYPE, ENTITY, and resource exhaustion."""
    if not raw_body:
        raise XmlMalformedError("Empty XML body")
    if len(raw_body) > max_body_bytes:
        raise XmlMalformedError(f"XML body exceeds {max_body_bytes} bytes")
    try:
        raw_body.decode("utf-8")
    except UnicodeDecodeError as exc:
        raise XmlMalformedError("XML body must be valid UTF-8") from exc

    parser = expat.ParserCreate(namespace_separator="}")
    element_count = 0
    depth = 0

    def forbid_doctype(*_args: object) -> None:
        raise XmlSecurityError("XML DOCTYPE declarations are forbidden (XXE protection)")

    def forbid_entity(*_args: object) -> None:
        raise XmlSecurityError("XML ENTITY declarations are forbidden (XXE protection)")

    def forbid_notation(*_args: object) -> None:
        raise XmlSecurityError("XML NOTATION declarations are forbidden (XXE protection)")

    def forbid_external(*_args: object) -> int:
        raise XmlSecurityError("XML external entity references are forbidden (XXE protection)")

    def start_element(_name: str, _attrs: dict[str, str]) -> None:
        nonlocal element_count, depth
        element_count += 1
        depth += 1
        if element_count > MAX_XML_ELEMENTS:
            raise XmlSecurityError(f"XML exceeds maximum element count ({MAX_XML_ELEMENTS})")
        if depth > MAX_XML_DEPTH:
            raise XmlSecurityError(f"XML exceeds maximum nesting depth ({MAX_XML_DEPTH})")

    def end_element(_name: str) -> None:
        nonlocal depth
        depth -= 1

    parser.StartDoctypeDeclHandler = forbid_doctype
    parser.EntityDeclHandler = forbid_entity
    parser.UnparsedEntityDeclHandler = forbid_entity
    parser.NotationDeclHandler = forbid_notation
    parser.ExternalEntityRefHandler = forbid_external
    parser.StartElementHandler = start_element
    parser.EndElementHandler = end_element

    try:
        parser.Parse(raw_body, True)
    except XmlSecurityError:
        raise
    except expat.ExpatError as exc:
        raise XmlMalformedError(f"Malformed XML: {exc}") from exc

    try:
        return ET.fromstring(raw_body)
    except ET.ParseError as exc:
        raise XmlMalformedError(f"Malformed XML: {exc}") from exc


def parse_content_type(header_value: str | None) -> tuple[str, dict[str, str]]:
    if not header_value:
        return "", {}
    parts = [part.strip() for part in header_value.split(";") if part.strip()]
    media = parts[0].lower() if parts else ""
    params: dict[str, str] = {}
    for item in parts[1:]:
        if "=" in item:
            k, v = item.split("=", 1)
            params[k.strip().lower()] = v.strip().strip('"')
    return media, params


def local_name(tag: str) -> str:
    if "}" in tag:
        return tag.split("}", 1)[1]
    return tag


def namespace_of(tag: str) -> str:
    if tag.startswith("{") and "}" in tag:
        return tag[1:].split("}", 1)[0]
    return ""


def build_envelope(version: str, inner_xml: str) -> bytes:
    if version == "1.2":
        xml = (
            '<?xml version="1.0" encoding="utf-8"?>'
            f'<env:Envelope xmlns:env="{SOAP12_NS}">'
            f"<env:Body>{inner_xml}</env:Body>"
            "</env:Envelope>"
        )
    else:
        xml = (
            '<?xml version="1.0" encoding="utf-8"?>'
            f'<soap:Envelope xmlns:soap="{SOAP11_NS}">'
            f"<soap:Body>{inner_xml}</soap:Body>"
            "</soap:Envelope>"
        )
    return xml.encode("utf-8")


def build_fault(
    version: str,
    fault_kind: str,
    reason: str,
    detail: str | None = None,
    subcode: str | None = None,
) -> SoapHttpResponse:
    """Build a standard SOAP 1.1 or SOAP 1.2 Fault response.

    fault_kind: 'client' | 'server' | 'version_mismatch'
    """
    safe_reason = _xml_escape_safe(reason)
    safe_detail = _xml_escape_safe(detail) if detail else None
    if version == "1.2":
        code_map = {
            "client": "env:Sender",
            "server": "env:Receiver",
            "version_mismatch": "env:VersionMismatch",
        }
        code_value = code_map.get(fault_kind, "env:Receiver")
        subcode_xml = (
            f'<env:Subcode><env:Value xmlns:lab="{LAB_NS}">lab:{_xml_escape_safe(subcode)}</env:Value></env:Subcode>'
            if subcode
            else ""
        )
        detail_xml = (
            f'<env:Detail><lab:error xmlns:lab="{LAB_NS}">{safe_detail}</lab:error></env:Detail>'
            if safe_detail
            else ""
        )
        inner = (
            "<env:Fault>"
            f"<env:Code><env:Value>{code_value}</env:Value>{subcode_xml}</env:Code>"
            f'<env:Reason><env:Text xml:lang="en">{safe_reason}</env:Text></env:Reason>'
            f"{detail_xml}"
            "</env:Fault>"
        )
        status = 400 if fault_kind == "client" else 500
        return SoapHttpResponse(
            status=status,
            content_type=SOAP12_CONTENT_TYPE,
            body=build_envelope("1.2", inner),
            soap_version="1.2",
            fault_code=code_value,
        )

    code_map = {
        "client": "soap:Client",
        "server": "soap:Server",
        "version_mismatch": "soap:VersionMismatch",
    }
    code_value = code_map.get(fault_kind, "soap:Server")
    detail_xml = (
        f'<detail><lab:error xmlns:lab="{LAB_NS}">{safe_detail}</lab:error></detail>'
        if safe_detail
        else ""
    )
    inner = (
        "<soap:Fault>"
        f"<faultcode>{code_value}</faultcode>"
        f"<faultstring>{safe_reason}</faultstring>"
        f"{detail_xml}"
        "</soap:Fault>"
    )
    return SoapHttpResponse(
        status=500,
        content_type=SOAP11_CONTENT_TYPE,
        body=build_envelope("1.1", inner),
        soap_version="1.1",
        fault_code=code_value,
    )


def default_fault_version(configured_version: str, content_type_media: str) -> str:
    if configured_version in ("1.1", "1.2"):
        return configured_version
    if content_type_media == "application/soap+xml":
        return "1.2"
    return "1.1"


def render_wsdl(endpoint_url: str, soap_version: str = "both") -> bytes:
    """Render a deterministic WSDL 1.1 document describing Ping, Echo, and Add."""
    escaped_url = _xml_escape_safe(endpoint_url, {'"': "&quot;"})
    note = _xml_escape_safe(
        f"Protocol Target Lab SOAP Service (configured soap_version={soap_version})"
    )
    doc = f"""<?xml version="1.0" encoding="utf-8"?>
<wsdl:definitions
    xmlns:wsdl="{WSDL_NS}"
    xmlns:soap="{WSDL_SOAP_NS}"
    xmlns:xsd="{XSD_NS}"
    xmlns:tns="{LAB_NS}"
    targetNamespace="{LAB_NS}"
    name="LabSoapService">
  <wsdl:documentation>{note}</wsdl:documentation>
  <wsdl:types>
    <xsd:schema targetNamespace="{LAB_NS}" elementFormDefault="qualified">
      <xsd:element name="Ping">
        <xsd:complexType>
          <xsd:sequence>
            <xsd:element name="nonce" type="xsd:string" minOccurs="0"/>
          </xsd:sequence>
        </xsd:complexType>
      </xsd:element>
      <xsd:element name="PingResponse">
        <xsd:complexType>
          <xsd:sequence>
            <xsd:element name="status" type="xsd:string"/>
            <xsd:element name="soapVersion" type="xsd:string"/>
            <xsd:element name="serverTime" type="xsd:string"/>
            <xsd:element name="version" type="xsd:string"/>
            <xsd:element name="nonce" type="xsd:string" minOccurs="0"/>
          </xsd:sequence>
        </xsd:complexType>
      </xsd:element>
      <xsd:element name="Echo">
        <xsd:complexType>
          <xsd:sequence>
            <xsd:element name="message" type="xsd:string"/>
          </xsd:sequence>
        </xsd:complexType>
      </xsd:element>
      <xsd:element name="EchoResponse">
        <xsd:complexType>
          <xsd:sequence>
            <xsd:element name="message" type="xsd:string"/>
            <xsd:element name="length" type="xsd:int"/>
          </xsd:sequence>
        </xsd:complexType>
      </xsd:element>
      <xsd:element name="Add">
        <xsd:complexType>
          <xsd:sequence>
            <xsd:element name="a" type="xsd:long"/>
            <xsd:element name="b" type="xsd:long"/>
          </xsd:sequence>
        </xsd:complexType>
      </xsd:element>
      <xsd:element name="AddResponse">
        <xsd:complexType>
          <xsd:sequence>
            <xsd:element name="sum" type="xsd:long"/>
          </xsd:sequence>
        </xsd:complexType>
      </xsd:element>
    </xsd:schema>
  </wsdl:types>
  <wsdl:message name="PingRequest">
    <wsdl:part name="parameters" element="tns:Ping"/>
  </wsdl:message>
  <wsdl:message name="PingResponseMessage">
    <wsdl:part name="parameters" element="tns:PingResponse"/>
  </wsdl:message>
  <wsdl:message name="EchoRequest">
    <wsdl:part name="parameters" element="tns:Echo"/>
  </wsdl:message>
  <wsdl:message name="EchoResponseMessage">
    <wsdl:part name="parameters" element="tns:EchoResponse"/>
  </wsdl:message>
  <wsdl:message name="AddRequest">
    <wsdl:part name="parameters" element="tns:Add"/>
  </wsdl:message>
  <wsdl:message name="AddResponseMessage">
    <wsdl:part name="parameters" element="tns:AddResponse"/>
  </wsdl:message>
  <wsdl:portType name="LabSoapPortType">
    <wsdl:operation name="Ping">
      <wsdl:input message="tns:PingRequest"/>
      <wsdl:output message="tns:PingResponseMessage"/>
    </wsdl:operation>
    <wsdl:operation name="Echo">
      <wsdl:input message="tns:EchoRequest"/>
      <wsdl:output message="tns:EchoResponseMessage"/>
    </wsdl:operation>
    <wsdl:operation name="Add">
      <wsdl:input message="tns:AddRequest"/>
      <wsdl:output message="tns:AddResponseMessage"/>
    </wsdl:operation>
  </wsdl:portType>
  <wsdl:binding name="LabSoapBinding" type="tns:LabSoapPortType">
    <soap:binding style="document" transport="http://schemas.xmlsoap.org/soap/http"/>
    <wsdl:operation name="Ping">
      <soap:operation soapAction="{LAB_NS}#Ping"/>
      <wsdl:input><soap:body use="literal"/></wsdl:input>
      <wsdl:output><soap:body use="literal"/></wsdl:output>
    </wsdl:operation>
    <wsdl:operation name="Echo">
      <soap:operation soapAction="{LAB_NS}#Echo"/>
      <wsdl:input><soap:body use="literal"/></wsdl:input>
      <wsdl:output><soap:body use="literal"/></wsdl:output>
    </wsdl:operation>
    <wsdl:operation name="Add">
      <soap:operation soapAction="{LAB_NS}#Add"/>
      <wsdl:input><soap:body use="literal"/></wsdl:input>
      <wsdl:output><soap:body use="literal"/></wsdl:output>
    </wsdl:operation>
  </wsdl:binding>
  <wsdl:service name="LabSoapService">
    <wsdl:port name="LabSoapPort" binding="tns:LabSoapBinding">
      <soap:address location="{escaped_url}"/>
    </wsdl:port>
  </wsdl:service>
</wsdl:definitions>
"""
    return doc.encode("utf-8")


def _child_text(element: ET.Element, name: str) -> str | None:
    for child in element:
        if local_name(child.tag) == name:
            return child.text or ""
    return None


def _parse_int64(value: str | None, field: str) -> int:
    if value is None:
        raise ValueError(f"Missing required integer parameter '{field}'")
    stripped = value.strip()
    if not re.fullmatch(r"[+-]?\d+", stripped):
        raise ValueError(f"Parameter '{field}' must be an integer")
    parsed = int(stripped)
    if not (INT64_MIN <= parsed <= INT64_MAX):
        raise ValueError(f"Parameter '{field}' exceeds 64-bit signed integer bounds")
    return parsed


def _action_matches(action: str, operation: str) -> bool:
    cleaned = action.strip().strip('"')
    if not cleaned:
        return True
    return cleaned in (operation, f"{LAB_NS}#{operation}", f"{LAB_NS}/{operation}")


def handle_soap_post(
    raw_body: bytes,
    content_type_header: str | None,
    soap_action_header: str | None,
    config: dict[str, object],
) -> SoapHttpResponse:
    """Process a SOAP POST request according to configured soap_version and response_mode."""
    configured_version = str(config["soap_version"])
    response_mode = str(config["response_mode"])
    max_body_bytes = int(config["max_body_bytes"])  # type: ignore[arg-type]

    media, ct_params = parse_content_type(content_type_header)
    fallback_version = default_fault_version(configured_version, media)

    # Configured target fault/error/malformed scenarios take effect immediately after transport bounds.
    if response_mode == "http_error":
        return SoapHttpResponse(
            status=503,
            content_type="text/plain; charset=utf-8",
            body=b"Configured target response_mode=http_error\n",
            soap_version=fallback_version,
            fault_code="HTTP_503",
        )
    if response_mode == "malformed_xml":
        ct = SOAP12_CONTENT_TYPE if fallback_version == "1.2" else SOAP11_CONTENT_TYPE
        ns = SOAP12_NS if fallback_version == "1.2" else SOAP11_NS
        broken = (
            f'<?xml version="1.0" encoding="utf-8"?>'
            f'<soap:Envelope xmlns:soap="{ns}"><soap:Body><lab:MalformedResponse '
            f'xmlns:lab="{LAB_NS}"><lab:truncated'
        ).encode("utf-8")
        return SoapHttpResponse(
            status=200,
            content_type=ct,
            body=broken,
            soap_version=fallback_version,
            fault_code="MALFORMED_XML",
        )
    if response_mode == "soap_fault":
        return build_fault(
            fallback_version,
            "server",
            "Configured target response_mode=soap_fault",
            detail="Target is configured to return a synthetic SOAP Fault for all POST requests",
            subcode="ConfiguredFault",
        )

    try:
        root = parse_xml_safe(raw_body, max_body_bytes)
    except XmlSecurityError as exc:
        return build_fault(
            fallback_version,
            "client",
            str(exc),
            detail="DTD/ENTITY declarations and XML resource bombs are rejected",
            subcode="SecurityViolation",
        )
    except XmlMalformedError as exc:
        return build_fault(
            fallback_version,
            "client",
            str(exc),
            detail="Request body must be well-formed UTF-8 XML",
            subcode="MalformedXml",
        )

    env_ns = namespace_of(root.tag)
    if local_name(root.tag) != "Envelope" or env_ns not in (SOAP11_NS, SOAP12_NS):
        return build_fault(
            fallback_version,
            "version_mismatch",
            "Root element must be a SOAP 1.1 or SOAP 1.2 Envelope",
            detail=f"Unexpected root tag: {root.tag[:128]}",
            subcode="InvalidEnvelope",
        )

    req_version = "1.1" if env_ns == SOAP11_NS else "1.2"

    # Enforce configured SOAP version.
    if configured_version != "both" and req_version != configured_version:
        return build_fault(
            configured_version,
            "version_mismatch",
            f"SOAP {req_version} request rejected; server is configured for SOAP {configured_version} only",
            detail=f"configured_soap_version={configured_version}",
            subcode="VersionMismatch",
        )

    # Validate Content-Type matches the SOAP version.
    if req_version == "1.1" and media not in ("text/xml", "application/xml"):
        return build_fault(
            "1.1",
            "client",
            "SOAP 1.1 requests require Content-Type text/xml",
            detail=f"received Content-Type={media or '<empty>'}",
            subcode="InvalidContentType",
        )
    if req_version == "1.2" and media != "application/soap+xml":
        return build_fault(
            "1.2",
            "client",
            "SOAP 1.2 requests require Content-Type application/soap+xml",
            detail=f"received Content-Type={media or '<empty>'}",
            subcode="InvalidContentType",
        )

    body_elem = None
    for child in root:
        if child.tag == f"{{{env_ns}}}Body":
            body_elem = child
            break
    if body_elem is None:
        return build_fault(
            req_version,
            "client",
            "SOAP Envelope is missing Body element",
            subcode="MissingBody",
        )

    children = list(body_elem)
    if len(children) != 1:
        return build_fault(
            req_version,
            "client",
            "SOAP Body must contain exactly one operation element",
            subcode="InvalidBody",
        )

    op_elem = children[0]
    op_ns = namespace_of(op_elem.tag)
    if op_ns not in ("", LAB_NS):
        return build_fault(
            req_version,
            "client",
            f"Unsupported operation namespace: {op_ns[:128]}",
            subcode="UnknownNamespace",
        )
    operation = local_name(op_elem.tag)

    # Validate SOAPAction (1.1) or Content-Type action parameter (1.2) when provided.
    if req_version == "1.1" and soap_action_header is not None:
        if not _action_matches(soap_action_header, operation):
            return build_fault(
                "1.1",
                "client",
                f"SOAPAction header does not match operation '{operation}'",
                subcode="ActionMismatch",
            )
    if req_version == "1.2" and "action" in ct_params:
        if not _action_matches(ct_params["action"], operation):
            return build_fault(
                "1.2",
                "client",
                f"Content-Type action parameter does not match operation '{operation}'",
                subcode="ActionMismatch",
            )

    content_type = SOAP12_CONTENT_TYPE if req_version == "1.2" else SOAP11_CONTENT_TYPE

    if operation == "Ping":
        nonce = _child_text(op_elem, "nonce")
        if nonce is not None and len(nonce) > MAX_NONCE_CHARS:
            return build_fault(
                req_version,
                "client",
                f"Ping nonce exceeds {MAX_NONCE_CHARS} characters",
                subcode="InvalidParameter",
            )
        now_iso = datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
        nonce_xml = (
            f"<lab:nonce>{_xml_escape_safe(nonce)}</lab:nonce>" if nonce is not None else ""
        )
        inner = (
            f'<lab:PingResponse xmlns:lab="{LAB_NS}">'
            "<lab:status>pong</lab:status>"
            f"<lab:soapVersion>{req_version}</lab:soapVersion>"
            f"<lab:serverTime>{now_iso}</lab:serverTime>"
            f"<lab:version>{SERVER_VERSION}</lab:version>"
            f"{nonce_xml}"
            "</lab:PingResponse>"
        )
        return SoapHttpResponse(
            status=200,
            content_type=content_type,
            body=build_envelope(req_version, inner),
            soap_version=req_version,
            operation="Ping",
        )

    if operation == "Echo":
        message = _child_text(op_elem, "message")
        if message is None:
            return build_fault(
                req_version,
                "client",
                "Echo operation requires a <message> element",
                subcode="MissingParameter",
            )
        if len(message) > MAX_ECHO_CHARS:
            return build_fault(
                req_version,
                "client",
                f"Echo message exceeds {MAX_ECHO_CHARS} characters",
                subcode="InvalidParameter",
            )
        inner = (
            f'<lab:EchoResponse xmlns:lab="{LAB_NS}">'
            f"<lab:message>{_xml_escape_safe(message)}</lab:message>"
            f"<lab:length>{len(message)}</lab:length>"
            "</lab:EchoResponse>"
        )
        return SoapHttpResponse(
            status=200,
            content_type=content_type,
            body=build_envelope(req_version, inner),
            soap_version=req_version,
            operation="Echo",
        )

    if operation == "Add":
        try:
            a = _parse_int64(_child_text(op_elem, "a"), "a")
            b = _parse_int64(_child_text(op_elem, "b"), "b")
        except ValueError as exc:
            return build_fault(
                req_version,
                "client",
                str(exc),
                subcode="InvalidParameter",
            )
        total = a + b
        if not (INT64_MIN <= total <= INT64_MAX):
            return build_fault(
                req_version,
                "client",
                "Add result exceeds 64-bit signed integer bounds",
                subcode="ArithmeticOverflow",
            )
        inner = (
            f'<lab:AddResponse xmlns:lab="{LAB_NS}">'
            f"<lab:sum>{total}</lab:sum>"
            "</lab:AddResponse>"
        )
        return SoapHttpResponse(
            status=200,
            content_type=content_type,
            body=build_envelope(req_version, inner),
            soap_version=req_version,
            operation="Add",
        )

    return build_fault(
        req_version,
        "client",
        f"Unknown SOAP operation: {operation[:64]}",
        detail="Supported operations: Ping, Echo, Add",
        subcode="UnknownOperation",
    )
