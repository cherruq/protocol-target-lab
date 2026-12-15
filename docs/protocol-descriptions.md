# Shared protocol guidance

Use `plabctl protocols` to list public role IDs. The production catalog contains
`http_server`, `http_client` and `bfd_peer`. Read any role with
`plabctl describe ROLE_ID`. The CLI and browser use the manager's
`/api/protocols/{role_id}/description` and `/api/descriptions` resources.

The CLI JSON envelope contains `ok`, `command` and `data`. The description
includes identity, sections, notes and example requests. Save a value from
`data.requests` as a JSON file and invoke it with
`plabctl invoke ROLE_ID --input request.json`. Read the example first.
An example can change the saved settings, start a service or send traffic.

For the three shipped roles, `configuration.schema` equals the result of
`plabctl schema ROLE_ID`. Services distinguish saved settings from applied
settings and include connection and verification details. HTTP Client exposes
request state and a sanitized last form. Its send input uses `base_url` and
`relative_url`. The last form holds the combined URL for editing.

Store role-specific entries in `roles/<role_id>/descriptions/zh-CN.json`.
The manager adds the role scope from its static registration. Keep shared
entries in `backend/descriptions/zh-CN.json` with explicit `role_ids`.
The manager publishes one catalog with the version and unique entry keys. The browser fetches
matching text when the version changes and keeps local edits. A description
read never starts a service, sends a target request or launches verification.
