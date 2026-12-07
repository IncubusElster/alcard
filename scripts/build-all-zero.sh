#!/usr/bin/env bash
# Sequential release-image build in the user's existing Alpine Distrobox.
set -euo pipefail
ROOT="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd -P)"
profile=${1:-}
case $profile in
    v5) platform=(bootctl verify-bsp) ;;
    v5-lite) platform=(verify-bsp-lite) ;;
    *) exit 2 ;;
esac
for step in audit doctor firmware-check boot-check keyboard-check \
            fonts-check fonts-gui-check shell-apk-check; do
  bash "$ROOT/build.sh" "$step"
done
for step in keys kmods firmware boot bsp "board-$profile" "${platform[@]}" keyboard fonts fonts-gui \
            hello meshterm-apk shell-apks apk-ostree apk-ostree-oci atomic-init "image-atomic-$profile"; do
  printf '\n==> Full image build: %s\n' "$step"
  bash "$ROOT/build.sh" "$step"
done
echo '==> Complete: signed APKs, raw image, manifest and SHA256 verified'
