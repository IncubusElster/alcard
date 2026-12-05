#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/.." && pwd -P)
source "$ROOT/scripts/package-metadata.sh"
[[ ${1:-} == build && $(apk --print-arch) == aarch64 && $(id -u) != 0 ]]
localdir="$ROOT/.alcard-local"
work="$localdir/work/aports/alcard/alcard-bootctl"
mkdir -p "$work" "$localdir/cache/bootctl"
tmp=$(mktemp -d "$work/build.XXXXXXXX")
trap 'rm -rf -- "$tmp"' EXIT
export PATH=/usr/bin:/bin:/usr/sbin:/sbin
export RUSTC=/usr/bin/rustc RUSTDOC=/usr/bin/rustdoc
unset RUSTC_WRAPPER RUSTC_WORKSPACE_WRAPPER RUSTFLAGS CARGO_ENCODED_RUSTFLAGS CARGO_BUILD_TARGET
export CARGO_HOME="$localdir/cargo-home/packages-aarch64-musl" CARGO_TARGET_DIR="$localdir/cargo-target/bootctl-aarch64-musl"
board=alcard-board-zero-v5
uboot=$(python3 "$ROOT/tools/package_metadata.py" manifest | python3 -c 'import json,sys; print(next(p for p in json.load(sys.stdin)["packages"]["alcard-board-zero-v5"]["dependencies"] if p.startswith("u-boot-raspberrypi=")))')
upstream="$localdir/cache/bootctl/${uboot/=/-}.apk"
if [[ ! -s "$upstream" ]]; then apk fetch --recursive --output "$localdir/cache/bootctl" "$uboot"; fi
board_apk="$localdir/packages/alcard/aarch64/$(alcard_package filename "$board")"
apk verify "$upstream" "$board_apk"
mkdir "$tmp/files"
apk extract --no-chown --destination "$tmp/files" "$upstream" "$board_apk"
export SOURCE_DATE_EPOCH=0
mkimage -A arm64 -O linux -T script -C none -n 'Alcard slot dispatcher v1' \
    -d "$ROOT/board/cardputer-zero/boot/dispatch.cmd" "$tmp/dispatch.scr"
hashes=$(sha256sum "$tmp/files/usr/share/u-boot/rpi_arm64/u-boot.bin" \
    "$tmp/files/usr/share/alcard/boot/boot.scr" "$tmp/files/usr/share/alcard/boot/menu.img" \
    "$tmp/dispatch.scr" | cut -d' ' -f1)
version="$uboot $(alcard_package pin "$board")"
digest=$(printf '%s\n' "$version" "$hashes" | sha256sum | cut -d' ' -f1)
export ALCARD_BOOTCTL_MANIFEST="$version
$digest
$hashes"
cargo build --locked --release --bin alcard-bootctl --manifest-path "$ROOT/rust/Cargo.toml"
cp "$ROOT/packaging/apk/alcard-bootctl/APKBUILD" "$work/"
cp "$CARGO_TARGET_DIR/release/alcard-bootctl" "$tmp/dispatch.scr" "$work/"
printf '%s\n' "$ALCARD_BOOTCTL_MANIFEST" > "$work/bundle"
cd "$work"
abuild checksum
REPODEST="$localdir/packages" abuild -d
apk verify "$localdir/packages/alcard/aarch64/$(alcard_package filename alcard-bootctl)"
