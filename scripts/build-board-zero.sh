#!/usr/bin/env bash
# Build a signed Cardputer Zero v5 board-profile package using existing Distrobox.
set -euo pipefail
ROOT="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd -P)"
source "$ROOT/scripts/package-metadata.sh"
LOCAL="$ROOT/.alcard-local"
OUTPUT="$LOCAL/packages"
profile="${2:-}"
case "$profile" in
    v5) pkg=alcard-board-zero-v5; config=alcard.cfg ;;
    v5-lite) pkg=alcard-board-zero-v5-lite; config=alcard-lite.cfg ;;
    *) echo "Usage: $0 [check|build] [v5|v5-lite]" >&2; exit 2 ;;
esac
RECIPE="$ROOT/packaging/apk/$pkg/APKBUILD"
WORK="$LOCAL/work/aports/alcard/$pkg"
log() { printf '==> %s\n' "$*"; }
fail() { printf 'ERROR: %s\n' "$*" >&2; exit 1; }

check_env() {
    [[ "$(apk --print-arch)" == aarch64 ]] || fail 'Requires Alpine aarch64 Distrobox'
    [[ "$(id -u)" != 0 ]] || fail 'Use unprivileged user'
    for cmd in abuild python3 apk sed tar gzip; do command -v "$cmd" >/dev/null || fail "Missing $cmd"; done
    if [[ "$profile" == v5 ]]; then
        command -v mkimage >/dev/null || fail 'Install u-boot-tools in the Alpine builder'
    fi
    apk info -e alpine-sdk >/dev/null 2>&1 || fail 'Missing alpine-sdk'
    [[ -s "$RECIPE" && -s "$ROOT/board/cardputer-zero/boot/$config" ]] ||
        fail "Missing board profile input for $pkg"
    [[ -s "$OUTPUT/alcard/aarch64/$(alcard_package filename alcard-bsp-zero)" ]] ||
        fail 'Build the current alcard-bsp-zero first: ./build.sh bsp'
    log "$pkg profile prerequisites OK"
}

build() {
    check_env
    local ver outfile
    ver=$(alcard_package pkgver "$pkg")
    outfile="$OUTPUT/alcard/aarch64/$(alcard_package filename "$pkg")"
    rm -rf -- "$WORK"
    mkdir -p -- "$WORK" "$(dirname "$outfile")"
    cp "$RECIPE" "$WORK/APKBUILD"
    local files="$WORK/inputs"
    mkdir "$files"
    cp "$ROOT/board/cardputer-zero/boot/$config" "$files/alcard.cfg"
    local inputs=(alcard.cfg)
    if [[ "$profile" == v5 ]]; then
        sed "s/@KERNEL_ABI@/$(alcard_package kernel-abi)/g" \
            "$ROOT/board/cardputer-zero/boot/boot.cmd.in" > "$files/boot.cmd"
        local panel="$files/cardputerzero,st7789v.bin"
        local menu="$ROOT/board/cardputer-zero/boot/menu"
        python3 "$ROOT/tools/mipi-dbi-firmware.py" build \
            "$ROOT/board/cardputer-zero/firmware/st7789v3.toml" "$panel"
        python3 "$menu/assets.py" "$ROOT/fonts/alcard-pixel/source/AlcardPixel-Regular.hex" \
            "$panel" "$files/assets.h"
        cp "$menu"/{menu.c,menu.ld} "$files/"
        cp "$ROOT/licenses"/{UNSCII-CC0-notice.txt,CC0-1.0.txt,GPL-2.0.txt} "$files/"
        cp "$ROOT/board/cardputer-zero/firmware/st7789v3.toml" "$files/"
        inputs+=(boot.cmd menu.c menu.ld assets.h UNSCII-CC0-notice.txt CC0-1.0.txt GPL-2.0.txt st7789v3.toml)
    fi
    tar -C "$files" --format=ustar --owner=0 --group=0 --mtime=@0 --mode=0644 \
        --transform="s|^|$pkg-$ver/|" -cf - "${inputs[@]}" | gzip -n > "$WORK/$pkg-$ver.tar.gz"
    rm -r -- "$files"
    (
        cd "$WORK"
        abuild checksum
        /bin/sh -n APKBUILD || fail 'Invalid APKBUILD'
        REPODEST="$OUTPUT" abuild -d
    )
    [[ -s "$outfile" ]] || fail "Output APK missing: $outfile"
    log "Built: ${outfile#"$ROOT"/}"
}
case "${1:-}" in
    check) check_env ;;
    build) build ;;
    *) fail "Usage: $0 [check|build] [v5|v5-lite]" ;;
esac
