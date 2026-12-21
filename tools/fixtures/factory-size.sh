#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
set -euo pipefail
source_repo=$(realpath "$1/repo")
key=$(realpath "$1/factory.pub")
dest=$2
profile=$3
branch=releases/$profile/alcard-shell
old=$(ostree --repo="$source_repo" log "$branch" | grep -c '^commit ')
((old>2))
bash "$(dirname "$0")/../../scripts/factory-repo.sh" "$source_repo" "$dest" "$profile" "$key"
repo=(ostree --repo="$dest")
[[ $("${repo[@]}" log "$branch" | grep -c '^commit ') == "$old" ]]
for role in 0 1; do
    name="alcard/$profile/$role"
    "${repo[@]}" sign --verify --keys-file="$key" "$name"
    "${repo[@]}" cat "$name" /usr/lib/os-release
done
"${repo[@]}" fsck
du -sbl "$source_repo" "$dest"
test "$(du -sb "$dest" | cut -f1)" -lt "$(du -sb "$source_repo" | cut -f1)"
