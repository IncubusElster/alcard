#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/.." && pwd -P)
source "$ROOT/scripts/package-metadata.sh"
[[ ${1:-build} == build && $(apk --print-arch) == aarch64 && $(id -u) != 0 ]] || {
    echo 'Use build.sh keys with the unprivileged Alpine aarch64 builder' >&2
    exit 1
}
out="$ROOT/.alcard-local/packages"
work="$ROOT/.alcard-local/work/aports/alcard/alcard-keys"
mkdir -p "$work"
recipe="$ROOT/packaging/apk/alcard-keys"
cp "$recipe/APKBUILD" "$recipe/"*.pub "$work/"
cd "$work"
REPODEST="$out" abuild -f -d
apk verify "$out/alcard/aarch64/$(alcard_package filename alcard-keys)"
