#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
set -euo pipefail
root=$(cd "$(dirname "$0")/../.." && pwd)
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
unset ALCARD_COSIGN_POLICY_DIR ALCARD_COSIGN_PUBLIC_KEY ALCARD_RELEASE_STAGE
setup() {
    mkdir -p "$tmp/$1"
    bash "$root/scripts/factory-transport.sh" "$tmp/$1" "$tmp/optional.pub"
}
setup dev
grep -qx ostree "$tmp/dev/default-transport"
if ALCARD_RELEASE_STAGE=production setup prod; then exit 1; fi
openssl genpkey -algorithm ed25519 -out "$tmp/key"
openssl pkey -in "$tmp/key" -pubout -out "$tmp/optional.pub"
mkdir "$tmp/policy"
export ALCARD_COSIGN_POLICY_DIR=$tmp/policy
echo '{"schema":1,"epoch":1,"active":["missing.pub"],"history":[],"revoked":[]}' >"$tmp/policy/trust.json"
if setup missing; then exit 1; fi
echo '{"schema":1,"epoch":2,"active":["cosign.pub"],"history":[],"revoked":[]}' >"$tmp/policy/trust.json"
setup signed
grep -qx oci "$tmp/signed/default-transport"
cmp "$tmp/optional.pub" "$tmp/signed/cosign.pub"
hash=$(sha256sum "$tmp/optional.pub" | cut -d' ' -f1)
sed -i "s/\"revoked\":\\[\\]/\"revoked\":[\"$hash\"]/" "$tmp/policy/trust.json"
if setup revoked; then exit 1; fi
echo 'Verified native development, missing production key, valid OCI policy, missing and revoked keys'
