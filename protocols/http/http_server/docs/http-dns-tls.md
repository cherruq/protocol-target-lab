# HTTPS and fixed HTTP response scenarios

The HTTP image includes a deliberately public laboratory certificate and test
key. Download the certificate from the Web workspace or `GET /api/tls/lab.crt`.
Built-in verification checks the trust anchor and server name. Enabling TLS
switches the configured service port to HTTPS, not the management interface.
Save `{"operation":"configure","input":{"tls_enabled":true}}`; apply it with
`{"operation":"restart","input":null}`. Submit both through the Web workbench
or `plabctl invoke http_server --input request.json`.

## HTTP response paths

The existing `/ok`, `/chunked`, `/close` paths retain the configured generated
length, fixed/random mode and all seven methods.
The following additional paths are fixed laboratory fixtures copied from the
explicit behaviors in the reference `http_peer.py`. Their response bytes are
independent of generated length/mode. The earlier HTTP lab/probe scripts cover
subsets or port aliases of these same paths.

| Paths | Behavior |
|---|---|
| `/head`, `/health` | HEAD without body; `/head` holds the connection for 5 seconds |
| `/chunk-extension`, `/split-length` | Chunk extensions/trailer or delayed split length response |
| `/flood` | 0.6-second delayed fixed response, connection close |
| `/no-content`, `/not-modified` | 204/304, no body, 5-second connection hold |
| `/informational`, `/informational-error`, `/only-informational` | 100 followed by 200/500, or 100 only |
| `/truncated`, `/chunk-truncated` | Deliberately truncated body/framing |
| `/invalid-status`, `/status-099`, `/invalid-chunk` | Deliberately invalid status/chunk bytes |
| `/conflicting-length`, `/negative-length` | Deliberately conflicting/negative length headers |
| `/not-found`, `/server-error` | Fixed 404/500 |
| `/stall` | 30-second delay followed by fixed normal response |
| `/auth/basic`, `/auth/cookie`, `/auth/header`, `/auth/query` | Fixed public experiment credentials; positive and negative checks |

Select HEAD for `/head` and `/health`, GET for other fixed paths. ALL selects the
appropriate fixture method and two rounds; on the three generated paths it still
runs all seven methods. HTTPS supports the same paths. Unknown paths remain 404.
A fixed malformed-response check passes only when actual bytes match its preset;
it does not mean the output was valid HTTP. Reports distinguish raw wire bytes,
parsed status, TLS evidence and expected behavior. Auth checks include accepted
and rejected requests.

The built-in `/stall` test checks a named 0.75-second early quiet window with
successful health controls before and after; it does not wait 30 seconds. HEAD,
204 and 304 checks compare complete headers and a named held-open window. Separate
real TLS verification measured the full 30-second stall and 5-second holds.
