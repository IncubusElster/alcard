#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Explicit remote publication. The service account needs registry write access.
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/.." && pwd -P)
profile=${1:?expected v5 or v5-lite}
version=${2:?expected release version}
[[ $profile == v5 || $profile == v5-lite ]]
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+-r(c)?[1-9][0-9]*$ ]]
bundle="$ROOT/.alcard-local/releases/$profile/$version"
target="$ROOT/board/cardputer-zero/targets/alcairn-alcard-$profile.json"
public=${ALCARD_COSIGN_PUBLIC_KEY:-$ROOT/.alcard-local/keys/cosign.pub}
private=${ALCARD_COSIGN_KEY:-$ROOT/.alcard-local/keys/cosign.key}
test -s "$private"
test -s "$public"
work=$(mktemp -d "$ROOT/.alcard-local/work/publish.XXXXXXXX")
trap 'rm -rf -- "$work"' EXIT
cosign signing-config create --out "$work/config.json"
cosign public-key --key "$private" | cmp - "$public"
python3 - "$target" "$bundle" "$version" > "$work/channels" <<'PY'
import hashlib, json, subprocess, sys
from pathlib import Path

target = json.loads(Path(sys.argv[1]).read_bytes())
bundle, version = Path(sys.argv[2]), sys.argv[3]
release = json.loads((bundle / "assets" / f"{target['name']}-{version}.json").read_bytes())
if release["target"] != target["name"] or release["version"] != version or not release["channels"]:
    raise ValueError("Incorrect release")
for tag, info in release["channels"].items():
    channel = target["channels"][tag]
    if channel["image"] != info["image"] or channel["branch"] != info["ref"]:
        raise ValueError("Release does not match target")
    image = channel["image"].removeprefix("registry:")
    repository, name = image.rsplit(":", 1)
    if name != tag:
        raise ValueError("Unexpected registry tag")
    raw = subprocess.check_output(["skopeo", "inspect", "--raw", f"oci:{bundle}/oci:{tag}"])
    labels = json.loads(raw)["annotations"]
    expected = {
        "ostree.commit": info["commit"],
        "org.opencontainers.image.version": version,
        "org.alcairn.target": target["name"],
        "org.alcairn.architecture": target["architecture"],
        "org.alcairn.branch": info["ref"],
    }
    if ("sha256:" + hashlib.sha256(raw).hexdigest() != info["digest"]
            or any(labels.get(k) != v for k, v in expected.items())
            or not isinstance(json.loads(labels["org.alcairn.history"]), list)):
        raise ValueError("Manifest differs from the release being signed")
    print(tag, repository, info["digest"], info["commit"])
PY
# Prepare every immutable reference before advancing any channel.
while read -r tag repository digest commit; do
    [[ $digest =~ ^sha256:[0-9a-f]{64}$ && $commit =~ ^[0-9a-f]{64}$ ]]
    [[ $(ostree --repo="$bundle/history" rev-parse "releases/$profile/channels/$tag/alcard-shell") == "$commit" ]]
    ostree --repo="$bundle/history" sign --verify --keys-file="$ROOT/packaging/apk/alcard-keys/alcard-rc.pub" "$commit"
    ostree --repo="$bundle/history" cat "$commit" /usr/lib/apk-ostree/cosign.pub | cmp - "$public"
    src="oci:$bundle/oci:$tag"
    skopeo copy --preserve-digests --digestfile "$work/pushed" "$src" "docker://$repository:$tag-$version"
    [[ $(cat "$work/pushed") == "$digest" ]]
    cosign sign -y --key "$private" --signing-config "$work/config.json" "$repository@$digest"
    cosign verify --key "$public" --insecure-ignore-tlog "$repository@$digest" >/dev/null
done < "$work/channels"
while read -r tag repository digest commit; do
    skopeo copy --preserve-digests "oci:$bundle/oci:$tag" "docker://$repository:$tag"
    actual=$(skopeo inspect --raw "docker://$repository:$tag" | sha256sum)
    [[ sha256:${actual%% *} == "$digest" ]]
done < "$work/channels"
