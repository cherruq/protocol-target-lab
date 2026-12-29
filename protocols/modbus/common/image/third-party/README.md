# Modbus dependency sources and licenses

The wheel and source distribution here were downloaded directly from public
PyPI release metadata and `files.pythonhosted.org`. Exact source URLs, version,
and SHA-256 values are recorded in
`protocols/modbus/common/image/dependencies.lock.json`. Runtime installation
uses only the hash-locked pure-Python wheel (`requirements.lock`), with no
network index or dependency resolution. No library patches are applied.

- `pymodbus` 3.17.0: BSD-3-Clause, copyright Pymodbus contributors;
  full license in `pymodbus/licenses/LICENSE`.

Complete upstream source distribution, wheel, license file, and exact build
recipes are included in the shared runtime image under
`/usr/share/doc/protocol-target-lab-modbus/` and in exported role assets.
Installed `.dist-info` license files remain in `/opt/deps/` as well. Preserve
these notices when redistributing. The original project wrappers, verification
client, active TCP client worker, and local PTY serial bridge helpers are
covered by the root MIT license; the base image retains its own licenses.
