#!/usr/bin/env bash
set -euo pipefail

project_root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
target_file="$project_root/.local/deploy-target"
target=
package=
sync_images=1

usage() {
    cat <<'HELP'
Usage: scripts/deploy.sh [--target USER@HOST] [--deb PATH] [--deb-only]

Build a fresh Ubuntu 24.04 package from this checkout and deploy it over SSH.
Use --deb to deploy an explicit package without rebuilding.
Missing runtime images are transferred from local Docker before installation.
Use --deb-only when runtime images are managed separately.
The default SSH target is read from .local/deploy-target or prompted for.
HELP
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
        --deb-only) sync_images=0; shift ;;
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
    base_version=$(awk -F'"' '/^version[[:space:]]*=/ {print $2; exit}' "$project_root/Cargo.toml")
    revision=$(git -C "$project_root" rev-parse --short HEAD)
    if [[ -n $(git -C "$project_root" status --porcelain --untracked-files=no) ]]; then
        revision+=.dirty
    fi
    mkdir -p "$project_root/.local"
    exec {build_lock}>"$project_root/.local/deploy-build.lock"
    flock "$build_lock"
    make -C "$project_root" build-ubuntu24
    build_version="$base_version+git.snapshot.$(date +%Y%m%d%H%M%S).$revision"
    package="$project_root/dist/protocol-target-lab_${build_version}_amd64.deb"
    make -C "$project_root" deb VERSION="$build_version" ARCH=amd64 \
        PLAB_BINARY="$project_root/.local/build/ubuntu24/target/release/protocol-target-lab"
    exec {build_lock}>&-
fi
[[ -f $package && -r $package ]] || fail "Cannot read package: $package"
package=$(realpath -- "$package")
[[ $(dpkg-deb --field "$package" Package) == protocol-target-lab &&
   $(dpkg-deb --field "$package" Architecture) == amd64 ]] ||
    fail "Expected an amd64 Protocol Target Lab package: $package"
package_version=$(dpkg-deb --field "$package" Version)

ssh_options=(-nT)
sudo_command='sudo -n'
if [[ -t 0 ]]; then
    ssh_options=(-t)
    sudo_command=sudo
fi

# Keep SSH reads independent of sudo's terminal and password prompts.
remote_read() {
    ssh -nT -- "$target" "$1"
}

remote_sudo() {
    ssh "${ssh_options[@]}" -- "$target" "$1"
}

# shellcheck disable=SC2016
package_query='dpkg-query -W -f="\${db:Status-Status} \${Version}" protocol-target-lab'
installed_package=$(remote_read "$package_query"' 2>/dev/null || test "$?" -eq 1')
read -r installed_status installed_version <<< "$installed_package"
if [[ $installed_status == installed ]] && dpkg --compare-versions "$package_version" lt "$installed_version"; then
    fail "Package $package_version is older than $installed_version on $target."
fi

printf 'Deploying %s to %s\n' "$package" "$target"
remote_dir=$(remote_read 'mktemp -d /tmp/protocol-target-lab.XXXXXXXXXX')
[[ $remote_dir =~ ^/tmp/protocol-target-lab\.[[:alnum:]]{10}$ ]] ||
    fail "Unexpected staging directory returned by $target."
remote_package="$remote_dir/package.deb"
remote_archive="$remote_dir/images.tar.gz"
remote_inventory="$remote_dir/images"

cleanup() {
    local status=$?
    if ! remote_read "rm -f -- '$remote_package' '$remote_archive' '$remote_inventory' && rmdir -- '$remote_dir'"; then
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

declare -A images_by_key=() target_images=() import_ids=()

read_image_defaults() {
    local line key image
    local assignment='^[[:space:]]*(PLAB_[A-Z0-9_]+_IMAGE)[[:space:]]*=[[:space:]]*(.*)$'
    while IFS= read -r line || [[ -n $line ]]; do
        [[ $line =~ $assignment ]] || continue
        key=${BASH_REMATCH[1]}
        image=${BASH_REMATCH[2]}
        image=${image%"${image##*[![:space:]]}"}
        case $image in
            \"*\") image=${image:1:-1} ;;
            \'*\') image=${image:1:-1} ;;
        esac
        [[ $image =~ ^[[:alnum:]][[:alnum:]_.:/@-]*$ ]] ||
            fail "Invalid image reference in $key: $image"
        images_by_key[$key]=$image
    done
}

read_target_images() {
    local references='' inventory image image_id platform
    for image in "${images_by_key[@]}"; do
        references+=" '$image'"
    done
    # Resolve references the same way as the manager, including aliases and digests.
    remote_sudo "if command -v docker >/dev/null; then
        $sudo_command -- docker info --format '{{.ServerVersion}}' >/dev/null || exit 1
        for image in $references; do
            if details=\$($sudo_command -- docker image inspect --format '{{.Id}} {{.Os}}/{{.Architecture}}' \"\$image\" 2>/dev/null); then
                printf '%s %s\n' \"\$image\" \"\$details\"
            fi
        done
    fi > '$remote_inventory'"
    inventory=$(remote_read "cat -- '$remote_inventory'")
    target_images=()
    while read -r image image_id platform; do
        [[ -n $image ]] || continue
        [[ $image_id =~ ^sha256:[[:xdigit:]]{64}$ && $platform == linux/amd64 ]] ||
            fail "Expected a linux/amd64 runtime image on $target: $image"
        target_images[$image]=$image_id
    done <<< "$inventory"
}

sync_runtime_images() {
    local package_defaults retained_defaults image details image_id platform
    local -a missing=()

    package_defaults=$(dpkg-deb --fsys-tarfile "$package" | tar -xOf - ./etc/default/protocol-target-lab)
    read_image_defaults <<< "$package_defaults"
    (( ${#images_by_key[@]} )) || fail 'No runtime image settings found in the package.'
    # APT keeps a modified conffile under --force-confold. Reuse its image overrides.
    # shellcheck disable=SC2016
    retained_defaults=$(remote_read '
        defaults=/etc/default/protocol-target-lab
        if test -f "$defaults"; then
            installed=$(dpkg-query -W -f="\${Conffiles}" protocol-target-lab 2>/dev/null |
                awk -v path="$defaults" '\''$1 == path {print $2}'\'')
            current=$(md5sum -- "$defaults") || exit 1
            if test "${current%% *}" != "$installed"; then cat -- "$defaults"; fi
        fi')
    read_image_defaults <<< "$retained_defaults"

    read_target_images
    for image in "${images_by_key[@]}"; do
        [[ -z ${target_images[$image]:-} && -z ${import_ids[$image]:-} ]] || continue
        details=$(docker image inspect --format '{{.Id}} {{.Os}}/{{.Architecture}}' "$image") ||
            fail "Required image $image is absent on $target and unavailable in local Docker."
        read -r image_id platform <<< "$details"
        [[ $image_id =~ ^sha256:[[:xdigit:]]{64}$ && $platform == linux/amd64 ]] ||
            fail "Expected a linux/amd64 runtime image: $image"
        import_ids[$image]=$image_id
        missing+=("$image")
    done
    if (( ${#missing[@]} == 0 )); then
        printf 'Runtime images are already present on %s.\n' "$target"
        return
    fi

    printf 'Transferring runtime image %s\n' "${missing[@]}"
    docker save "${missing[@]}" | gzip -1 | ssh -T -- "$target" "cat > '$remote_archive'"
    remote_sudo "if ! command -v docker >/dev/null; then
        $sudo_command -- apt-get -y install docker.io || exit 1
    fi
    $sudo_command -- docker load --input '$remote_archive'"
    read_target_images
    for image in "${missing[@]}"; do
        [[ ${target_images[$image]:-} == "${import_ids[$image]}" ]] ||
            fail "Image $image on $target does not match the transferred image."
    done
    for image in "${images_by_key[@]}"; do
        [[ -n ${target_images[$image]:-} ]] || fail "Required image $image is missing on $target."
    done
}

if (( sync_images )); then
    sync_runtime_images
fi
scp -- "$package" "$target:$remote_package"
remote_sudo "chmod 0711 '$remote_dir' && chmod 0644 '$remote_package' &&
    $sudo_command -- apt-get -y -o Dpkg::Options::=--force-confold install --reinstall '$remote_package' &&
    systemctl is-active protocol-target-lab.service"
deployed_package=$(remote_read "$package_query")
[[ $deployed_package == "installed $package_version" ]] ||
    fail "Expected package $package_version on $target, found $deployed_package."
printf 'Deployed Protocol Target Lab %s to %s.\n' "$package_version" "$target"
