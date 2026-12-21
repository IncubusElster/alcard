#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
git init -q --bare "$tmp/remote"
for name in one two; do
    git init -q "$tmp/$name"
    git -C "$tmp/$name" remote add origin "$tmp/remote"
done
source "$ROOT/scripts/publisher-lease.sh"
owner=$(acquire_lease "$tmp/one" v5)
if acquire_lease "$tmp/two" v5; then exit 1; fi
release_lease "$tmp/one" v5 "$owner"
next=$(acquire_lease "$tmp/two" v5)
if release_lease "$tmp/one" v5 "$owner"; then exit 1; fi
release_lease "$tmp/two" v5 "$next"
echo 'Verified exclusion and stale-owner rejection'
