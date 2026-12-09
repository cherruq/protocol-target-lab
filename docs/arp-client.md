# ARP Client

The Web workspace sends one Ethernet/IPv4 request or a configured number of
requests. It shows request parameters, request structure and per-round results.
A mapping is a reply matched within the current round. ARP has no wire
transaction ID or response acknowledgement, so late identical replies remain
ambiguous. The separate CLI/API verification uses a temporary inverse responder.

## Fields by operation

Use the link and source MAC to select the local Ethernet identity. The request
timeout applies to every operation. In the request form the count and interval
control repeated sending.

| Operation | Request fields | Expected reply fields |
|---|---|---|
| ARP WHOIS, normal query | Source IPv4, target IPv4 | First matching reply supplies the MAC |
| ARP WHOIS, other scenarios, and ARP response testing | Source IPv4, target IPv4 | Peer MAC |
| RARP | The source MAC identifies the queried host | Responder MAC and IP, assigned IP |
| InARP | Source IP, known peer MAC | Peer IP |

Normal WHOIS broadcasts for the selected target IPv4 on the selected link. It
reports the first matching received reply in each round. The reply must address
the local request and its Ethernet source must match its ARP sender MAC. The
isolated Docker Bridge is limited to its own Layer 2 network.

The Web form omits source IPv4 for RARP. The normal RARP request uses the
protocol address defined by the wire profile.

## Worker and legacy instance configuration

```json
{
  "wire_profile": "ethernet-ipv4-active-arp",
  "link": {"mode": "docker-bridge"},
  "source_mac": "02:00:00:00:01:10",
  "source_ip": "198.18.1.10",
  "server_mac": "02:00:00:00:01:20",
  "server_ip": "198.18.1.20",
  "assigned_ip": "198.18.1.10",
  "mode": "whois",
  "request_scenario": {"mode": "normal"},
  "interval_ms": 500,
  "timeout_ms": 1000,
  "retries": 0
}
```

All12 fields are required. Unknown/null/wrong types are rejected. MACs are
nonzero unicast, distinct and normalized lowercase; source/server IPs differ.
IPv4 roles exclude0/8, multicast and all-ones broadcast. assigned_ip may equal
source_ip. Timers are integers10..60000ms; retries0..10. The tagged link and
request_scenario objects are complete replacements when changed.

The default link is a manager-owned internal Docker bridge. Source and temporary
peer each use their own real eth0/veth MAC assigned by Docker. Both run with only
NET_RAW after dropping all capabilities. The bridge contains the owned source
and temporary test peer; foreign endpoints block removal. Restart adoption uses
actual immutable network/CID identity. Stop removes only checked empty owned
networks. No permanent fake responder is started. This is software Ethernet
exchange; it does not imply physical LAN reachability.

The alternative link is `{"mode":"host-interface","interface":"eth0"}`.
The interface must already exist, be Ethernet and have exactly source_mac.
The worker does not change addresses, MACs, promiscuous mode, routes, neighbor
entries or sysctls. The builtin peer needs exactly one different existing local
interface whose real MAC equals server_mac; absent/ambiguous peers are unavailable.
An external peer explicitly supplies its own local --interface name. A second
raw socket on the target's same interface sees PACKET_OUTGOING and cannot be
presented as an incoming peer. Application IP roles do not assign OS addresses;
a RARP mapping never configures an interface or host neighbor table.

## Wire behavior

Ethernet II plus Ethernet/IPv4 ARP uses htype1, ptype0800, hlen6, plen4. Supported
mode request/response pairs are WHOIS and response-fuzz0806/op1→op2,
RARP8035/op3→op4 and InARP0806/op8→op9. response-fuzz sends a genuine normal
WHOIS request to exercise the responding peer; it is not a hidden mutation engine.
Replies must match complete current EtherType/opcode, Ethernet roles, SHA/SPA and
THA/TPA. RARP maps sourceMAC to assignedIP; InARP maps known serverMAC to serverIP.

| Target request scenario | Applicable modes | Mapping expectation |
|---|---|---|
| normal | All4 | Positive |
| wrong-target-ip | whois, response-fuzz | Negative |
| wrong-target-mac | inarp | Negative |
| unknown-tha | rarp | Negative |
| short-arp | All4 | Negative |
| nonzero-rarp-proto | rarp | Positive; request SPA/TPA undefined values |
| nonzero-whois-tha | whois, response-fuzz | Positive; THA does not select queried IP |

There are15 legal combinations. Normal requests submit60 bytes excluding FCS;
short-arp submits37. Physical drivers may pad a short submission: reports retain
both source-submitted and peer-observed hashes/lengths and explicitly identify
an exact37-byte prefix plus23 zero bytes. Submission length is not proof of a
physical runt frame. VLAN, other address widths, Frame Relay and IP payload
forwarding are outside this finite profile.

Only one request attempt is pending at a time. Every send gets a local attempt
ID and a fixed response deadline. Unexpected traffic cannot extend it.
A timeout on a negative attempt counts as expected silence if no attributable
unexpected reply arrived. Finite requests complete after their requested
rounds. An old instance retained during upgrade follows its configured retry
policy until stopped.

Observer TCP neighbor ARP must not contaminate experiment response counts.
Candidates require real incoming peer Ethernet identity, supported address
layout, response opcode2/4/9 and at least one complete current role IP: SPAserverIP
or TPAsourceIP for ARP/InARP; SPAserverIP or TPAassignedIP for RARP. Requests1/3/8
and unrelated private-IP control replies are ignored_control. Short replies need
complete SPA at32 bytes before association; invalid widths/missing SPA cannot be
guessed. Full validation still rejects wrong roles/mode and all negative attempts.

## Test tool and read-only observation

The manager supplies exact source identity and the actual peer interface:

```sh
python3 -u /opt/protocol-target-lab/client.py \
  --config-json "$APPLIED_JSON" --interface eth0 --method ALL --path peer \
  --observer-host "$SOURCE_BRIDGE_IP" --observer-port 18086 \
  --expected-runtime-id "$RUNTIME_ID" --expected-boot-id "$BOOT_ID"
```

OBSERVE_REQUEST, MAPPING, REJECT_REPLY and TIMEOUT each run twice. ALL is8 checks
for the current applied mode/scenario, not an automatic configuration sweep.
MAPPING injects a complete canonical normal Reply even for negative requests:
it must be received and rejected, never resolve, then timeout without negative_silent.
REJECT_REPLY changes one address while retaining the other attributable role;
positive cases then send a valid response. TIMEOUT withholds replies and checks
the actual source deadline event. A genuine external/kernel reply makes expected
silence fail honestly. Legal response padding carries a fresh nonce; its full
hash joins actual source reception to local query evidence without inventing a
protocol transaction field or ACK.

The source exposes GET /v1/status and GET /v1/events on private TCP18086. Bridge
mode has no published observer port; host mode binds loopback. Status reports
actual interface/MAC, boot/runtime/config, kernel-filter readback/inode, main-loop
freshness, pending attempt and counters. last_mapping is the latest actual mapping
in this boot, historical evidence rather than current connectivity. A running
requester without a peer remains running while timing out. Health never creates
a fake peer or requires a mapping. Events are bounded256/16 per query,64KiB reply,
128-byte previews,8 pre-thread slots and1s absolute HTTP deadline.

Tests use dynamic per-case bounds up to4s, overall30s including cleanup and a45s
manager orchestration cap. The budget is computed before creating the peer. Each case creates a fresh source
baseline and confirms a live pending attempt immediately after actual capture;
all later proof must refer to that same local query, never an older timeout.
Baseline/capture observer calls consume the same fixed1s case control allowance
as final proof, inside the existing case/global absolute deadlines.
Defaults500/1000ms allow positive ALL26.2s and negative ALL30s worst-case budget.
Runtime-valid short/long timers can be unavailable for testing: timeout<250ms,
any selected phase>4s or total>30s are rejected without changing the source.
Single-case selection computes only that case's two rounds. Physical peers,
control ARP and role/OS-IP collisions are not filtered away to manufacture a pass.

## Finite worker image

Image 0.3.0 supports normal WHOIS discovery. Finite requests with a configured
peer also work with image 0.2.0. Each task
uses a checked source container and its configured L2 path. The manager issues
one round at a time through a socket internal to that container. The existing
TCP observer serves read-only state. The manager confirms missing round
receipts by querying the same worker and round.

## Offline build and materials

```sh
scripts/arp-client-fetch-deps.sh       # Explicit online base preparation
OFFLINE=1 scripts/arp-client-images.sh
OFFLINE=1 scripts/arp-client-assets.sh # dist/arp-client-assets
```

The image uses the digest-locked public Python base and autonomous MIT standard
library code. Assets include runtime, source/build recipes, notice/license and
hash manifest. Rebuild needs that prepared pinned base; this is not a complete
OS/kernel source bundle. Kernel/raw oracle tools are independent validation
infrastructure and are not runtime dependencies. See [acceptance scope](arp-client-acceptance.md)
for measured layers and limits.

## Request workbench API

The workbench starts one bounded operation per submission. Open
`GET /api/clients/arp-client` for the management session ID, last accepted
form, limits, legacy status, and current run. Submit to
`POST /api/clients/arp-client/runs` with `request_id` (UUID), `session_id`,
`repeat` (boolean), and `form`. The form uses `link`, `source_mac`,
`source_ip`, `server_mac`, `server_ip`, `assigned_ip`, `mode`,
`request_scenario`, `timeout_ms`, `count`, and `interval_ms`. Only
RARP uses `assigned_ip`. RARP also accepts an omitted `source_ip`.

For a normal WHOIS run, omit `server_mac` or send it as `null` to discover
the peer MAC. Existing callers that send a peer MAC still pin the reply to
that address. Other modes and scenarios require a peer MAC.

A 202 receipt identifies the run. Use `GET /api/clients/arp-client/runs/{id}`
to read its results. Stop it with `POST /api/clients/arp-client/runs/{id}/stop`.
A planned round can be skipped before dispatch. A dispatched round can settle
within its timeout. Run results distinguish mapped replies, timeouts, send
errors, and unknown submission evidence. Identical late replies are ambiguous.

If a receipt was lost, query `GET /api/clients/arp-client/submissions/{request_id}`
and check the original session instead of sending a fresh submission. At most
one run or verification can use the workspace. Manager restart interrupts an
incomplete run and retains the last accepted form.

### Built-in and external verification

To run verification via the API, submit the form and a case name to
`POST /api/clients/arp-client/tests`. With no legacy requester running,
`plabctl tests run arp-client` uses the last accepted form or the saved legacy
configuration as its initial parameters. If the last request was a discovery
with no peer MAC, submit an explicit test form with the responder MAC through
the verification API. The manager prepares its own requester
and inverse peer and releases both after validation. The normal request and
verification tasks exclude each other. The verification receipt provides a
`test_id`, the existing instance test status reports progress, and
`POST /api/clients/arp-client/tests/{test_id}/stop` cancels that verification.

For a separately operated peer on a real link, use the selected host interface
and matching peer roles. Ordinary finite requests have a task-scoped requester.
The temporary ARP validation source has its own identity and lifetime. The
older observer and external verification instructions apply to that particular
source only while its identity and readiness can be confirmed.
