#!/usr/bin/env python3
"""Check the generated U-Boot configuration against both deployed commits."""
import csv
import filecmp
from pathlib import Path
import sys


def verify(output):
    root = output / "sysroot"
    boot = root / "boot"
    env = dict(line.split("=", 1) for line in (boot / "loader/uEnv.txt").read_text().splitlines())
    with (output / "roles.tsv").open() as stream:
        roles = list(csv.DictReader(stream, delimiter="\t"))
    if [row["role"] for row in roles] != ["0", "1"]:
        raise ValueError("Expected active and reserve roles")
    for row, suffix in zip(roles, ("", "2")):
        args = env["bootargs" + suffix].split()
        links = [arg.removeprefix("ostree=") for arg in args if arg.startswith("ostree=")]
        if len(links) != 1 or not links[0].startswith("/ostree/boot."):
            raise ValueError(f"Invalid deployment arguments: {args}")
        deployed = (root / links[0][1:]).resolve(strict=True)
        if deployed.parent != root / "ostree/deploy/alcard/deploy" or deployed.name.split(".")[0] != row["commit"]:
            raise ValueError(f"Wrong deployment for role {row['role']}")
        version = row["version"]
        if f"alcard.version={version}" not in args or "rootflags=rw" not in args:
            raise ValueError(f"Missing release or mount options for {version}")
        if f"VERSION_ID={version}" not in (deployed / "usr/lib/os-release").read_text().splitlines():
            raise ValueError(f"Incorrect release in {deployed}")
        for variable, filename in (("kernel_image", "vmlinuz"), ("ramdisk_image", "initramfs.img")):
            path = env[variable + suffix]
            if not path.startswith("/boot/ostree/"):
                raise ValueError(f"Invalid boot payload path: {path}")
            staged, = (deployed / "usr/lib/modules").glob(f"*/{filename}")
            if not filecmp.cmp(root / path[1:], staged, shallow=False):
                raise ValueError(f"Incorrect boot payload: {path}")
        print(f"Verified U-Boot role {row['role']}: {version} {row['commit']}")


if __name__ == "__main__":
    verify(Path(sys.argv[1]).resolve())
