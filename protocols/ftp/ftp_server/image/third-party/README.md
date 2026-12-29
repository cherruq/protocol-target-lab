# FTP dependency sources and licenses

The wheels and source distributions here were downloaded directly from public
PyPI release metadata and `files.pythonhosted.org`. Exact source URLs, versions,
and SHA-256 values are recorded in
`protocols/ftp/ftp_server/image/dependencies.lock.json`. Runtime installation
uses only hash-locked packages (`build-requirements.lock` for offline PEP 517
build-stage `setuptools`, and `requirements.lock` for runtime dependencies into
`/opt/deps`), with no network index or dependency resolution. `setuptools` is
used strictly during the build stage to install `pyftpdlib`'s upstream source
distribution offline and is not installed into `/opt/deps` in the runtime image.
No library patches are applied.

- `pyftpdlib` 2.2.0: MIT, copyright Giampaolo Rodola'; full license in
  `pyftpdlib/licenses/LICENSE`.
- `pyasyncore` 1.0.5: Python-2.0 (PSF-2.0), copyright Python Software
  Foundation and contributors; full license in `pyasyncore/licenses/LICENSE`.
- `pyasynchat` 1.0.5: Python-2.0 (PSF-2.0), copyright Python Software
  Foundation and contributors; full license in `pyasynchat/licenses/LICENSE`.
- `setuptools` 84.2.1 (build-time only): MIT, copyright Jason R. Coombs and
  contributors; full license in `setuptools/licenses/LICENSE`.

Complete upstream source distributions, wheels, license files, and exact build
recipes are included in the runtime image under
`/usr/share/doc/protocol-target-lab-ftp/` and in exported role assets.
Installed `.dist-info` license files remain in `/opt/deps/` as well. Preserve
these notices when redistributing. The original project wrapper and independent
verification client are covered by the root MIT license; the base image retains
its own licenses.
