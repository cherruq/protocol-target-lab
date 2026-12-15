# HTTP Client

HTTP Client (`http_client`) sends HTTP and HTTPS requests from a disposable
execution container on the manager host to a
user-specified URL. Choose a method, add headers and an optional UTF-8 body, and
set the request timeout. The workbench displays the status, elapsed time,
response headers, and a bounded text or hex preview. An HTTP error status is
reported as the status returned by the target. Connection, TLS and timeout
errors are shown separately.

One workbench can run one batch at a time. The first attempt starts immediately.
The next attempt starts after the previous attempt and the configured interval.
A new tab can view and stop the same batch. Stop skips later attempts and lets
the in-flight attempt finish within its timeout. The manager's restart ends that
session's tasks. The last accepted request form is persisted with credential
header values removed. Standard package removal retains the form, and purge
removes it from the default data directory.

Use a complete `http://` or `https://` URL with a host. Encode spaces as `%20`
and supply credentials in request headers. HTTPS validates the server name and
certificate against system trust and the bundled laboratory certificate. The
target URL is reached from the worker on the manager host. Redirect responses are displayed
directly.

## Shared Web and CLI operations

Send the JSON below to `POST /api/roles/http_client/invoke`, or save it as
`request.json` and use `plabctl invoke http_client --input request.json`:

```json
{
  "operation": "send",
  "input": {
    "method": "GET",
    "base_url": "http://127.0.0.1:18090",
    "relative_url": "/ok",
    "headers": [],
    "body": "",
    "timeout_ms": 10000,
    "count": 1,
    "interval_ms": 0
  }
}
```

The base URL supplies only the scheme and authority; the relative URL supplies
the path and optional query. The workbench splits its complete URL field into
the same two fields. Use `count: 1` for a single attempt. Each accepted batch
uses one container; if the image or Docker is unavailable, the manager never
sends the requests itself.

An `accepted` response means the `send` task was admitted, not that a request
succeeded. Use `{"operation":"status","input":null}` to read limits, the saved
form and the current or most recent task. Use `{"operation":"stop","input":null}`
to stop the current task from either Web or CLI. There is no ID receipt or
history lookup. If submission times out, do not automatically retry; a later
status query cannot prove that particular submission was accepted.

`durability_unconfirmed` means the form replacement was visible but its
directory sync failed. If saving fails before replacement, admission is refused
and the previous form remains.
