#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/.." && pwd -P)
source "$ROOT/scripts/package-metadata.sh"
[[ ${1:-build} == build && $(apk --print-arch) == aarch64 && $(id -u) != 0 ]] || {
    echo 'Use build.sh apk-ostree-oci with the unprivileged Alpine aarch64 builder' >&2
    exit 1
}
local_dir="$ROOT/.alcard-local"
work="$local_dir/work/aports/alcard/apk-ostree-oci"
[[ ! -L "$work" ]]
mkdir -p "$work"
source_dir="${ALCARD_APK_OSTREE_SOURCE:-$ROOT}/packaging/apk/apk-ostree-oci"
cp "$ROOT/packaging/apk/apk-ostree-oci/APKBUILD" "$work/"
cp "$source_dir"/{alcard-container.rs,encapsulate-options.patch,rustix-musl.patch} "$work/"
export PATH=/usr/bin:/bin:/usr/sbin:/sbin
export RUSTC=/usr/bin/rustc RUSTDOC=/usr/bin/rustdoc
unset RUSTC_WRAPPER RUSTC_WORKSPACE_WRAPPER CARGO_BUILD_TARGET CARGO_ENCODED_RUSTFLAGS RUSTFLAGS
export CARGO_HOME="$local_dir/cargo-home/oci-aarch64-musl"
export CARGO_TARGET_DIR="$local_dir/cargo-target/oci-aarch64-musl"
export CARGO_PROFILE_RELEASE_DEBUG=false CARGO_PROFILE_RELEASE_LTO=false
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-3}"
export SRCDEST="$local_dir/distfiles"
mkdir -p "$SRCDEST"
cd "$work"
REPODEST="$local_dir/packages" abuild
apk verify "$ROOT/.alcard-local/packages/alcard/aarch64/$(alcard_package filename apk-ostree-oci)"
