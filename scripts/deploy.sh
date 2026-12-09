#!/usr/bin/env bash
set -euo pipefail

project_root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
target_file="$project_root/.local/deploy-target"
target=
package=

usage() {
    cat <<'EOF'
Usage: scripts/deploy.sh [--target USER@HOST] [--deb PATH]

Install a built Protocol Target Lab package over SSH. The default target is
read from .local/deploy-target, or prompted for in a terminal when unavailable.
The default package is the highest Debian version in dist/.
EOF
}

fail() {
    printf '%s\n' "$*" >&2
    exit 1
}

while (( $# )); do
    case $1 in
        --target|--deb)
            [[ -n ${2:-} && $2 != --* ]] || fail "$1 requires a value. See --help."
            if [[ $1 == --target ]]; then
                target=$2
            else
                package=$2
            fi
            shift 2
            ;;
        -h|--help) usage; exit 0 ;;
        *) fail "Unknown argument: $1. See --help." ;;
    esac
done

if [[ -z $target && -f $target_file && -r $target_file ]]; then
    target=$(<"$target_file") || target=
fi
if [[ -z $target ]]; then
    [[ -t 0 ]] || fail 'No deployment target configured. Pass --target USER@HOST.'
    read -r -p 'SSH target (user@host): ' target || fail 'No SSH target provided.'
fi
[[ $target =~ ^[[:alnum:]_][[:alnum:]_.-]*@[[:alnum:]][[:alnum:].-]*$ ]] ||
    fail 'Expected an SSH target in user@host format. Check .local/deploy-target or pass --target.'

if [[ -z $package ]]; then
    newest_version=
    for candidate in "$project_root"/dist/protocol-target-lab_*_amd64.deb; do
        [[ -f $candidate ]] || continue
        filename=${candidate##*/}
        version=${filename#protocol-target-lab_}
        version=${version%_amd64.deb}
        dpkg --validate-version "$version" 2>/dev/null || continue
        if [[ -z $newest_version ]] || dpkg --compare-versions "$version" gt "$newest_version"; then
            package=$candidate
            newest_version=$version
        fi
    done
    [[ -n $package ]] || fail 'No built package in dist/. Run make deb or pass --deb PATH.'
fi
[[ -f $package && -r $package ]] || fail "Cannot read package: $package"
package=$(realpath -- "$package")
[[ $(dpkg-deb --field "$package" Package) == protocol-target-lab &&
   $(dpkg-deb --field "$package" Architecture) == amd64 ]] ||
    fail "Expected an amd64 Protocol Target Lab package: $package"

printf 'Deploying %s to %s\n' "$package" "$target"
remote_dir=$(ssh -nT -- "$target" 'mktemp -d /tmp/protocol-target-lab.XXXXXXXXXX')
[[ $remote_dir =~ ^/tmp/protocol-target-lab\.[[:alnum:]]{10}$ ]] ||
    fail "Unexpected staging directory returned by $target."
remote_package="$remote_dir/package.deb"

cleanup() {
    local status=$?
    if ! ssh -nT -- "$target" "rm -f -- '$remote_package' && rmdir -- '$remote_dir'"; then
        printf 'Could not clean staging directory %s on %s\n' "$remote_dir" "$target" >&2
        if (( status == 0 )); then
            status=1
        fi
    fi
    exit "$status"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

scp -- "$package" "$target:$remote_package"

ssh_options=(-nT)
sudo_command='sudo -n'
if [[ -t 0 ]]; then
    ssh_options=(-t)
    sudo_command=sudo
fi
ssh "${ssh_options[@]}" -- "$target" "chmod 0711 '$remote_dir' && chmod 0644 '$remote_package' &&
    $sudo_command -- apt-get -y -o Dpkg::Options::=--force-confold install --reinstall '$remote_package' &&
    systemctl is-active protocol-target-lab.service"
