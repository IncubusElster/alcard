#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
set -euo pipefail
ROOT=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd -P)
source "$ROOT/scripts/package-metadata.sh"
[[ ${1:-} == build && $(apk --print-arch) == aarch64 && $(id -u) != 0 ]] || {
    echo 'Use build.sh meshterm-apk with the unprivileged Alpine aarch64 builder' >&2
    exit 1
}
work="$ROOT/.alcard-local/work/aports/alcard/alcard-meshterm"
mkdir -p "$work"
cp "$ROOT/packaging/apk/alcard-meshterm/APKBUILD" "$work/"
cp "$ROOT/scripts/meshterm/"{cli,launch,foot.ini,fonts.conf,meshterm.desktop} "$work/"
cd "$work"
export SRCDEST="$ROOT/.alcard-local/cache/meshterm"
mkdir -p "$SRCDEST"
REPODEST="$ROOT/.alcard-local/packages" abuild -d
apk verify "$ROOT/.alcard-local/packages/alcard/aarch64/$(alcard_package filename alcard-meshterm)"
