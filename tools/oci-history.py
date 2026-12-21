#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Bind published OCI digests to the actual parent chain of a channel."""
import json
import os
from pathlib import Path
import re
import subprocess
import sys


def history(repo, ref, trust, digests):
    def ostree(*args):
        return subprocess.check_output(
            ["ostree", f"--repo={repo}", *args], text=True, env={**os.environ, "LC_ALL": "C"}
        ).strip()

    current = ostree("rev-parse", ref)
    entries = []
    while True:
        # At a signed boundary the older manifest is the next page.
        if len(entries) >= 64 and entries[-1]["digest"]:
            break
        parent = re.search(r"^Parent:\s+([a-f0-9]{64})$", ostree("show", current), re.MULTILINE)
        if not parent:
            break
        current = parent[1]
        ostree("sign", "--verify", f"--keys-file={trust}", current)
        if repr(ref) not in ostree("show", "--print-metadata-key=ostree.ref-binding", current):
            raise ValueError(f"Ancestor {current} does not belong to {ref}")
        version = ostree("show", "--print-metadata-key=version", current).strip("'")
        entries.append(dict(version=version, commit=current, digest=digests.get(current)))
    result = json.dumps(entries, separators=(",", ":"))
    if len(result) > 100000:
        raise ValueError("Channel history exceeds the export label budget")
    return result


if __name__ == "__main__":
    repository, branch, key, prior = sys.argv[1:]
    print(history(repository, branch, key, json.loads(Path(prior).read_text())))
