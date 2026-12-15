# Adding a compiled role

Choose a unique public `role_id` matching `^[a-z][a-z0-9]*(_[a-z0-9]+)*$`.
Use the exact ID at all three layers, including test roles. For example,
`example_peer` has the following locations.

1. In `backend/src/roles/example_peer/mod.rs`, declare a static module and
   register it in `backend/src/roles/mod.rs`. Supply identity, page key,
   description and invocation handler. Include the role manifest and its
   guidance with `include_str!`. Keep role-specific operations, validation,
   schemas, examples and Rust tests beside the handler. Store shared
   deployment state in `roles::State`. Reuse `shared::managed` and typed
   configuration and verification dispatch for managed services.
2. Put the React entry, editors, CSS and unit tests under
   `frontend/src/roles/example_peer/`. Bind it to the same key in
   `frontend/src/pages.ts`. Use PageProps, shared lifecycle controls, logs
   and polling. Preserve drafts when React Activity parks inactive views.
   Use `invokeRole` for a result and `submitRole` for acceptance.
   Report uncertain outcomes on timeout. Never resubmit automatically.
3. Add `roles/example_peer/manifest.json` and list the role in
   `roles/product.json` in registration order. Use `role_ids` for production
   and `test_role_ids` for fixtures. Paths in the role manifest are local to
   its directory. Declare worker inputs, Python unit tests, opt-in tests,
   docs and image inputs. The manager embeds this manifest. Packaging
   generates the image defaults from its keys and references. Record image capability labels and
   pin the base digest in `image/base-image.lock`. List shared build inputs
   in the product inventory. The build stages only declared inputs.
4. Add single-role guidance in `descriptions/zh-CN.json` under the role.
   Keep multi-role entries in `backend/descriptions/zh-CN.json`. Both Web
   and CLI read the manager catalog. Check each request in `describe`
   against the handler and `schema`. See [CLI operations](cli.md).
5. Run `make check-roles`, `make test` and `make test-module`. Build via
   `make build-ubuntu24`, `make images`, `make role-assets` and `make deb`.
   Check opt-in scenarios only in disposable installations. Product and
   role manifests drive build checks and delivery. The running manager
   and Web bundle use static registrations.

The URL query, API path, stored configuration and container role label
all carry the exact public ID. Keep a separate instance ID, protocol,
category, display name, image reference and executable name. Never infer
ownership by normalizing an old ID. Replacement preserves earlier private
state in its original location.

## Ownership check

An existing role change must fit inside its three directories. For a new
role, add only the static bindings and product declarations outside them.
The Rust configuration and verification enums dispatch to typed functions.
Keep parameters, timeouts, output limits, error interpretation and cleanup
policy local to the role. Keep the default Web selection in
`frontend/src/product.ts`. A shared adapter needs common semantics across
roles. System tests may exercise real roles together. Store each role's
scenarios, UI assertions and matrix implementation under its own `tests/`.
Declare the matrix path in `matrix` and bind it in `public-tests/role_cases.py`.

Declare private state in `state_files` using logical keys and unique flat
JSON filenames. The role, initialization checks and packaged purge script
use that same declaration. A normal removal preserves state. Purge removes
declared files from the current deployment's default directories and
leaves unrelated files alone. Image defaults come from the embedded manifest,
then the defaults file, then process environment in increasing priority.
Use `shared_sources` for exported inputs that the runtime image build
does not need in its context.

Run `make check-roles` for inventory and source checks. Review the diff for
role semantics that static checks cannot recognize. Any exception needs
a documented toolchain constraint or concrete compatibility cost, affected
symbols, alternatives, minimum scope, regression coverage and removal condition.

## Cross-entry fixture

Run `make test-module` with Node, Chrome and playwright-core installed.
Set `PLAYWRIGHT_MODULE` to its absolute ESM entry if it is outside Node's
search path. Set `CHROME` to override /usr/bin/google-chrome. The target builds
a separate test Web bundle and enables the Rust test-role feature. The
`test_counter` role uses integer input, its own page and shared in-memory state. Two
browser contexts and the CLI access it with Docker unavailable. The default
build excludes the counter and embeds frontend/dist.
