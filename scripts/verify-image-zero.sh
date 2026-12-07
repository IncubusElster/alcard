#!/usr/bin/env bash
# Offline image inspection only: no mounting or block-device writes.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd -P)"
LOCAL="$ROOT/.alcard-local"
release=${1:-}
profile=${2:-v5}
[[ $profile == v5 || $profile == v5-lite ]] || exit 2
[[ "$release" =~ ^[0-9]+\.[0-9]+\.[0-9]+-(rc|r)[1-9][0-9]*$ ]] || {
  echo 'Expected the Atomic release ID, for example 3.25.0-r1' >&2; exit 2;
}
image="$LOCAL/images/alcard-atomic-zero-$profile-$release.img"
if [[ "$(printenv ALCARD_IMAGE_CONTAINER_ROOT || :)" != 1 ]]; then
  box="$(printenv ALCARD_BUILD_BOX || echo alcard-arm64)"
  exec podman exec --user 0 -e ALCARD_IMAGE_CONTAINER_ROOT=1 \
    "$box" /bin/bash "$ROOT/scripts/verify-image-zero.sh" "$release" "$profile"
fi
[[ -d "$LOCAL/images" ]] || { echo "ERROR: image missing: $image" >&2; exit 1; }
exec 9>"$LOCAL/images/.$(basename "$image" .img).lock"
flock -s 9
[[ -s "$image" && ! -L "$image" ]] || {
  echo "ERROR: image missing: $image" >&2; exit 1;
}
name=$(basename "$image")
digest=$(cd "$LOCAL/images" && sha256sum "$name")
[[ $(cat "$image.sha256") == "$digest" ]] || { echo "ERROR: checksum mismatch for $name" >&2; exit 1; }
for required in python3 e2fsck debugfs cpio mcopy mtype mdir sha256sum; do
  command -v "$required" >/dev/null 2>&1 || {
    echo "ERROR: missing verifier tool $required (install e2fsprogs-extra and cpio in alcard-arm64)" >&2
    exit 1
  }
done
python3 "$ROOT/tools/image-zero.py" verify "$image"
python3 "$ROOT/tools/verify-image-deep-zero.py" --image "$image" --profile "$profile" --atomic
echo "==> PASS: $release Atomic $profile image SHA256, partition structure, ext4, rootfs and initramfs"
echo '==> Does not prove first hardware boot or physical peripheral readiness'
