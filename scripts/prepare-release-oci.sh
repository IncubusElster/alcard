#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Operate exclusively on this release's private staging directory.
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/.." && pwd -P)
stage=$1 prior=$2 version=$3 profile=$4 channel=$5
[[ ${ALCARD_RELEASE_STAGE:?expected release staging directory} == "$stage" &&
   $(dirname "$(realpath -e "$stage")") == "$ROOT/.alcard-local/releases/$profile" &&
   ${stage##*/} == .prepare.* ]]
series=${version%.*}
trust="$ROOT/packaging/apk/alcard-keys/alcard-rc.pub"
target="$ROOT/board/cardputer-zero/targets/alcairn-alcard-$profile.json"
repo="$stage/history"
cp -a --reflink=auto "$prior/history" "$repo"
store=(ostree --repo="$repo")
source_commit=$(awk -v v="$version" '$1 == 0 && $2 == v {print $3}' "$stage/factory/roles.tsv")
[[ $source_commit =~ ^[0-9a-f]{64}$ ]]
ostree --repo="$stage/factory/repo" sign --verify --keys-file="$trust" "$source_commit"
"${store[@]}" pull-local "$stage/factory/repo" "$source_commit"
"${store[@]}" refs --create="builds/$version" "$source_commit"
base="releases/$profile"
channels=("$channel")
if [[ $channel == stable ]]; then channels+=("$series"); fi
refs=("$base/alpine-$series/alcard-shell")
for tag in "${channels[@]}"; do refs+=("$base/channels/$tag/alcard-shell"); done
for dest in "${refs[@]}"; do
    if "${store[@]}" rev-parse "$dest" >/dev/null 2>&1; then
        "${store[@]}" sign --verify --keys-file="$trust" "$dest"
    fi
done
apk-ostree compose publish "$repo" "$base/alpine-$series/alcard-shell" "builds/$version" "$ALCARD_ATOMIC_SIGNING_KEY"
name="alcard-atomic-zero-$profile-$version"
revision=$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["identity"]["source"]["commit"])' "$stage/assets/$name.json")
cold="$stage/cold"
ostree --repo="$cold" init --mode=bare
ostree --repo="$cold" remote add --no-gpg-verify --sign-verify="ed25519=file:$trust" alcard-rc file:///
catalog="$stage/oci-digests.json"
# A stable build may have been prepared before the dev channel was
# promoted. Merge later verified receipts for this board as well.
python3 - "$prior/oci-digests.json" "$(dirname "$stage")/.published.json" >"$catalog" <<'PRIOR'
import json, sys
from pathlib import Path
records = {}
for path in map(Path, sys.argv[1:]):
    if path.is_file():
        for commit, digest in json.loads(path.read_text()).items():
            if records.setdefault(commit, digest) != digest:
                raise ValueError("conflicting publication receipts")
json.dump(records, sys.stdout)
PRIOR
device=$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["name"])' "$target")
for tag in "${channels[@]}"; do
    ref="$base/channels/$tag/alcard-shell"
    # A maintenance release can advance its series while stable tracks a newer series.
    if [[ $tag == stable && $("${store[@]}" show --print-metadata-key=version "$ref") != "'$version'" ]]; then
        continue
    fi
    [[ $("${store[@]}" show --print-metadata-key=version "$ref") == "'$version'" ]]
    "${store[@]}" sign --verify --keys-file="$trust" "$ref"
    history=$(python3 "$ROOT/tools/oci-history.py" "$repo" "$ref" "$trust" "$catalog")
    layout="oci:$stage/export:$tag"
    apk-ostree compose build-chunked-oci "$repo" "$ref" "$layout" \
        --previous-build-manifest "$prior/manifest.json" \
        --label "org.alcairn.target=$device" --label org.alcairn.architecture=aarch64 \
        --label "org.alcairn.branch=$ref" --label "org.alcairn.history=$history" \
        --label org.opencontainers.image.source=https://github.com/IncubusElster/alcard \
        --label "org.opencontainers.image.revision=$revision" --label "org.opencontainers.image.version=$version"
    skopeo copy --preserve-digests "$layout" "oci:$stage/oci:$tag"
    /usr/libexec/apk-ostree/container container unencapsulate --repo="$cold" --write-ref=imported \
        "ostree-remote-image:alcard-rc:oci:$stage/oci:$tag"
    [[ $(ostree --repo="$cold" rev-parse imported) == "$("${store[@]}" rev-parse "$ref")" ]]
    ostree --repo="$cold" cat imported /usr/lib/apk-ostree/cosign.pub | cmp - "$ALCARD_COSIGN_PUBLIC_KEY"
    ostree --repo="$cold" cat imported /usr/lib/apk-ostree/target.json | cmp - "$target"
    if [[ ! -e $stage/manifest.json ]]; then
        skopeo copy --preserve-digests "$layout" "oci:$stage/oci:$version"
        skopeo inspect --raw "oci:$stage/oci:$version" > "$stage/manifest.json"
    fi
    rm -rf -- "$stage/export"
done
test -s "$stage/manifest.json"
"${store[@]}" summary --update
python3 - "$stage" "$target" "$version" "$name" "$revision" <<'MANIFEST'
import json
import subprocess
import sys
from pathlib import Path

stage, target_file = map(Path, sys.argv[1:3])
version, image, revision = sys.argv[3:]
target = json.loads(target_file.read_bytes())
index = json.loads((stage / "oci/index.json").read_bytes())
tags = {item["annotations"]["org.opencontainers.image.ref.name"]: item["digest"]
        for item in index["manifests"]}
channels = {}
for tag, description in target["channels"].items():
    if tag in tags:
        ref = description["branch"]
        commit = subprocess.check_output(
            ["ostree", f"--repo={stage}/history", "rev-parse", ref], text=True).strip()
        channels[tag] = {"image": description["image"], "digest": tags[tag], "ref": ref, "commit": commit}
assets = stage / "assets"
release = {"version": version, "target": target["name"], "source_commit": revision,
           "oci_digest": tags[version], "channels": channels, "factory_image": image + ".img.zst",
           "factory_sha256": (assets / (image + ".img.zst.sha256")).read_text().split()[0]}
(assets / f"{target['name']}-{version}.json").write_text(json.dumps(release, indent=2) + "\n")
MANIFEST
rm -rf -- "$cold"
