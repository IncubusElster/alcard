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
exec 9>"$ROOT/.alcard-local/work/publish-$profile.lock"
flock -x 9
test -s "$private"
test -s "$public"
work=$(mktemp -d "$ROOT/.alcard-local/work/publish.XXXXXXXX")
owner=
finish_publication() {
    rm -rf -- "$work"
    if [[ -n $owner ]]; then release_lease "$ROOT" "$profile" "$owner"; fi
}
trap finish_publication EXIT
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
if grep -q ' ghcr.io/' "$work/channels"; then
    case $(git -C "$ROOT" remote get-url --push origin) in
        https://github.com/IncubusElster/alcard|https://github.com/IncubusElster/alcard.git|git@github.com:IncubusElster/alcard.git) ;;
        *) echo "Publication requires the canonical Git upstream" >&2; exit 1 ;;
    esac
    source "$ROOT/scripts/publisher-lease.sh"
    owner=$(acquire_lease "$ROOT" "$profile")
fi
journal() {
    python3 - "$bundle/promotion.json" "$tag" "$digest" "$1" <<'JOURNAL'
import json, os, sys, tempfile
from pathlib import Path
file, tag, digest, phase = sys.argv[1:]
path = Path(file)
data = json.loads(path.read_bytes()) if path.exists() else {}
if tag in data and data[tag]["digest"] != digest:
    raise ValueError("Cannot resume a different manifest")
data[tag] = {"phase": phase, "digest": digest}
with tempfile.NamedTemporaryFile(dir=path.parent, delete=False, mode="w") as f:
    json.dump(data, f)
    f.flush()
    os.fsync(f.fileno())
os.replace(f.name, path)
fd = os.open(path.parent, os.O_DIRECTORY)
os.fsync(fd)
os.close(fd)
JOURNAL
}
# Prepare every immutable reference before advancing any channel.
while read -r tag repository digest commit; do
    [[ $digest =~ ^sha256:[0-9a-f]{64}$ && $commit =~ ^[0-9a-f]{64}$ ]]
    [[ $(ostree --repo="$bundle/history" rev-parse "releases/$profile/channels/$tag/alcard-shell") == "$commit" ]]
    ostree --repo="$bundle/history" sign --verify --keys-file="$ROOT/packaging/apk/alcard-keys/alcard-rc.pub" "$commit"
    ostree --repo="$bundle/history" cat "$commit" /usr/lib/apk-ostree/cosign.pub | cmp - "$public"
    src="oci:$bundle/oci:$tag"
    python3 "$ROOT/tools/oci-guard.py" "$src" "$repository" "$tag" "$version" "$digest" "$public"
    journal preparing
    skopeo copy --preserve-digests --digestfile "$work/pushed" "$src" "docker://$repository:$tag-$version"
    [[ $(cat "$work/pushed") == "$digest" ]]
    if [[ $tag == dev || $tag == stable ]]; then
        skopeo copy --preserve-digests "$src" "docker://$repository:$version"
    fi
    if ! cosign verify --key "$public" --insecure-ignore-tlog "$repository@$digest" >"$work/verified" 2>&1; then
        cosign sign -y --key "$private" --signing-config "$work/config.json" "$repository@$digest"
    fi
    cosign verify --key "$public" --insecure-ignore-tlog "$repository@$digest" >/dev/null
    if [[ -n ${ALCARD_COSIGN_BRIDGE_KEY:-} ]]; then
        cosign public-key --key "$ALCARD_COSIGN_BRIDGE_KEY" | cmp - "${ALCARD_COSIGN_BRIDGE_PUBLIC:?missing bridge public key}"
        if ! cosign verify --key "$ALCARD_COSIGN_BRIDGE_PUBLIC" --insecure-ignore-tlog "$repository@$digest" >/dev/null 2>&1; then
            cosign sign -y --key "$ALCARD_COSIGN_BRIDGE_KEY" --signing-config "$work/config.json" "$repository@$digest"
        fi
        for key in "$public" "$ALCARD_COSIGN_BRIDGE_PUBLIC"; do
            cosign verify --key "$key" --insecure-ignore-tlog "$repository@$digest" >/dev/null
        done
    fi
done < "$work/channels"
while read -r tag repository digest commit; do
    python3 "$ROOT/tools/oci-guard.py" "oci:$bundle/oci:$tag" "$repository" "$tag" "$version" "$digest" "$public" promote
    journal promoting
    skopeo copy --preserve-digests "oci:$bundle/oci:$tag" "docker://$repository:$tag"
    actual=$(skopeo inspect --raw "docker://$repository:$tag" | sha256sum)
    [[ sha256:${actual%% *} == "$digest" ]]
    journal verified
done < "$work/channels"

# A local prepare never makes a digest installable. Record only the set
# whose channel and immutable references have been verified remotely.
python3 - "$bundle" "$work/channels" <<'CATALOG'
import json, os, sys, tempfile
from pathlib import Path
path = Path(sys.argv[1]) / "oci-digests.json"
published = path.parent.parent / ".published.json"
catalog = json.loads(published.read_text()) if published.exists() else {}
for line in Path(sys.argv[2]).read_text().splitlines():
    _, _, digest, commit = line.split()
    if catalog.setdefault(commit, digest[7:]) != digest[7:]:
        raise ValueError("conflicting release record")
def record(dest, data):
    with tempfile.NamedTemporaryFile(dir=dest.parent, delete=False, mode="w") as tmp:
        json.dump(data, tmp, indent=2)
        tmp.flush()
        os.fsync(tmp.fileno())
    os.replace(tmp.name, dest)
    fd = os.open(dest.parent, os.O_DIRECTORY)
    try:
        os.fsync(fd)
    finally:
        os.close(fd)

record(published, catalog)
prior = json.loads(path.read_text()) if path.exists() else {}
for commit, digest in catalog.items():
    if prior.setdefault(commit, digest) != digest:
        raise ValueError("conflicting publication receipts")
record(path, prior)
CATALOG
