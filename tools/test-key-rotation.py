#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Exercise APK and OSTree key rotation on a disposable standard v5 card in QEMU."""
import argparse
import json
from pathlib import Path
import runpy
import shutil
import struct
import subprocess

TOOLS = Path(__file__).resolve().parent
hello = runpy.run_path(str(TOOLS / "test-image-hello.py"))


def boot_sequence(image, work, manifest):
    deep = hello["load_deep"]()
    _, parts = deep.get_partitions(image)
    start = parts[1][0]
    size = 4 * 1024**3
    disk = work / "sd.img"
    with image.open("rb") as src, disk.open("xb") as target:
        target.write(src.read(start))
        target.seek(446 + 16 + 12)
        target.write(struct.pack("<I", size // 512))
        target.truncate(16 * 1024**3)
    subprocess.run(["mkfs.ext4", "-q", "-F", "-b", "4096", "-E", f"offset={start}",
                    "-U", manifest["root_uuid"], "-L", "ALCARDROOT", "-d", work / "sysroot",
                    disk, str(size // 4096)], check=True)
    shutil.rmtree(work / "sysroot")
    hello["configure_uart"](work / "raspi3b.dtb")
    for index, (step, trust) in enumerate((("old", "old"), ("overlap", "overlap"), ("new", "new"),
                                          ("reserve", "overlap"), ("factory", "old"))):
        hello["boot_step"](deep, work, step, True, reserve=(step == "reserve"))
        booted = "overlap" if step == "reserve" else step
        marker = f"ALCARD_ROTATION_OK {index} {booted} {trust}"
        if marker not in (work / f"{step}.log").read_text(errors="replace").splitlines():
            raise RuntimeError(f"Missing guest evidence for {step}")
        print(f"PASS {step} (trusted signers: {trust})", flush=True)
    for name in ("sd.img", "kernel", "initrd", "raspi3b.dtb"):
        (work / name).unlink()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("image", type=Path, help="Standard v5 Atomic SD with adjacent JSON manifest")
    parser.add_argument("repo", type=Path, help="Archive containing that image's Shell commit")
    parser.add_argument("work", type=Path, help="New directory in disposable builder storage")
    args = parser.parse_args()
    image = args.image.resolve(strict=True)
    repo = args.repo.resolve(strict=True)
    manifest = json.loads(image.with_suffix(".json").read_text())
    identity = manifest["identity"]
    if identity["edition"] != "atomic" or manifest["profile"] != "v5":
        parser.error("expected a standard v5 Atomic image")
    work = args.work.resolve()
    work.mkdir(mode=0o700)
    subprocess.run(["bash", TOOLS / "fixtures/prepare-key-rotation.sh", repo,
                    identity["profiles"]["alcard-shell"], identity["alpine"]], cwd=work, check=True)
    boot_sequence(image, work, manifest)


if __name__ == "__main__":
    main()
