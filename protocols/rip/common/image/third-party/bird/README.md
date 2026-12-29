# BIRD 2.20.1 Third-Party Provenance

- Upstream project: BIRD Internet Routing Daemon (<https://bird.nic.cz/>)
- Version: `2.20.1`
- Release archive: `bird-2.20.1.tar.gz`
- Upstream URL: `https://bird.nic.cz/download/bird-2.20.1.tar.gz`
- SHA-256: `553dca02a9b324e3787b1d71334896d7f4afe00dad4c758c401a532bb3e86be2`
- License: GNU General Public License v2.0 or later (`GPL-2.0-or-later`, full text in `COPYING`)
- Patches applied: none (unmodified upstream tarball)
- Offline configure/build flags: `./configure --prefix=/usr/local --with-protocols=rip,static --disable-client`
- Kernel routing table isolation: `protocol kernel` is never configured, so `bird` never modifies container or host kernel routing tables.
