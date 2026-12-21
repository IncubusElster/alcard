#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Validate a signed parent and immutable tags before each registry write."""
import hashlib
import json
import os
import re
import subprocess
import sys


def inspect(ref, optional=False):
    out = subprocess.run(["skopeo", "inspect", "--raw", ref], capture_output=True)
    if out.returncode:
        if optional and re.search(rb"manifest unknown|name unknown|MANIFEST_UNKNOWN|NAME_UNKNOWN", out.stderr):
            return None, None
        raise RuntimeError(out.stderr.decode())
    return "sha256:" + hashlib.sha256(out.stdout).hexdigest(), json.loads(out.stdout)["annotations"]


def guard(layout, repository, tag, version, expected, key, promotion=False):
    digest, labels = inspect(layout)
    if digest != expected:
        raise ValueError("release changed")
    history = json.loads(labels["org.alcairn.history"])
    parent = None
    for item in history:
        if not item.get("digest"):
            continue
        old = "sha256:" + item["digest"]
        if not re.fullmatch(r"sha256:[0-9a-f]{64}", old):
            raise ValueError("invalid historic digest")
        found, metadata = inspect(f"docker://{repository}:{tag}-{item['version']}")
        if (found != old or metadata["ostree.commit"] != item["commit"]
                or metadata["org.opencontainers.image.version"] != item["version"]
                or any(metadata[k] != labels[k] for k in
                       ("org.alcairn.target", "org.alcairn.architecture", "org.alcairn.branch"))):
            raise ValueError("historical tag changed")
        # Only immutable, digest-bound history may use retired keys.
        try:
            verify(repository, old, key)
        except subprocess.CalledProcessError:
            historical = os.environ.get("ALCARD_COSIGN_HISTORY_KEY")
            if not historical:
                raise
            verify(repository, old, historical)
        if parent is None:
            parent = old
    for name in [f"{tag}-{version}"] + ([version] if tag in ("dev", "stable") else []):
        existing, _ = inspect(f"docker://{repository}:{name}", optional=True)
        if existing and existing != digest:
            raise ValueError(f"refusing to replace immutable {name}")
        if promotion and existing != digest:
            raise ValueError("missing immutable tag")
    current, _ = inspect(f"docker://{repository}:{tag}", optional=True)
    if current not in (parent, digest):
        raise ValueError("remote head diverged, refusing channel rewind")
    if promotion:
        verify(repository, digest, key)


def verify(repository, digest, key):
    subprocess.run(["cosign", "verify", "--key", key, "--insecure-ignore-tlog",
                    f"{repository}@{digest}"], check=True, stdout=subprocess.DEVNULL)


if __name__ == "__main__":
    guard(*sys.argv[1:7], promotion=sys.argv[7:] == ["promote"])
