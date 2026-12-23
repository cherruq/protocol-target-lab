# ARP Client

The `arp_client` role (`protocol: arp`, `role: client`) sends one Ethernet/IPv4
ARP, RARP, or InARP request or a finite batch from a temporary execution
container. It displays request parameters, frame structure notes, and per-round
results. A mapping is a reply matched within the current round's wait window.
ARP has no wire transaction ID or response acknowledgement, so late identical
replies remain ambiguous.

## Fields by operation

Use the link and source MAC to select the local Ethernet identity. The reply
timeout applies to every operation. `count` (`1..100`) and `interval_ms`
(`0..60000`) control repeated sending.

| Operation | Request fields | Expected reply fields |
|---|---|---|
| ARP WHOIS (`whois`), `normal` | Source IPv4, target IPv4 | First matching reply supplies the peer MAC (`server_mac` may be omitted / `null`) |
| ARP WHOIS other scenarios, `response-fuzz` | Source IPv4, target IPv4 | Explicit peer MAC (`server_mac`) |
| RARP (`rarp`) | Source MAC identifies the queried host | Responder MAC (`server_mac`), responder IP (`server_ip`), assigned IP (`assigned_ip`) |
| InARP (`inarp`) | Source IPv4, known peer MAC (`server_mac`) | Responder IP (`server_ip`) |

Normal WHOIS broadcasts for the selected target IPv4 on the selected link and
reports the first matching received reply in each round. The reply must address
the local request and its Ethernet source must match its ARP sender MAC. The
isolated Docker Bridge is limited to its own Layer 2 network.

## Request input schema and CLI

Inspect help and schema via `plabctl`:

```bash
plabctl describe arp_client
plabctl schema arp_client
```

Send a single normal WHOIS request via `plabctl invoke arp_client --input -`:

```json
{
  "operation": "send",
  "input": {
    "link": {"mode": "docker-bridge"},
    "source_mac": "02:00:00:00:01:10",
    "source_ip": "198.18.1.10",
    "server_mac": null,
    "server_ip": "198.18.1.20",
    "assigned_ip": null,
    "mode": "whois",
    "request_scenario": {"mode": "normal"},
    "timeout_ms": 1000,
    "count": 1,
    "interval_ms": 500
  }
}
```

Supported `operation` values on `POST /api/roles/arp_client/invoke`:

- `status` (`input: null`): current workspace state, limits, saved form, active run, and verification status.
- `interfaces` (`input: null`): discoverable host Ethernet interfaces (`name`, `mac`, `ipv4`, `up`).
- `send` (`input: Form`): persist valid request form to `arp-client-last-request.json` and start a finite request container.
- `stop` (`input: null`): stop an active send run after the current in-flight round settles.
- `verification.start` (`input: {"method": "ALL", "form": ...}`): run the disposable inverse responder verification (`OBSERVE_REQUEST`, `MAPPING`, `REJECT_REPLY`, `TIMEOUT`, or `ALL`; `form` optional, defaults to saved form or default config).
- `verification.status` (`input: null`): current inverse-responder verification run and report.
- `verification.stop` (`input: null`): cancel an active verification run.

## Link modes and isolation

- **Docker Bridge (`{"mode": "docker-bridge"}`)**: Default link. The manager
  creates an owned internal Docker bridge (`--driver bridge --internal`,
  IPv6 disabled, `enable_icc=true`). Task and temporary verification peer
  containers run with `CapDrop=["ALL"]`, `CapAdd=["NET_RAW"]`,
  `Privileged=false`, `IpcMode="private"`, and private PID namespace. No
  permanent fake responder is started, and foreign endpoints block bridge
  removal.
- **Host Interface (`{"mode": "host-interface", "interface": "eth0"}`)**:
  Uses an existing administratively UP Ethernet interface whose real MAC equals
  `source_mac`. The worker never modifies host addresses, MACs, promiscuous
  mode, routes, neighbor entries, or sysctls. The private read-only observer
  binds strictly to `127.0.0.1:18086`. Built-in inverse verification on a host
  interface requires a second existing local Ethernet interface whose real MAC
  equals `server_mac`.

## Wire behavior

Ethernet II + Ethernet/IPv4 ARP uses `htype=1`, `ptype=0x0800`, `hlen=6`,
`plen=4`. Supported request/reply pairs are `whois` / `response-fuzz`
(`0x0806` op `1 -> 2`), `rarp` (`0x8035` op `3 -> 4`), and `inarp`
(`0x0806` op `8 -> 9`). There are 15 valid mode/scenario combinations:

| Target request scenario | Applicable modes | Mapping expectation |
|---|---|---|
| `normal` | All 4 | Positive |
| `wrong-target-ip` | `whois`, `response-fuzz` | Negative |
| `wrong-target-mac` | `inarp` | Negative |
| `unknown-tha` | `rarp` | Negative |
| `short-arp` | All 4 | Negative (37-byte submission; driver padding recorded separately) |
| `nonzero-rarp-proto` | `rarp` | Positive (undefined SPA/TPA values) |
| `nonzero-whois-tha` | `whois`, `response-fuzz` | Positive (non-zero THA ignored by target) |

## Built-in inverse-responder verification

Inverse-responder verification requires an explicit `server_mac` distinct from
`source_mac` and bounded timers (`timeout_ms >= 250`, each phase `<= 4000 ms`,
total budget `<= 30000 ms`). Each selected method runs 2 rounds (`ALL` runs 8
checks) for the selected mode/scenario pair and verifies fresh incoming frames
and causal events from the source container's private observer (`:18086`).
