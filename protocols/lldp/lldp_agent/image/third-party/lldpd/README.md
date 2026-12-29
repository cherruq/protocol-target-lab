# lldpd 1.0.23 corresponding source

The unmodified upstream release archive `lldpd-1.0.23.tar.gz` comes from
https://github.com/lldpd/lldpd/releases/download/1.0.23/lldpd-1.0.23.tar.gz .
Its SHA-256 is `e30284aa015d518345b67e7d1eae3aa22de7bad10550e760010a104fd77675aa`.
Copyright (c) 2008-2026 Vincent Bernat and lldpd contributors (ISC license;
complete text reproduced as `LICENSE`). The release archive bundles libevent
under the 3-clause BSD license (complete text reproduced as `LIBEVENT-LICENSE`).

No lldpd source patches are applied. The exact offline configure/build flags
and installation steps are in `protocols/lldp/lldp_agent/image/Dockerfile`;
the compiler preparation recipe is `protocols/lldp/lldp_agent/image/build.Dockerfile`
and locked input hashes are in `protocols/lldp/lldp_agent/image/dependencies.lock.json`.
`make fetch-deps` (or `python3 -B scripts/roles.py build-builders lldp_agent`)
prepares the builder image online; `make images ROLE=lldp_agent` compiles
`lldpd` and `lldpcli` without network access (`--network=none`).

The runtime image embeds this directory and the build recipes under
`/usr/share/doc/protocol-target-lab-lldp/`. The Python supervisor, wire codec,
and verification peer are original project code under the repository MIT
license; this does not relicense lldpd, embedded libevent, or Debian/Python
base-image components.
