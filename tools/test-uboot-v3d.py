#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Exercise the packaged U-Boot script against both VC4 bindings on a disposable SD."""
import argparse
import os
from pathlib import Path
import selectors
import shutil
import subprocess
import tempfile
import time


def run(*args, **kw):
    subprocess.run(args, check=True, stdout=subprocess.DEVNULL, **kw)


def test(uboot, disk, dtb, binding):
    proc = subprocess.Popen([
        "qemu-system-aarch64", "-M", "raspi3b", "-nographic", "-monitor", "none",
        "-nic", "none", "-no-reboot", "-kernel", uboot, "-dtb", dtb, "-append",
        "console=ttyAMA0", "-drive", f"if=sd,format=raw,file={disk},snapshot=on",
    ], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    selector = selectors.DefaultSelector()
    selector.register(proc.stdout, selectors.EVENT_READ)

    def read_until(marker):
        data = bytearray()
        deadline = time.monotonic() + 60
        while marker not in data and time.monotonic() < deadline:
            if selector.select(1):
                part = os.read(proc.stdout.fileno(), 8192)
                if not part:
                    break
                data.extend(part)
        if marker not in data:
            raise RuntimeError(data.decode(errors="replace"))
        return data

    def command(line):
        proc.stdin.write(line.encode() + b"\n")
        proc.stdin.flush()
        return read_until(b"U-Boot>")

    try:
        read_until(b"Hit any key")
        proc.stdin.write(b" ")
        proc.stdin.flush()
        read_until(b"U-Boot>")
        command("setenv devtype mmc; setenv devnum 0; setenv distro_bootpart 1")
        command("fatload mmc 0:1 ${scriptaddr} boot.scr")
        output = command("source ${scriptaddr}")
        assert b"Alcard: V3D compatible with both VC4 drivers" in output, output
        assert b"Bad Linux ARM64 Image magic" in output, output  # fixture stops at booti
        result = command("fdt addr ${handoff_fdt}; fdt print /soc/v3d@7ec00000 compatible")
        assert b'"brcm,bcm2835-v3d", "brcm,vc4-v3d"' in result, result
        assert b'"keep-overlay"' in command("fdt print /soc/v3d@7ec00000 test-overlay")
        original = command("fdt addr ${fdt_addr}; fdt print /soc/v3d@7ec00000 compatible")
        assert f'compatible = "{binding}"'.encode() in original and b'", "' not in original, original
    finally:
        selector.close()
        proc.terminate()
        proc.wait(timeout=10)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ("uboot", "script", "pi3_dtb"):
        parser.add_argument(arg, type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="alcard-v3d-") as tmp:
        w = Path(tmp)
        disk = w/"sd"
        with disk.open("wb") as f:
            f.truncate(64 << 20)
        run("sfdisk", disk, input=b"label: dos\nstart=2048,size=32768,type=e,bootable\nstart=34816,size=65536,type=83\n")
        fat = w/"fat"
        with fat.open("wb") as f:
            f.truncate(16 << 20)
        run("mkfs.vfat", "-F", "16", fat)
        run("mcopy", "-i", fat, args.script, "::/boot.scr")
        tree = w/"tree"; (tree/"boot/loader").mkdir(parents=True)
        (tree/"boot/loader/uEnv.txt").write_text("kernel_image=/kernel\nramdisk_image=/initrd\nbootargs=rootflags=rw ostree=/fixture\n")
        for name in ("kernel", "initrd"):
            (tree/name).write_bytes(bytes(4096))
        ext = w/"root.ext4"
        run("mke2fs", "-q", "-F", "-t", "ext4", "-d", tree, ext, "32M")
        with disk.open("r+b") as out:
            for start, part in [(2048, fat), (34816, ext)]:
                out.seek(start*512)
                with part.open("rb") as data:
                    shutil.copyfileobj(data, out)
        dtb = w/"pi.dtb"
        shutil.copyfile(args.pi3_dtb, dtb)
        run("fdtput", "-t", "s", dtb, "/", "compatible", "raspberrypi,0-compute-module", "brcm,bcm2837")
        node = "/soc/v3d@7ec00000"
        run("fdtput", "-p", "-t", "s", dtb, node, "test-overlay", "keep-overlay")
        for binding in ("brcm,vc4-v3d", "brcm,bcm2835-v3d"):
            run("fdtput", "-t", "s", dtb, node, "compatible", binding)
            test(args.uboot, disk, dtb, binding)
            print("PASS", binding, flush=True)


if __name__ == "__main__":
    main()
