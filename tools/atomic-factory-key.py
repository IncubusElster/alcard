#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Prepare an OSTree Ed25519 signing key outside the target filesystem."""
import base64
import os
from pathlib import Path
import subprocess
import sys

private, public = map(Path, sys.argv[1:])
configured = os.environ.get("ALCARD_ATOMIC_SIGNING_KEY")
if configured:
    secret = base64.b64decode(Path(configured).read_bytes().strip(), validate=True)
else:
    pem = subprocess.check_output(["openssl", "genpkey", "-algorithm", "Ed25519"])

    def der(*options):
        return subprocess.check_output(["openssl", "pkey", *options, "-outform", "DER"], input=pem)

    secret = der()[-32:] + der("-pubout")[-32:]
if len(secret) != 64:
    raise SystemExit("Expected an OSTree Ed25519 key containing the 32-byte seed and public key")
fd = os.open(private, os.O_CREAT | os.O_EXCL | os.O_WRONLY, 0o600)
with os.fdopen(fd, "wb") as stream:
    stream.write(base64.b64encode(secret) + b"\n")
public.write_bytes(base64.b64encode(secret[32:]) + b"\n")
