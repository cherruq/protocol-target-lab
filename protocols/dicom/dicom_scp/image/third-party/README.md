# DICOM dependency sources and licenses

The wheels and source distributions here were downloaded directly from public
PyPI release metadata and `files.pythonhosted.org`. Exact source URLs, versions,
and SHA-256 values are recorded in
`protocols/dicom/dicom_scp/image/dependencies.lock.json`. Runtime installation
uses only the hash-locked pure-Python wheels (`requirements.lock`), with no
network index or dependency resolution. No library patches are applied.

- `pynetdicom` 3.0.4: MIT, copyright Patrice Munger and pynetdicom contributors;
  full license in `pynetdicom/licenses/LICENCE`.
- `pydicom` 3.0.2: MIT (with private dictionary portions derived from GDCM under
  BSD-3-Clause), copyright Darcy Mason and pydicom contributors; full license
  and GDCM notice in `pydicom/licenses/LICENSE`.

Complete upstream source distributions, wheels, license files, and exact build
recipes are included in the runtime image under
`/usr/share/doc/protocol-target-lab-dicom/` and in exported role assets.
Installed `.dist-info` license files remain in `/opt/deps/` as well. Preserve
these notices when redistributing. The original project wrapper and independent
verification client are covered by the root MIT license; the base image retains
its own licenses.
