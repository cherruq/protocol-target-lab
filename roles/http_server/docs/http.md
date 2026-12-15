# HTTP Server

The HTTP Server workspace manages one HTTP or HTTPS test service. Run it from
its compiled role `http_server` through Web or
`plabctl invoke http_server --input request.json`.

## Configuration and lifecycle

Submit `configure` with a JSON patch to save changes without applying them.
The server exposes its configured bind address and TCP port; use `start` for
an inactive service and `restart` to apply updates. `stop` stops the service
without removing the saved configuration. Check `status` to distinguish the
saved parameters, applied snapshot, and current container state.

The generated response uses a length in bytes and either a fixed repeating
pattern or random content. The generated paths are `/ok`, `/chunked`, and
`/close`. HEAD sends headers without a body. Fixed presets and HTTPS are
described in the [TLS and response guide](http-dns-tls.md).

## Evidence and logs

Use `connection` for the active endpoint while running or the saved endpoint
for the next start while stopped. Use `logs` for a bounded
log snapshot. Live log following is read-only.

Submit an independent verification against the applied service:

```json
{"operation":"verification.start","input":{"method":"ALL","path":"/ok"}}
```

Use `{"operation":"verification.status","input":null}` to read the result
and cleanup status. Acceptance is not a protocol result. Verification uses a
separate, disposable client on the same host; it does not establish cross-node
reachability. If the original target container changes or stops, a successful
individual request does not make the verification pass.

## CLI verification

HTTP Server supports `status`, `configure`, `start`, `stop`, `restart`,
`connection`, `verification.start`, and `verification.status` through this
entry point. `configure` saves a patch without applying it to the running
service; use `restart` to apply the saved settings. To verify the applied
service, submit `{"operation":"verification.start","input":{"method":"ALL","path":"/ok"}}`
and then query `verification.status` with `input: null`. An accepted
verification is not a passed verification.
