#!/usr/bin/env python3
"""Check exact APK world pins against the installed inventory before signing an Atomic tree."""
import argparse
from pathlib import Path
import re

from package_metadata import Catalog


def check(root, refresh):
    database = root / "usr/lib/apk/db/installed"
    versions = {}
    for record in database.read_text().split("\n\n"):
        fields = dict(line.split(":", 1) for line in record.splitlines() if line.startswith(("P:", "V:")))
        if fields:
            versions[fields["P"]] = fields["V"]
    world = root / "etc/apk/world"
    packages = Catalog().packages
    lines = world.read_text().splitlines()
    for index, entry in enumerate(lines):
        pin = re.fullmatch(r"([A-Za-z0-9+_.-]+)=([^=<>~]+)", entry)
        if not pin:
            continue
        name, expected = pin.groups()
        installed = versions.get(name)
        if expected == installed:
            continue
        if not refresh or name not in packages or installed is None:
            raise ValueError(f"APK world requests {entry}, installed version is {installed!r}")
        lines[index] = f"{name}={installed}"
    if refresh:
        world.write_text("\n".join(lines) + "\n")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("--refresh-project-pins", action="store_true",
                        help="Refresh existing Alcard version pins in a writable release staging tree")
    args = parser.parse_args()
    check(args.root, args.refresh_project_pins)
