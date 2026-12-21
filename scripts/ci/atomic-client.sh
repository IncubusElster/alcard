#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
# Exercise the same CLI and libostree helper in a disposable Alpine container.
set -eu
test -f /etc/alpine-release && test "${ALCARD_CI_CONTAINER:-}" = 1
apk add --no-cache cargo build-base ostree-dev glib-dev pkgconf python3
apk update
export CARGO_HOME=/alcard-cache/cargo-home CARGO_TARGET_DIR=/alcard-cache/cargo-target
cd /work
target=$(rustc -vV | sed -n 's/^host: //p')
cargo build --offline --locked --target "$target" --manifest-path rust/Cargo.toml --bin apk-ostree
cargo test --offline --locked --target "$target" --manifest-path rust/Cargo.toml -p apk-ostree -- --test-threads=1
cc -Os -o /tmp/boot rust/apps/apk-ostree/boot.c $(pkg-config --cflags --libs ostree-1)
if /tmp/boot invalid; then exit 1; fi
client=$CARGO_TARGET_DIR/$target/debug/apk-ostree
"$client" status --json | grep -q '"deployments"'
if "$client" --peer status; then exit 1; fi
if "$client" search --releasever=bogus musl; then exit 1; fi
for command in search whatprovides; do
    "$client" "$command" --cache-only musl > /tmp/query.txt
    "$client" "$command" --cache-only --json musl > /tmp/query.json
    python3 - "$command" <<'PY'
import json, sys
from pathlib import Path
raw = Path("/tmp/query.txt").read_text()
text = [s.removeprefix("Name: ") for s in raw.splitlines() if s.startswith("Name: ")]
data = json.loads(Path("/tmp/query.json").read_text())
assert text == [item["name"] for item in data]
if sys.argv[1] == "search":
    assert "musl" in text
PY
done
