#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Prepare an offline replacement of the whole v5 boot partition on a spare card."""
import hashlib
import json
import os
from pathlib import Path
import shutil
import struct
import subprocess
import sys
import tempfile


def require(valid, reason):
    if not valid:
        raise ValueError(reason)


def digest(stream, length):
    h = hashlib.sha256()
    while length:
        chunk = stream.read(min(length, 1024 * 1024))
        require(chunk, "Truncated image")
        h.update(chunk)
        length -= len(chunk)
    return h.hexdigest()


def layout(disk):
    mbr = disk.read(512)
    start, size = struct.unpack_from("<II", mbr, 454)
    root, length = struct.unpack_from("<II", mbr, 470)
    require(mbr[510:] == b"\x55\xaa" and mbr[450] == 12 and mbr[466] == 131
            and start == 2048 and 0 < size <= 1048576 and root == start + size
            and length and not any(mbr[478:510])
            and os.fstat(disk.fileno()).st_size - (root + length) * 512 in (0, 1048576),
            "Expected a regular two-partition factory image")
    return start * 512, size * 512


def describe(disk, fat):
    with disk.open("rb") as source, fat.open("rb") as boot:
        start, size = layout(source)
        require(fat.stat().st_size == size, "Incorrect FAT size")
        source.seek(0)
        original = digest(source, disk.stat().st_size)
        candidate = digest(boot, size)
    return dict(protocol=2, target="alcairn-alcard-v5", source_sha256=original,
                offset=start, length=size, fat_sha256=candidate)


def check_boot(disk, boot):
    def read(image, name):
        return subprocess.check_output(["mtype", "-i", image, "::" + name])

    args = read(boot, "cmdline-recovery.txt")
    require(args == read(disk, "cmdline-recovery.txt")
            and b"ostree=/ostree/alcard-factory" in args.split()
            and b"alcard.boot=fat" in args.split(), "Incompatible recovery root")
    for name in ("config-direct.txt", "tryboot.txt", "config.txt", "cmdline.txt"):
        require(read(disk, name) == read(boot, name), "Selector changed")
    require(b"kernel=alcard-uboot.bin" in read(boot, "config.txt").splitlines()
            and read(boot, "tryboot.txt") == read(boot, "config-direct.txt"),
            "Require clean v5 factory selectors without a trial")
    for name in ("vmlinuz-rpi", "initramfs-rpi", "boot.scr", "alcard-uboot.bin",
                 "alcard-menu.img", "alcard.cfg"):
        subprocess.run(["mdir", "-i", boot, "::" + name], check=True,
                       stdout=subprocess.DEVNULL)


def apply(disk, fat, key, manifest, signature, output):
    require(not os.path.lexists(output), "Output already exists")
    require(manifest.stat().st_size <= 1024 and signature.stat().st_size == 64,
            "Invalid signed manifest size")
    data = manifest.read_bytes()
    with tempfile.NamedTemporaryFile(dir=output.parent) as message:
        message.write(data)
        message.flush()
        subprocess.run(["openssl", "pkeyutl", "-verify", "-rawin", "-pubin",
                        "-inkey", key, "-in", message.name, "-sigfile", signature], check=True)
    signed = json.loads(data)
    require(signed == describe(disk, fat), "Signed recovery or base mismatch")
    offset, size = signed["offset"], signed["length"]
    with tempfile.NamedTemporaryFile(dir=output.parent) as copy:
        with disk.open("rb") as source:
            shutil.copyfileobj(source, copy, 1024 * 1024)
        copy.seek(0)
        require(digest(copy, disk.stat().st_size) == signed["source_sha256"]
                and not copy.read(1), "Source changed during copy")
        copy.seek(offset)
        with fat.open("rb") as source:
            shutil.copyfileobj(source, copy, 1024 * 1024)
        copy.flush()
        os.fsync(copy.fileno())
        copy.seek(offset)
        require(digest(copy, size) == signed["fat_sha256"], "FAT readback failed")
        copy.seek(offset + size)
        with disk.open("rb") as source:
            source.seek(offset + size)
            require(hashlib.file_digest(source, "sha256").digest()
                    == hashlib.file_digest(copy.file, "sha256").digest(), "ROOT changed")
        check_boot(f"{disk}@@{offset}", f"{copy.name}@@{offset}")
        os.link(copy.name, output)
    fd = os.open(output.parent, os.O_DIRECTORY)
    try:
        os.fsync(fd)
    finally:
        os.close(fd)


if __name__ == "__main__":
    try:
        action, *args = sys.argv[1:]
        paths = list(map(Path, args))
        require(len(paths) >= 2 and all(p.is_file() for p in paths[:2]),
                "Use regular files only")
        if action == "describe" and len(paths) == 2:
            info = describe(*paths)
            check_boot(f"{paths[0]}@@{info['offset']}", paths[1])
            print(json.dumps(info, sort_keys=True))
        elif action == "apply" and len(paths) == 6:
            apply(*paths)
        else:
            sys.exit("describe DISK FAT | apply DISK FAT PUBLIC MANIFEST SIG NEW_IMAGE")
    except (ValueError, OSError, subprocess.CalledProcessError) as error:
        sys.exit(str(error))
