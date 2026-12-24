# Adding a protocol or role

Choose a stable protocol name and globally unique full role ID. Both use
`^[a-z][a-z0-9]*(_[a-z0-9]+)*$`. Keep the protocol, role category, public
role ID, instance ID, image reference and executable names separate. Never
normalize an old ID to claim a deployment or container.

## Ownership

Create the same three protocol directories under `backend/src/protocols/`,
`frontend/src/protocols/` and `protocols/`. In each, put the role in a
subdirectory named by its complete ID. For example, the HTTP client lives
in `http/http_client/` in all three places. Put shared code or resources
next to the consumers in `http/common/`. Create only directories you use.

A role may use its protocol's common code and shared platform facilities.
Do not import a sibling or another protocol. Keep operations, defaults, request
examples, checks, timeout values, startup arguments and role tests with their
owner. Put shared libraries and their tests together. Move a component into
common when a second role needs the same semantics. Shared code never
branches on a role ID. Protocol-wide integration tests may exercise both
public interfaces.

Keep cross-protocol facilities in shared and cross-protocol guidance in
the manager catalog. See [guidance sources](protocol-descriptions.md).
A change outside the owning directories needs a shared contract change or
static registration. Document any exception with symbols, cost, alternatives,
scope, regression checks and a removal condition.

## Register a role

1. Add an ordered `{ "protocol": "example", "role_id": "example_peer" }`
   entry to `roles` in the repository's `product.json`. Use `test_roles`
   for fixtures. Release order, Rust registration and the Web page set are
   checked at build time. The installed inventory omits test registrations.
2. For a new protocol add `protocols/example/manifest.json` with
   `{"protocol":"example"}` and a matching static Rust protocol binding in
   the protocol's mod.rs (using `.with_routes(...)` if the protocol exposes
   extra HTTP routes). Declare Rust modules there. Register the role's
   MODULE in the root protocol table, using optional `init`, `stop_all`, and
   `logs` hooks for custom state, cleanup, or log streaming. For managed
   services, implement `ManagedConfig` and `ManagedVerification` inside the
   role and add one entry each to `protocols/config.rs` and
   `protocols/verification.rs`. Preserve saved and applied state. Managed
   services that need custom networks, mounts, link teardown, startup/reconcile
   checks, or live verification progress override the optional `StartPlan`
   (`extra_docker_args`), `prepare_start`, `after_start_ready`,
   `on_start_failure`, `cleanup_after_stop`, `reconcile_running`,
   `STRICT_STDERR`, and `parse_progress_line` hooks instead of adding
   role-specific branches to `manager.rs`, `docker.rs`, or `testing.rs`.
3. Add the page, tests and CSS under the frontend role. Bind the component
   in pages.ts. Use PageProps and the shared transport, polling and logs.
   Keep drafts while switching pages. Never repeat an unconfirmed submission.
4. Declare `role_id`, `implementation`, `worker`, `unit_tests`, `tests` and
   `docs` in the role manifest. For every released role in `product.json`,
   `implementation` is a required non-empty trimmed string concisely naming the
   underlying protocol library/daemon (with version) or custom implementation
   (for example, `"Eclipse Mosquitto 2.0.18"`, `"Rust reqwest 0.12"`, or
   `"Python 自实现"`); it is optional for `test_roles` and displayed subtly in
   the Web workspace header. The remaining path lists are relative to the role.
   Use empty arrays when appropriate. Include the manifest and local guidance in
   Rust. Shared
   managed-service guidance in `backend/descriptions/zh-CN.json` uses
   `"scope": "managed_services"` and expands automatically, so new managed
   services do not need to edit `backend/descriptions/zh-CN.json`. Declare
   executable host-side helper scripts (when needed on packaged `.deb` hosts)
   in `helpers` (unique basenames inside `worker`); `scripts/package-deb.sh`
   installs them into `/usr/libexec/protocol-target-lab/` automatically.
   Declare private files by logical key in `state_files` using unique flat
   JSON names. Removal preserves state. Purge removes only declared files in
   the current default deployment directories. Declare a role matrix under
   `matrix` and bind the module in `public-tests/role_cases.py`.
5. Register common assets, docs, libraries and joint tests in the protocol
   manifest using paths starting with `common/`. Register cross-protocol
   inputs in `product.json` (`shared_assets`). Cross-protocol lab TLS files
   live in `shared/tls/` (`backend/src/shared/tls.rs`) and reusable Linux L2
   interface helpers live in `backend/src/shared/l2.rs`. Review
   [CLI calls](cli.md), `README.md`, `docs/protocol-descriptions.md`, and
   `THIRD_PARTY_NOTICES` for the new role.

## Choose an implementation

Prefer mature, permissively or compatibly licensed open-source protocol
libraries or daemons over writing a new protocol stack from scratch. Vendor
Python dependencies offline as hash-locked wheels and source archives under
`image/third-party/`, or compile native C/C++ protocol daemons and libraries
offline through `image.build_image` with full source, patch, and license
provenance inside the image.

Write a custom protocol implementation only when no maintained open-source
library or component fits the role's wire semantics, isolation model, or
license constraints, or when the integration and offline packaging cost is
disproportionate to a small, self-contained protocol profile. Record the
chosen library/component (with version) or custom implementation honestly in
the role manifest's `implementation` field.

## Choose a runtime

For a private image use the role's `image` object with a unique logical
`image_id`, environment `key`, default `reference` and capability `labels`.
Keep its Dockerfile and base-image.lock under the role's image directory.
If compiling native C/C++ third-party sources offline, declare an optional
`build_image: {"reference": "...", "dockerfile": "image/build.Dockerfile"}`
inside `image` (and list `image/build.Dockerfile` in `image.context`). The
builder Dockerfile must work with an empty build context (`ARG BASE_IMAGE`
matching `base-image.lock`) and the runtime Dockerfile declares
`ARG BUILD_IMAGE=<reference>`; `make fetch-deps`, `make verify-deps`, and
offline `make images` handle builder preparation automatically. Put role-owned
vendored archives, patches, and license files under `image/third-party/` and
embed full source/license provenance inside the image. The HTTP server and
client use separate images. The latter stages a standalone binary. A role
without a runtime can omit image declarations.

For a shared image define the image once in the protocol's `images` list.
Include a `dockerfile` path such as `common/image/Dockerfile` and a lock
beside it. Each consuming role declares only `"image_id": "example_runtime"`.
The build stages the union of declared worker files and image context.
Image `context` paths are relative to the image owner (role or common).
Use `shared` for repository-relative build inputs and `shared_sources` for
export-only sources. Each role supplies its own fixed entry point. Roles
may also own private images alongside a shared one within a protocol.

Defaults come from the embedded manifest, then the defaults file, then
the process environment in increasing priority. A logical image has one
override key. The API field `image_id` remains the Docker ID. Never use
either image identifier as evidence of container ownership. A v3 export
contains one archive per image and lists all consumer roles.

## Reference templates

Start from the existing role closest to your protocol's runtime model:

- **Standard TCP/UDP managed service**: `http/http_server`, `dlt645/dlt645_meter`,
  `rtp/rtp_receiver`, and `rtcp/rtcp_receiver` (host-network service container,
  saved vs. applied config, `ManagedConfig` / `ManagedVerification`, SSE logs,
  and independent verification runner).
- **Offline source-compiled native service**: `mqtt/mqtt_broker`,
  `dns/dns_server`, `iec104/iec104_server`, `iec101/iec101_slave`, and
  `mqtt_sn/mqtt_sn_gateway` (declarative `image.build_image`, vendored
  archives/patches/licenses under `image/third-party/`, and `shared/tls/` where
  TLS is used).
- **L2 bridge / host-interface managed service**: `igmp/igmp_member`,
  `mpls/mpls_icmp_echo_responder`, `profinet/profinet_target`, and
  `vxlan/vxlan_arp_responder` (uses `backend/src/shared/l2.rs`, `StartPlan`
  lifecycle hooks, `useRuntimeSnapshot`, and `invoke` actions for `runtime` and
  `interfaces`).
- **Finite active client**: `http/http_client` and `arp/arp_client` (custom
  `init` / `stop_all` hooks, per-run container, bounded attempt summaries, and
  `useAutoScroll`).
- **Multi-role protocol with a shared image**: `test_pair` (`test_pair_server`
  + `test_pair_client` sharing one protocol image and `common/` code/UI).
- **Containerless stateful fixture**: `counter/test_counter` (minimal role
  without Docker, useful for exercising framework registration and state).

## Runtime and security conventions

- **Default ports**: Choose each protocol's standard or conventional default
  port. Do not invent artificial port offsets to avoid hypothetical overlap;
  instead, implement clear `preflight` port-conflict errors so operators can
  change ports when running multiple services concurrently.
- **Docker IDs and PID isolation**: Always pass `--no-trunc` on `docker ps`
  and `docker network ls` when comparing IDs against `docker inspect`. Enforce
  private `PidMode` (`""` or `"private"`) in `matches_resource` before
  inspecting `/proc/<pid>/fd` socket inodes inside a container.
- **Fail-fast readiness**: Check container liveness and ownership first inside
  `probe()` before waiting on network handshakes or UDP packets, and avoid
  `.unwrap()` / `.expect()` in non-test runtime paths.
- **Form validation**: Put `noValidate` on `<form>` elements so role
  validators always produce localized errors; use local string drafts for
  signed/floating-point numeric inputs (see `iec104_server/Iec104ConfigForm.tsx`)
  and normalize disabled numeric fields on checkbox toggles so inactive fields
  never trap submission.

## Frontend UI and interaction standards

Reuse shared workbench primitives so new roles match existing navigation,
status semantics and log behavior without duplicating boilerplate:

- **Managed lifecycle**: Wrap managed service pages with `managedPage`
  (`shared/ManagedRoleWorkspace.tsx`) to keep draft, saved and applied config
  separate, preserve unsaved drafts across tab switches, and mount `RoleLogs`.
- **Status semantics**: Return standard role statuses (`running`, `sending`,
  `starting`, `stopping`, `checking`, `ready`, `stopped`, `error`) so
  `roleStatusDisplay` and `roleKindLabel` (`framework/role-navigation.ts`)
  render consistent sidebar indicators, active counters and header pills.
- **Logs and streaming lists**: Use `RoleLogs` (`shared/RoleLogs.tsx`) for
  service logs (200-line window, rotation limit footer, view-level clear and
  restore) and `useAutoScroll` (`shared/useAutoScroll.ts`) for any growing
  log or attempt list (sticky auto-follow by default, pause on upward scroll,
  one-click jump to latest, auto-resume when scrolled back to bottom).
- **Runtime polling and guidance**: Use `useRuntimeSnapshot` for managed
  polling and `RoleGuidance` / `guideText` for versioned protocol guidance.
  Surface explicit input limits (such as repeat count bounds) beside controls.
- **CSS ownership**: Keep role-specific selectors in the role's own `style.css`
  under `frontend/src/protocols/<protocol>/<role_id>/`. Reserve
  `frontend/src/style.css` strictly for shared workbench and `shared/` styles;
  `make check-roles` rejects single-role selectors in shared CSS.

## Validate

Run `make check-roles`, `make test`, `make test-module` and `make test-pair`.
The counter build exercises shared state without Docker. The pair build uses
two separate entry points, one image, a shared Web panel and independent
containers. It requires disposable Docker and Chrome. Set PLAYWRIGHT_MODULE
to the Playwright ESM entry and CHROME to override the browser executable.
Only test packages with a +testpair version may use PLAB_TEST_PAIR=1.
The default build excludes both fixtures.

Run `make build-ubuntu24`, `make images`, `make role-assets` and `make deb`
with the distribution binary. Before removing a role inspect remaining
image and library users. Keep any resources they still use. Remove the
unused definition when the last consumer disappears and rerun the checks.
