#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
set -euo pipefail
root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd -P)
[[ $1 == build && $(apk --print-arch) == aarch64 && $(id -u) != 0 ]] || {
    echo 'Use build.sh meshterm-apk with the unprivileged Alpine aarch64 builder' >&2
    exit 1
}
work="$root/.alcard-local/work/aports/alcard/alcard-meshterm"
mkdir -p "$work"
cp "$root/packaging/apk/alcard-meshterm/APKBUILD" "$work/"
cp "$root/scripts/meshterm/"{cli,launch,foot.ini,fonts.conf,meshterm.desktop} "$work/"
cd "$work"
export SRCDEST="$root/.alcard-local/cache/meshterm"
mkdir -p "$SRCDEST"
REPODEST="$root/.alcard-local/packages" abuild -d
