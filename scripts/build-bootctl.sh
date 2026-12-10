#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/.." && pwd -P)
source "$ROOT/scripts/package-metadata.sh"
[[ ${1:-} == build && $(apk --print-arch) == aarch64 && $(id -u) != 0 ]]
localdir="$ROOT/.alcard-local"
mkdir -p "$localdir/work" "$localdir/cache/bootctl" "$localdir/packages"
work=$(mktemp -d "$localdir/work/bootctl.XXXXXXXX")
trap 'rm -rf -- "$work"' EXIT
recipe="$work/alcard/alcard-bootctl"
mkdir -p "$recipe"
cp "$ROOT/packaging/apk/alcard-bootctl/APKBUILD" "$recipe/"
revision=$(sed -n 's/^_commit=//p' "$recipe/APKBUILD")
[[ "$revision" =~ ^[0-9a-f]{40}$ ]]
git -C "$ROOT" -c tar.umask=0022 archive --format=tar --prefix=alcard-bootctl/ \
    --output="$recipe/alcard-bootctl-$revision.tar" "$revision" -- \
    rust board/cardputer-zero/boot/dispatch.cmd LICENSE NOTICE
export ALCARD_BOOTCTL_BOARD_APK="$localdir/packages/alcard/aarch64/$(alcard_package filename alcard-board-zero-v5)"
export ALCARD_BOOTCTL_BOOT_APK="$localdir/packages/alcard/aarch64/$(alcard_package filename alcard-boot-zero)"
series=$(alcard_package alcairn-base alpine_series)
mirror="$localdir/mirrors/alpine/v$series/main/aarch64"
kernel="$mirror/linux-rpi-$(alcard_package kernel-version).apk"
if [[ -f $kernel ]]; then export ALCARD_BOOTCTL_KERNEL_APK="$kernel"; fi
export ALCARD_BOOTCTL_UBOOT_CACHE="$localdir/cache/bootctl"
export PATH=/usr/bin:/bin:/usr/sbin:/sbin RUSTC=/usr/bin/rustc RUSTDOC=/usr/bin/rustdoc
unset RUSTC_WRAPPER RUSTC_WORKSPACE_WRAPPER RUSTFLAGS CARGO_ENCODED_RUSTFLAGS CARGO_BUILD_TARGET
export CARGO_HOME="$localdir/cargo-home/packages-aarch64-musl"
(
    flock -x 9
    abuild -C "$recipe" -P "$localdir/packages" -f -d
    apk verify "$localdir/packages/alcard/aarch64/$(alcard_package filename alcard-bootctl)"
) 9>"$localdir/packages/.bootctl-build.lock"
