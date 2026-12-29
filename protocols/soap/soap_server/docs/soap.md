# SOAP Server (`soap_server`)

`soap_server` runs a self-contained Python standard-library SOAP 1.1 / 1.2 and WSDL 1.1 target service with optional HTTPS using the repository's shared laboratory TLS certificate (`shared/tls/lab.crt`, `shared/tls/lab.key`).

## Configuration

| Field | Default | Constraints | Purpose |
| --- | --- | --- | --- |
| `bind_ip` | `"0.0.0.0"` | Unicast IPv4 or `0.0.0.0` | Host bind address |
| `port` | `8080` | `1..=65535` | Plain HTTP SOAP/WSDL listener port |
| `tls_enabled` | `false` | Boolean | Enable concurrent HTTPS listener |
| `tls_port` | `8443` | `1..=65535` (distinct from `port` when `tls_enabled` is true) | HTTPS SOAP/WSDL listener port |
| `service_path` | `"/soap"` | Starts with `/`, safe ASCII segments, `1..=128` chars | Endpoint path for SOAP `POST` and `?wsdl` |
| `soap_version` | `"both"` | `"1.1" \| "1.2" \| "both"` | Accepted SOAP envelope version(s) |
| `response_mode` | `"normal"` | `"normal" \| "soap_fault" \| "http_error" \| "malformed_xml"` | Target response behavior for protocol/fuzz testing |
| `max_connections` | `32` | `1..=128` | Shared concurrent connection limit across HTTP & HTTPS |
| `max_body_bytes` | `65536` | `1024..=1048576` | Maximum accepted `POST` body size in bytes |

## Endpoints and Operations

- **WSDL 1.1**: `GET <service_path>?wsdl` (and `GET /wsdl`) returns a deterministic WSDL 1.1 document describing `Ping`, `Echo`, and `Add` under namespace `http://protocol-target-lab.test/soap/v1`.
- **SOAP 1.1**: `POST <service_path>` with `Content-Type: text/xml; charset=utf-8`, optional `SOAPAction`, and envelope namespace `http://schemas.xmlsoap.org/soap/envelope/`.
- **SOAP 1.2**: `POST <service_path>` with `Content-Type: application/soap+xml; charset=utf-8` and envelope namespace `http://www.w3.org/2003/05/soap-envelope`.
- **Operations**:
  - `Ping`: returns `pong`, active SOAP version, UTC server timestamp, server version, and optional echoed `nonce`.
  - `Echo`: echoes bounded `<message>` text and character length.
  - `Add`: returns 64-bit signed integer `<sum>` of `<a>` and `<b>`.
- **Security**: `DOCTYPE`, `ENTITY`, `NOTATION`, and external entity declarations are strictly rejected with a SOAP Client/Sender Fault (`XXE` protection), along with XML element count and nesting depth bounds.

## Verification Cases

Built-in verification runs an independent container client against the applied target configuration:

- `WSDL`: fetches and validates WSDL 1.1 XML, operations, and `<soap:address>`.
- `SOAP11` (when `soap_version` is `"1.1"` or `"both"`): exercises `Ping`, `Echo`, `Add` over SOAP 1.1.
- `SOAP12` (when `soap_version` is `"1.2"` or `"both"`): exercises `Ping`, `Echo`, `Add` over SOAP 1.2.
- `FAULT`: validates unknown operation, malformed XML, XXE/DOCTYPE rejection, and `VersionMismatch` when pinned to a single SOAP version.
- `TLS` (when `tls_enabled` is `true`): verifies TLS 1.2+ handshake against `shared/tls/lab.crt` (`protocol-target-lab.test`), HTTPS WSDL fetch, and HTTPS SOAP `Ping`.
- `ALL`: executes every verification case applicable to the applied configuration.

## CLI Examples

```bash
plabctl describe soap_server
plabctl schema soap_server
plabctl invoke soap_server --input request.json
plabctl logs soap_server --follow
```
