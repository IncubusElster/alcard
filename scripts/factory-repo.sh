#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Retain signed ancestry, but only ship the payloads of the two card roles.
set -euo pipefail
source_repo=$(realpath -e "$1")
dest=$2 profile=$3 key=$(realpath -e "$4")
[[ ! -e "$dest" && ( $profile == v5 || $profile == v5-lite ) ]]
branch=releases/$profile/alcard-shell
repo=(ostree --repo="$dest")
"${repo[@]}" init --mode=archive
"${repo[@]}" remote add --no-gpg-verify --sign-verify="ed25519=file:$key" seed "file://$source_repo"
"${repo[@]}" pull --commit-metadata-only --depth=-1 seed "$branch"
active=$(ostree --repo="$source_repo" rev-parse "$branch")
reserve=$(ostree --repo="$source_repo" rev-parse "alcard/$profile/1")
"${repo[@]}" pull-local "$source_repo" "$active" "$reserve"
"${repo[@]}" refs --create="alcard/$profile/0" "$active"
"${repo[@]}" refs --create="alcard/$profile/1" "$reserve"
"${repo[@]}" refs --delete "seed:$branch"
"${repo[@]}" remote delete seed
"${repo[@]}" refs --force --create="$branch" "$active"
[[ $("${repo[@]}" rev-parse "$branch^") == "$reserve" ]]
"${repo[@]}" summary --update
