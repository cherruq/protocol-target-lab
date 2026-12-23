#!/usr/bin/env bash
set -euo pipefail
project_root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
cd "$project_root"
version=${VERSION:-0.24.0}
architecture=${ARCH:-amd64}
[[ $architecture == amd64 ]] || { printf '%s\n' 'Phase 1 supports amd64 only.' >&2; exit 2; }
if [[ ${PLAB_TEST_PAIR:-0} == 1 && $version != *+testpair* ]]; then
    echo 'Use a dedicated +testpair package version for test-only builds.' >&2
    exit 1
fi
dpkg --validate-version "$version"
# Packaging is offline and must not silently ship stale/missing legal notices.
if ! sha256sum --check --quiet third-party/license-inputs.sha256; then
    printf '%s\n' 'Third-party notices are missing or stale. Prepare dependencies, run make licenses, and review the inventory.' >&2
    exit 1
fi
binary=${PLAB_BINARY:-${BINARY:-$project_root/target/release/protocol-target-lab}}
binary=$(realpath "$binary")
[[ -x $binary ]] || { printf '%s\n' "Missing executable: $binary. Run make build or set PLAB_BINARY." >&2; exit 1; }
for tool in readelf dpkg-shlibdeps dpkg-deb; do command -v "$tool" > /dev/null; done
readelf -h "$binary" | grep -q 'Advanced Micro Devices X86-64' || { printf '%s\n' 'The manager binary must target Linux amd64.' >&2; exit 1; }
python3 -B scripts/roles.py binary "$binary"
max_glibc=$(readelf --version-info "$binary" | grep -oE 'GLIBC_[0-9][0-9.]*' | sed 's/GLIBC_//' | sort -Vu | tail -n 1)
if [[ -n $max_glibc ]] && ! dpkg --compare-versions "$max_glibc" le 2.39; then
    printf '%s\n' "Binary requires glibc $max_glibc; Ubuntu 24.04 provides 2.39. Build on the supported baseline and set PLAB_BINARY." >&2
    exit 1
fi
mkdir -p build dist
stage=$(mktemp -d "$project_root/build/deb.XXXXXX")
trap 'rm -rf -- "$stage"' EXIT
mkdir -p "$stage/debian"
cat > "$stage/debian/control" <<'CONTROL'
Source: protocol-target-lab
Section: net
Priority: optional
Maintainer: Protocol Target Lab contributors <maintainers@example.invalid>

Package: protocol-target-lab
Architecture: amd64
Description: Local protocol target management service
CONTROL
mkdir -p "$stage/root/DEBIAN" "$stage/root/usr/bin" "$stage/root/usr/lib/systemd/system" \
    "$stage/root/etc/default" "$stage/root/usr/share/doc/protocol-target-lab/docs"
install -m 0755 "$binary" "$stage/root/usr/bin/protocol-target-lab"
ln -s protocol-target-lab "$stage/root/usr/bin/plabctl"
install -m 0644 packaging/debian/protocol-target-lab.service "$stage/root/usr/lib/systemd/system/"
defaults="$stage/root/etc/default/protocol-target-lab-roles"
python3 -B scripts/roles.py render-defaults > "$defaults"
chmod 0644 "$defaults"
install -m 0644 README.md LICENSE THIRD_PARTY_NOTICES THIRD_PARTY_LICENSES.txt "$stage/root/usr/share/doc/protocol-target-lab/"
install -m 0644 third-party/licenses.json "$stage/root/usr/share/doc/protocol-target-lab/third-party-licenses.json"
# Keep notices alongside the optional standalone binary distribution as well.
install -m 0644 LICENSE THIRD_PARTY_NOTICES THIRD_PARTY_LICENSES.txt "$project_root/dist/"
install -m 0644 third-party/licenses.json "$project_root/dist/third-party-licenses.json"
documents=$(python3 -B scripts/roles.py docs)
python3 -B scripts/roles.py product > "$stage/root/usr/share/doc/protocol-target-lab/product.json"
while IFS= read -r file; do
    install -Dm 0644 "$file" "$stage/root/usr/share/doc/protocol-target-lab/$file"
done <<< "$documents"
helpers=$(python3 -B scripts/roles.py helpers)
extra_depends=""
if [[ -n $helpers ]]; then
    mkdir -p "$stage/root/usr/libexec/protocol-target-lab"
    while IFS= read -r helper; do
        [[ -n $helper ]] || continue
        install -m 0755 "$helper" "$stage/root/usr/libexec/protocol-target-lab/$(basename -- "$helper")"
        if [[ $helper == *.py && $extra_depends != *", python3"* ]]; then
            extra_depends+=", python3"
        fi
    done <<< "$helpers"
fi
for script in postinst prerm; do install -m 0755 "packaging/debian/$script" "$stage/root/DEBIAN/$script"; done
python3 -B scripts/roles.py render-postrm > "$stage/root/DEBIAN/postrm"
chmod 0755 "$stage/root/DEBIAN/postrm"
shlibs=$(cd "$stage" && dpkg-shlibdeps -O -e"$stage/root/usr/bin/protocol-target-lab")
shlibs=${shlibs#shlibs:Depends=}
# Reject an unexpanded debhelper placeholder rather than shipping it literally.
# shellcheck disable=SC2016
[[ -n $shlibs && $shlibs != *'${'* ]] || { printf '%s\n' 'Could not resolve native library dependencies.' >&2; exit 1; }
published_roles=$(python3 -B scripts/roles.py roles)
cat > "$stage/root/DEBIAN/control" <<CONTROL
Package: protocol-target-lab
Version: $version
Section: net
Priority: optional
Architecture: $architecture
Maintainer: Protocol Target Lab contributors <maintainers@example.invalid>
Depends: $shlibs, ca-certificates, docker.io, systemd, init-system-helpers, iproute2${extra_depends}
Description: Native protocol test target management service
 Rust management service with an embedded Web UI for published protocol roles
 ($published_roles). Provides configuration, lifecycle, live logs and disposable
 container execution.
CONTROL
printf '%s\n' '/etc/default/protocol-target-lab-roles' > "$stage/root/DEBIAN/conffiles"
(cd "$stage/root" && find usr etc -type f -print0 | sort -z | xargs -0 md5sum) > "$stage/root/DEBIAN/md5sums"
output="$project_root/dist/protocol-target-lab_${version}_${architecture}.deb"
dpkg-deb --build --root-owner-group "$stage/root" "$output"
(cd "$project_root/dist" && sha256sum "$(basename -- "$output")") > "$output.sha256"
printf '%s\n' "Built $output" "Native dependencies: $shlibs"
