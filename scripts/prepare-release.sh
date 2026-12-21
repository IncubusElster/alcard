#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Prepare one board from signed APKs and a previously published release bundle.
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/.." && pwd -P)
channel=${1:?expected channel}
shift
fail() { echo "ERROR: $*" >&2; exit 1; }
[[ $# == 2 || $# == 3 ]] || fail "Usage: build.sh release-$channel VERSION PREVIOUS [v5|v5-lite]"
version=$1 previous=$2 profile=${3:-v5}
base='[0-9]+\.[0-9]+\.[0-9]+'
case "$channel" in
    dev) revision=rc ;;
    stable) revision=r ;;
    *) fail 'Unknown release channel' ;;
esac
[[ $version =~ ^$base-${revision}[1-9][0-9]*$ ]] || fail "Invalid $channel version: $version"
[[ $previous =~ ^$base-(rc|r)[1-9][0-9]*$ && $previous != "$version" ]] || fail 'Invalid previous version'
[[ $profile == v5 || $profile == v5-lite ]] || fail 'Expected v5 or v5-lite'

localdir="$ROOT/.alcard-local"
bundles="$localdir/releases/$profile"
for directory in "$localdir" "$localdir/keys" "$localdir/releases" "$bundles"; do
    [[ ! -L $directory ]] || fail "Unexpected directory symlink: $directory"
done
mkdir -p "$bundles"
mkdir -m 700 -p "$localdir/keys"
mirror="$localdir/mirrors/alpine/v${version%.*}"
if [[ -z ${ALCARD_ALPINE_REPOSITORY_BASE:-} && -d $mirror ]]; then
    export ALCARD_ALPINE_REPOSITORY_BASE="$mirror"
fi
out="$bundles/$version"
[[ ! -e $out && ! -L $out ]] || fail "Release already exists: $out"
prior="$bundles/$previous"
for file in factory/roles.tsv factory/factory.pub factory/repo/config history/config manifest.json; do
    [[ -s "$prior/$file" ]] || fail "Missing release input: $prior/$file"
done
if [[ ${ALCARD_IMAGE_CONTAINER_ROOT:-} != 1 ]]; then
    exec podman exec --user 0 -e ALCARD_IMAGE_CONTAINER_ROOT=1 \
        -e ALCARD_ALPINE_REPOSITORY_BASE -e ALCARD_APORTS_REPO -e ALCARD_ATOMIC_SIGNING_KEY \
        -e ALCARD_COSIGN_POLICY_DIR -e ALCARD_COSIGN_PUBLIC_KEY -e ALCARD_ROOT_MIB -e ALCARD_BOOT_MIB "${ALCARD_BUILD_BOX:-alcard-arm64}" \
        bash "$ROOT/scripts/prepare-release.sh" "$channel" "$version" "$previous" "$profile"
fi
[[ $(id -u) == 0 && $(apk --print-arch) == aarch64 ]] || fail 'Use the prepared Alpine aarch64 builder'
alpine=$(cat /etc/alpine-release)
[[ ${alpine%.*} == "${version%.*}" ]] || fail "Builder runs Alpine $alpine, expected series ${version%.*}"
exec 8>"$bundles/.prepare.lock"
flock -x 8
[[ ! -e $out && ! -L $out ]] || fail "Release already exists: $out"
prior_commit=$(awk -v v="$previous" '$1 == 0 && $2 == v {print $3}' "$prior/factory/roles.tsv")
[[ $prior_commit =~ ^[0-9a-f]{64}$ && $(ostree --repo="$prior/factory/repo" rev-parse "releases/$profile/alcard-shell") == "$prior_commit" ]] ||
    fail "Previous factory head differs from $profile $previous"
ostree --repo="$prior/factory/repo" sign --verify --keys-file="$prior/factory/factory.pub" "$prior_commit"

export ALCARD_COSIGN_PUBLIC_KEY=${ALCARD_COSIGN_PUBLIC_KEY:-$localdir/keys/cosign.pub}
[[ $ALCARD_COSIGN_PUBLIC_KEY == /* && -s $ALCARD_COSIGN_PUBLIC_KEY ]] || fail 'Missing public Cosign key'
openssl pkey -pubin -in "$ALCARD_COSIGN_PUBLIC_KEY" -pubout | cmp - "$ALCARD_COSIGN_PUBLIC_KEY"
export ALCARD_ATOMIC_SIGNING_KEY=${ALCARD_ATOMIC_SIGNING_KEY:-$localdir/keys/release.key}
trust="$ROOT/packaging/apk/alcard-keys/alcard-rc.pub"
[[ $ALCARD_ATOMIC_SIGNING_KEY == /* && -s $ALCARD_ATOMIC_SIGNING_KEY ]] || fail 'Missing absolute release signing key'
python3 - "$ALCARD_ATOMIC_SIGNING_KEY" "$trust" <<'PY'
import base64, sys
from pathlib import Path
secret, public = (base64.b64decode(Path(path).read_bytes().strip(), validate=True) for path in sys.argv[1:])
if len(secret) != 64 or secret[32:] != public:
    sys.exit("Signing key differs from the packaged Alcard release key")
PY
for cmd in apk-ostree skopeo zstd; do command -v "$cmd" >/dev/null || fail "Missing $cmd"; done
[[ -x /usr/libexec/apk-ostree/container ]] || fail 'Missing apk-ostree-oci helper'
stage=$(mktemp -d "$bundles/.prepare.XXXXXXXX")
trap 'if [[ -d $stage ]]; then rm -rf -- "$stage"; fi' EXIT
export ALCARD_RELEASE_STAGE=$stage ALCARD_RELEASE_VERSION=$version ALCARD_PREVIOUS_VERSION=$previous
export ALCARD_PREVIOUS_RELEASE="$prior/factory"
export ALCARD_ACTIVE_RELEASE=${version##*-} ALCARD_RESERVE_RELEASE=${previous##*-}
bash "$ROOT/scripts/build-image-zero.sh" atomic "$profile"
name="alcard-atomic-zero-$profile-$version"
(
    cd "$stage/assets"
    sha256sum -c "$name.img.sha256"
    zstd -q -T0 "$name.img" -o "$name.img.zst"
    actual=$(zstd -qdc "$name.img.zst" | sha256sum)
    [[ ${actual%% *} == "$(cut -d' ' -f1 "$name.img.sha256")" ]]
    sha256sum "$name.img.zst" > "$name.img.zst.sha256"
    rm -- "$name.img" ".$name.lock"
)
bash "$ROOT/scripts/prepare-release-oci.sh" "$stage" "$prior" "$version" "$profile" "$channel"
# Root in a keep-id builder can have a different host UID from the checkout owner.
chown -R --reference="$ROOT" "$stage"
mv -T "$stage" "$out"
echo "Prepared $channel release: $out"
