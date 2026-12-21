#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Install only public key material in the immutable, signed deployment.
set -euo pipefail
dest=$1
key=${ALCARD_COSIGN_PUBLIC_KEY:-$2}
if [[ ! -f $key ]]; then
    if [[ -n ${ALCARD_RELEASE_STAGE:-}${ALCARD_COSIGN_PUBLIC_KEY:-}${ALCARD_COSIGN_POLICY_DIR:-} || -L $key ]]; then
        echo "Missing required Cosign key" >&2
        exit 1
    fi
    echo ostree > "$dest/default-transport"
    exit 0
fi
openssl pkey -pubin -in "$key" -pubout -out "$dest/cosign.pub"
chmod 644 "$dest/cosign.pub"
if [[ -n ${ALCARD_COSIGN_POLICY_DIR:-} ]]; then
    python3 - "$ALCARD_COSIGN_POLICY_DIR" "$dest" <<'POLICY'
import hashlib
import json
from pathlib import Path
import re
import subprocess
import sys

source, dest = map(Path, sys.argv[1:])
raw = (source / "trust.json").read_bytes()
policy = json.loads(raw)
if (set(policy) != {"schema", "epoch", "active", "history", "revoked"}
        or type(policy["schema"]) is not int or policy["schema"] != 1
        or type(policy["epoch"]) is not int or not 0 < policy["epoch"] < 2**64
        or not all(isinstance(policy[k], list) for k in ("active", "history", "revoked"))
        or not all(re.fullmatch("[0-9a-f]{64}", h) for h in policy["revoked"])):
    sys.exit("Invalid signing policy")
keys = policy["active"] + policy["history"]
if len(set(keys)) != len(keys) or len(keys) > 8 or "cosign.pub" not in policy["active"]:
    sys.exit("Require an active primary signing key and at most eight distinct keys")
for name in keys:
    if not re.fullmatch(r"[a-zA-Z0-9][a-zA-Z0-9_.-]*\.pub", name):
        sys.exit("Invalid key file name")
    key = dest / name
    if name != "cosign.pub":
        subprocess.run(["openssl", "pkey", "-pubin", "-in", source / name, "-pubout", "-out", key], check=True)
        key.chmod(0o644)
    if hashlib.sha256(key.read_bytes()).hexdigest() in policy["revoked"]:
        sys.exit("Remove revoked signing keys from active and history")
(dest / "trust.json").write_bytes(raw)
(dest / "trust.json").chmod(0o644)
POLICY
fi
echo oci > "$dest/default-transport"
