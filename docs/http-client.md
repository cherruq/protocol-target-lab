# HTTP Client

HTTP Client (`http-client`) sends HTTP and HTTPS requests from the manager to a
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
target URL is reached from the manager. Redirect responses are displayed
directly.

## Management API

| Method and path | Result |
| --- | --- |
| GET `/api/clients/http-client` | Current session, limits, last form and current or most recent run |
| POST `/api/clients/http-client/runs` | Submit `request_id`, `session_id` and `form`. HTTP 202 returns the receipt |
| GET `/api/clients/http-client/runs/{id}` | Read the retained run and its results by run ID |
| POST `/api/clients/http-client/runs/{id}/stop` | Stop the identified run |
| GET `/api/clients/http-client/submissions/{request_id}` | Read a retained receipt and whether that run is available |

Create a UUID for each submission and use the session ID from the workbench.
The form contains `method`, `url`, `headers` (an array of name/value pairs),
`body`, `timeout_ms`, `count` and `interval_ms`. Use count 1 for a single request.
The current size and timing limits are returned by the GET endpoint. A busy
workbench or changed session returns HTTP 409, invalid fields return 422, and
a submission payload over the API limit returns 413.

If the POST reply was lost, query the receipt using its original request ID and
check the session ID. A retained receipt returns the original run ID, even
after newer work replaced the result. Submitting an ID whose receipt is still
retained in the same session returns that receipt. A missing receipt makes the
submission outcome unknown. Use GET alone to recover; it sends no request to
the target. A receipt with `durability_unconfirmed` still identifies an
accepted run. The form file was replaced, but its directory sync failed.
