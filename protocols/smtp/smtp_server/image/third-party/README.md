# SMTP dependency sources and licenses

The wheels and source distributions here were downloaded directly from public
PyPI release metadata and `files.pythonhosted.org`. Exact source URLs, versions,
and SHA-256 values are recorded in
`protocols/smtp/smtp_server/image/dependencies.lock.json`. Runtime installation
uses only the hash-locked wheels (`requirements.lock`), with no network index
or dependency resolution. No library patches are applied.

- `aiosmtpd` 1.4.6: Apache-2.0, copyright the aiosmtpd contributors; full
  license and notice in `aiosmtpd/licenses/LICENSE` and
  `aiosmtpd/licenses/NOTICE`.
- `atpublic` 9.0.0: Apache-2.0, copyright Barry Warsaw and contributors; full
  license in `atpublic/licenses/LICENSE`.
- `attrs` 26.1.0: MIT, copyright Hynek Schlawack and contributors; full license
  in `attrs/licenses/LICENSE`.

Complete upstream source distributions, wheels, license/notice files, and exact
build recipes are included in the runtime image under
`/usr/share/doc/protocol-target-lab-smtp/` and in exported role assets.
Installed `.dist-info` license files remain in `/opt/deps/` as well. Preserve
these notices when redistributing. The original project wrapper and independent
verification client are covered by the root MIT license; the base image retains
its own licenses.
