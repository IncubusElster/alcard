#!/usr/bin/env bash
# Build the packages owned by alcairn-aports in the prepared Alpine builder.
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/.." && pwd -P)
source "$ROOT/scripts/package-metadata.sh"
operation=${1:?expected check or build}
shift
[[ ($operation == build || $operation == check) && $# -gt 0 ]]
[[ $(id -u) != 0 && $(apk --print-arch) == aarch64 ]] || {
    echo 'Use the unprivileged Alpine aarch64 builder' >&2
    exit 1
}
export PATH=/usr/bin:/bin:/usr/sbin:/sbin RUSTC=/usr/bin/rustc RUSTDOC=/usr/bin/rustdoc
unset RUSTFLAGS CARGO_ENCODED_RUSTFLAGS RUSTC_WRAPPER RUSTC_WORKSPACE_WRAPPER CARGO_BUILD_TARGET
local_dir="$ROOT/.alcard-local"
export SRCDEST="${SRCDEST:-$local_dir/distfiles}"
mkdir -p "$local_dir/work" "$SRCDEST" "$local_dir/packages"
work=$(mktemp -d "$local_dir/work/alcairn-aports.XXXXXXXX")
trap 'rm -rf -- "$work"' EXIT
python3 "$ROOT/tools/prepare-aports.py" "$work" "$@"
for package; do
    recipe="$work/alcairn/$package"
    (cd "$recipe" && abuild validate)
    # Board and desktop runtime dependencies are installed in the target root.
    # The build container needs the recipe's native build dependencies.
    dependencies=$(alcard_package makedepends "$package")
    for dep in $dependencies; do
        apk info --exists "$dep" >/dev/null || { echo "Missing $package build dependency: $dep" >&2; exit 1; }
    done
    [[ $operation == build ]] || continue
    case "$package" in
        alcard-hello) profile=hello ;;
        apk-ostree-oci) profile=oci ;;
        *) profile=packages ;;
    esac
    export CARGO_HOME="$local_dir/cargo-home/$profile-aarch64-musl"
    export CARGO_TARGET_DIR="$local_dir/cargo-target/$profile-aarch64-musl"
    # Serialize writes to the shared signed index and native Cargo outputs.
    (
        flock -x 9
        abuild -C "$recipe" -P "$local_dir/packages" -f -d
        apk verify "$local_dir/packages/alcairn/aarch64/$(alcard_package filename "$package")"
    ) 9>"$local_dir/packages/.alcairn-build.lock"
done
