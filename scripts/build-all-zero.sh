#!/usr/bin/env bash
# Sequential release-image build in the user's existing Alpine Distrobox.
set -euo pipefail
ROOT="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd -P)"
[[ ${1:-} == v5 ]] || { echo 'Expected standard v5' >&2; exit 2; }
for step in audit doctor firmware-check boot-check keyboard-check \
            fonts-check fonts-gui-check shell-apk-check; do
  bash "$ROOT/build.sh" "$step"
done
for step in keys kmods firmware boot bsp board-v5 bootctl verify-bsp keyboard fonts fonts-gui \
            desktop hello meshterm-apk shell-apks apk-ostree apk-ostree-oci image-atomic-v5; do
  printf '\n==> Full image build: %s\n' "$step"
  bash "$ROOT/build.sh" "$step"
done
echo '==> Complete: signed APKs, raw image, manifest and SHA256 verified'
