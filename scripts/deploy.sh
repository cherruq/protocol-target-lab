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

Build a fresh Ubuntu 24.04 package and replace the installed package over SSH.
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
    binary="$project_root/.local/build/ubuntu24/target/release/protocol-target-lab"
    make -C "$project_root" deb VERSION="$build_version" ARCH=amd64 PLAB_BINARY="$binary"
    if (( sync_images )); then
        make -C "$project_root" images
    fi
    exec {build_lock}>&-
fi
[[ -f $package && -r $package ]] || fail "Cannot read package: $package"
package=$(realpath -- "$package")
[[ $(dpkg-deb --field "$package" Package) == protocol-target-lab &&
   $(dpkg-deb --field "$package" Architecture) == amd64 ]] ||
    fail "Expected an amd64 Protocol Target Lab package: $package"
package_version=$(dpkg-deb --field "$package" Version)
dpkg-deb --fsys-tarfile "$package" | tar -xOf - ./usr/bin/protocol-target-lab |
    python3 -B "$project_root/scripts/roles.py" binary -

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

# The classic store reports a config ID and the containerd store can report
# a manifest ID. Compare effective runtime settings and ordered layer digests.
image_format='{{.Os}}/{{.Architecture}} {{json .Config}} {{json .RootFS.Layers}}'
read_target_images() {
    local references='' inventory image image_id platform
    for image in "${images_by_key[@]}"; do
        references+=" '$image'"
    done
    # Resolve references the same way as the manager, including aliases and digests.
    remote_sudo "if command -v docker >/dev/null; then
        $sudo_command -- docker info --format '{{.ServerVersion}}' >/dev/null || exit 1
        for image in $references; do
            if details=\$($sudo_command -- docker image inspect --format '$image_format' \"\$image\" 2>/dev/null); then
                digest=\$(printf '%s' \"\$details\" | sha256sum)
                printf '%s sha256:%s %s\n' \"\$image\" \"\${digest%% *}\" \"\${details%% *}\"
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
    local package_defaults image details image_id platform
    local -a missing=()

    package_defaults=$(dpkg-deb --fsys-tarfile "$package" | tar -xOf - ./etc/default/protocol-target-lab-roles)
    local key inventory
    inventory=$(python3 -B "$project_root/scripts/roles.py" defaults <<< "$package_defaults")
    while IFS='=' read -r key image; do
        images_by_key[$key]=$image
    done <<< "$inventory"

    read_target_images
    if (( ! sync_images )); then
        for image in "${images_by_key[@]}"; do
            [[ -n ${target_images[$image]:-} ]] || fail "Required image $image is missing on $target (--deb-only)."
        done
        return
    fi
    for image in "${images_by_key[@]}"; do
        [[ -z ${import_ids[$image]:-} ]] || continue
        if ! details=$(docker image inspect --format "$image_format" "$image" 2>/dev/null); then
            fail "Required image $image cannot be verified against a local build. Use --deb-only for preloaded images."
        fi
        platform=${details%% *}
        digest=$(printf '%s' "$details" | sha256sum)
        image_id=sha256:${digest%% *}
        [[ $image_id =~ ^sha256:[[:xdigit:]]{64}$ && $platform == linux/amd64 ]] ||
            fail "Expected a linux/amd64 runtime image: $image"
        [[ ${target_images[$image]:-} != "$image_id" ]] || continue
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

sync_runtime_images
for key in "${!images_by_key[@]}"; do
    image=${images_by_key[$key]}
    remote_sudo "$sudo_command -- docker image inspect --format '{{json .Config.Labels}}' '$image' > '$remote_inventory'"
    remote_read "cat -- '$remote_inventory'" |
        python3 -B "$project_root/scripts/check-deployment.py" --image "$key" ||
        fail "Cannot verify runtime capabilities of $image on $target."
done
scp -- "$package" "$target:$remote_package"
package_digest=$(sha256sum < "$package" | cut -d' ' -f1)
remote_read "echo '$package_digest  $remote_package' | sha256sum --check --quiet"
remote_sudo "chmod 0711 '$remote_dir' && chmod 0644 '$remote_package' &&
    $sudo_command -- apt-get -y --download-only install --reinstall '$remote_package'"
if [[ $installed_status == installed ]]; then
    remote_sudo "$sudo_command -- dpkg --remove protocol-target-lab &&
        ! systemctl is-active --quiet protocol-target-lab.service"
fi
remote_sudo "$sudo_command -- apt-get -y -o Dpkg::Options::=--force-confnew install '$remote_package' &&
    systemctl is-active --quiet protocol-target-lab.service"
deployed_package=$(remote_read "$package_query")
[[ $deployed_package == "installed $package_version" ]] ||
    fail "Expected package $package_version on $target, found $deployed_package."
# Test the API through the installed CLI. Run the checker locally so the
# deployment host does not need to install an additional JSON tool.
ready=0
for _ in {1..15}; do
    if remote_read 'systemctl is-active --quiet protocol-target-lab.service &&
        plabctl --version && plabctl --timeout 5 environment && plabctl --timeout 5 protocols' |
        python3 -B "$project_root/scripts/check-deployment.py"; then
        ready=1
        break
    fi
    sleep 2
done
(( ready )) || fail "Installed $package_version on $target but the manager or its roles are unavailable."
printf 'Deployed Protocol Target Lab %s to %s.\n' "$package_version" "$target"
