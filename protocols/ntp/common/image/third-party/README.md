# NTP/SNTP third-party corresponding sources and licenses

This shared runtime image bundles two unmodified upstream open-source
components, both verified by SHA-256 and built/installed completely offline:

1. **chrony 4.9** (`GPL-2.0-only`)
   - Upstream archive: `https://chrony-project.org/releases/chrony-4.9.tar.gz`
   - Local file: `chrony/chrony-4.9.tar.gz`
   - SHA-256: `4924c6f530105bcd5b9e9e33c48a2ae1bfd889222c8480bc41601110efc864d0`
   - Full license text: `chrony/COPYING`
   - No source patches are applied. `chronyd` is compiled offline in the
     `build.Dockerfile` stage (`protocol-target-lab/ntp-build:4.9`) with
     minimal IPv4 UDP server flags (`-CMDMON -REFCLOCK -RTC -PRIVDROP
     -SCFILTER -SIGND -NTS -READLINE -SECHASH -IPV6`) and always launched with
     `-d -x -U` so it never adjusts the host kernel clock.

2. **ntplib 0.4.0** (`MIT`)
   - Wheel: `ntplib/ntplib-0.4.0-py2.py3-none-any.whl`
     (`8d27375329ed7ff38755f7b6d4658b28edc147cadf40338a63a0da8133469d60`)
   - Source archive: `ntplib/ntplib-0.4.0.tar.gz`
     (`899d8fb5f8c2555213aea95efca02934c7343df6ace9d7628a5176b176906267`)
   - Full license text: `ntplib/LICENSE`
   - Installed offline via `pip install --no-index --no-deps --require-hashes`
     using `requirements.lock`.

Complete corresponding sources, licenses, lockfiles, and Dockerfiles are
embedded inside the shared runtime image under
`/usr/share/doc/protocol-target-lab-ntp/` and exported with `make role-assets`.
Preserve these notices and corresponding sources when redistributing the image.
The project's original Python supervisor, verification client, and active client
wrappers are distributed under the root MIT license (`LICENSE-wrapper`); this
does not relicense chrony or base-image Debian/CPython packages.
