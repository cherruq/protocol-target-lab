# DICOM SCP (`dicom_scp`)

`dicom_scp` runs an unmodified `pynetdicom 3.0.4` + `pydicom 3.0.2` (MIT / BSD-3-Clause) DICOM Service Class Provider (SCP) supporting Verification (`C-ECHO`), common Storage SOP Classes (`C-STORE`), and Patient/Study Root Query/Retrieve (`C-FIND`), with optional DICOM over TLS 1.2+ using the repository's shared laboratory TLS certificate (`shared/tls/lab.crt`, `shared/tls/lab.key`), optional strict Called AE Title enforcement, configurable fault response modes, and a bounded in-memory dataset sink (zero disk persistence, synthetic non-PHI fixtures only).

## Configuration

| Field | Default | Constraints | Purpose |
| --- | --- | --- | --- |
| `bind_ip` | `"0.0.0.0"` | Unicast IPv4 or `0.0.0.0` | Host bind address |
| `port` | `104` | `1..=65535` | Standard DICOM TCP listener port (ports `< 1024` use minimal `--cap-drop ALL --cap-add NET_BIND_SERVICE`) |
| `ae_title` | `"PLAB_SCP"` | `1..=16` printable ASCII chars (`0x20..=0x7E`), no leading/trailing spaces, no `\` | Local DICOM Application Entity Title |
| `require_called_ae` | `false` | Boolean | Reject associations whose Called AE Title does not match `ae_title` with `A-ASSOCIATE-RJ` |
| `tls_enabled` | `false` | Boolean | Serve DICOM over TLS 1.2+ on `port` using `shared/tls/lab.crt` and `shared/tls/lab.key` |
| `maximum_associations` | `16` | `1..=64` | Maximum concurrent DICOM associations (`ae.maximum_associations`) |
| `maximum_pdu_size` | `16384` | `4096..=131072` | Maximum negotiated DICOM PDU size in bytes (`ae.maximum_pdu_size`) |
| `max_dataset_bytes` | `262144` | `4096..=4194304` | Maximum encoded `C-STORE` dataset size; oversized payloads return `0xA700` before decoding |
| `response_mode` | `"normal"` | `"normal" \| "store_out_of_resources" \| "echo_error"` | Target DIMSE reply scenario (`0x0000`, `C-STORE` `0xA700`, or `C-ECHO` `0xC000`) |

## Supported SOP Classes

- Verification (`1.2.840.10008.1.1`) -> `C-ECHO`
- Storage (`C-STORE`): Secondary Capture (`1.2.840.10008.5.1.4.1.1.7`), CT (`...1.2`), MR (`...1.4`), CR (`...1.1`), US (`...1.6.1`), DX (`...1.1.1.1`), Encapsulated PDF (`...1.104.1`), Raw Data (`...1.66`)
- Query/Retrieve (`C-FIND`): Patient Root FIND (`1.2.840.10008.5.1.4.1.2.1.1`) and Study Root FIND (`1.2.840.10008.5.1.4.1.2.2.1`) backed by 2 deterministic synthetic non-PHI studies (`PLAB-SYN-001` CT, `PLAB-SYN-002` MR)

## Security and Resource Bounds

- **Privileged port boundary**: Ports `< 1024` (including standard DICOM port `104`) run with `--user 0:0 --cap-drop ALL --cap-add NET_BIND_SERVICE --ipc private` (never `--privileged`). Ports `>= 1024` run as unprivileged `65532:65532` with `--cap-drop ALL --ipc private`.
- **Zero disk persistence**: Incoming `C-STORE` payloads are size-checked against `max_dataset_bytes` directly from the raw DIMSE byte buffer before decoding, SHA-256 hashed, logged with non-PHI metadata only, and immediately discarded.

## Verification Cases

Built-in verification runs an independent `pynetdicom` SCU container against the applied configuration (over TLS 1.2+ verifying `lab.crt` / `protocol-target-lab.test` whenever `tls_enabled` is `true`):

- `C_ECHO`: verifies `0x0000` (or `0xC000` when `response_mode=echo_error`).
- `C_STORE`: verifies synthetic Secondary Capture `C-STORE` returns `0x0000` (or `0xA700` when `response_mode=store_out_of_resources`), plus verifies datasets larger than `max_dataset_bytes` return `0xA700`.
- `C_FIND`: verifies Study Root `C-FIND` returns both deterministic synthetic fixture studies (`0xFF00` Pending + `0x0000` Success) and selective `PatientID` filtering.
- `AE_REJECT` (when `require_called_ae` is `true`): verifies mismatched Called AE Title receives DICOM `A-ASSOCIATE-RJ` (Result 1, Source 1, Reason 7).
- `ALL`: executes every verification case applicable to the applied configuration.

## CLI Examples

```bash
plabctl describe dicom_scp
plabctl schema dicom_scp
plabctl invoke dicom_scp --input request.json
plabctl logs dicom_scp --follow
```
