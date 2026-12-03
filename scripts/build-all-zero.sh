#!/usr/bin/env bash
# Sequential release-image build in the user's existing Alpine Distrobox.
set -euo pipefail
ROOT="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd -P)"
case "${1:-}" in
  v5) board="board-v5"; bsp="verify-bsp"; image="image-v5"; verify="image-verify-v5" ;;
  v5-lite) board="board-v5-lite"; bsp="verify-bsp-lite"; image="image-v5-lite"; verify="image-verify-lite" ;;
  *) echo 'Usage: build-all-zero.sh v5|v5-lite' >&2; exit 2 ;;
esac
for step in audit doctor firmware-check boot-check keyboard-check \
            fonts-check fonts-gui-check shell-apk-check; do
  bash "$ROOT/build.sh" "$step"
done
for step in keys kmods firmware boot bsp "$board" "$bsp" keyboard fonts fonts-gui \
            desktop hello meshterm-apk shell-apks "$image" "$verify"; do
  printf '\n==> Full image build: %s\n' "$step"
  bash "$ROOT/build.sh" "$step"
done
echo '==> Complete: signed APKs, raw image, manifest and SHA256 verified'
