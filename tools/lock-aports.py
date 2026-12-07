#!/usr/bin/env python3
"""Print the Atomic package metadata from Alcard's pinned alcairn-aports commit."""
import argparse
import json
from pathlib import Path
import re
import subprocess

from package_metadata import ROOT, literal


def lock(checkout):
    revision = (ROOT / "packaging/alcairn-aports.rev").read_text().strip()
    if not re.fullmatch(r"[a-f0-9]{40}", revision):
        raise ValueError("Expected a full alcairn-aports commit ID")

    def git(*args):
        return subprocess.check_output(["git", "-C", checkout, *args], text=True)

    packages = {}
    for path in git("ls-tree", "-r", "--name-only", revision, "alcairn").splitlines():
        match = re.fullmatch(r"alcairn/([a-z0-9+_.-]+)/APKBUILD", path)
        if match:
            text = git("show", f"{revision}:{path}")
            name = match[1]
            if literal(text, "pkgname") != name:
                raise ValueError(f"Package name differs from directory in {path}")
            packages[name] = {key: literal(text, key, required=key in ("pkgver", "pkgrel"))
                              for key in ("pkgver", "pkgrel", "depends", "makedepends")}
    if not packages:
        raise ValueError("No recipes in the pinned alcairn-aports tree")
    return {"revision": revision, "packages": packages}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("checkout", type=Path)
    print(json.dumps(lock(parser.parse_args().checkout), indent=2))
