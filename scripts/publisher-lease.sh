#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Compare-and-swap a unique, empty commit in the common upstream Git repo.
# An abandoned lease requires operator review, never a timer-based takeover.
acquire_lease() (
    set -eu
    cd "$1"
    ref="refs/heads/publisher-lock/$2"
    nonce=$(openssl rand -hex 24)
    tree=$(git mktree </dev/null)
    owner=$(git -c user.name=Alcard -c user.email=publisher@localhost commit-tree "$tree" -m "Lease $2 $nonce")
    git push -q --force-with-lease="$ref:" origin "$owner:$ref" >&2 || return 1
    printf '%s\n' "$owner"
)
release_lease() {
    git -C "$1" push -q --force-with-lease="refs/heads/publisher-lock/$2:$3" origin ":refs/heads/publisher-lock/$2"
}
