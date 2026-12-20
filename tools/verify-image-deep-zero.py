#!/usr/bin/env python3
"""Deep, read-only Alcard image verification (no loop/mount, no hardware access).

Extracts the second MBR partition into a disposable regular file, checks ext4
with e2fsck, reads files with debugfs, and inspects the FAT initramfs archive.
Runs on the Alpine ARM64 image-builder container, not on Cardputer hardware.
"""
import argparse
import gzip
import hashlib
import json
from pathlib import Path
import re
import shutil
import struct
import subprocess
import sys
import tempfile
import uuid

import alcairn_base
from package_metadata import Catalog, GROUPS
from image_identity import boot_files, SSH_CONFIG, public_key, validate_root

SECTOR = 512
CATALOG = Catalog()
ABI = CATALOG.kernel_abi
KERNEL_PKG = "linux-rpi=" + CATALOG.kernel_version
MODULES = (
    "m5ioe1", "gpio-forwarder", "tca8418_keypad_m5stack",
    "pwm_bl_m5stack", "es8389_m5stack", "cardputerzero-audio",
    "simple-amplifier", "bq27xxx_battery", "bq27xxx_battery_i2c",
    "bmi270_core", "bmi270_i2c", "bmc150_magn_bmi270", "powerfail_suo",
)


class VerificationError(Exception):
    pass


def ensure(condition, message):
    if not condition:
        raise VerificationError(message)


def elf_dependencies(data):
    ensure(len(data) >= 64 and data[:6] == b"\x7fELF\x02\x01", "Expected little-endian ELF64")
    ensure(struct.unpack_from("<H", data, 18)[0] == 183, "Executable is not aarch64")
    phoff = struct.unpack_from("<Q", data, 32)[0]
    size, count = struct.unpack_from("<HH", data, 54)
    ensure(size >= 56 and phoff + size * count <= len(data), "Invalid ELF program headers")
    headers = [struct.unpack_from("<IIQQQQQQ", data, phoff + i * size) for i in range(count)]
    interp = next((data[h[2]:h[2] + h[5]].rstrip(b"\0").decode()
                   for h in headers if h[0] == 3), None)
    ensure(interp == "/lib/ld-musl-aarch64.so.1", f"Unexpected ELF interpreter: {interp}")
    dynamic = next((h for h in headers if h[0] == 2), None)
    ensure(dynamic is not None, "Missing dynamic dependencies")
    tags = []
    for pos in range(dynamic[2], dynamic[2] + dynamic[5], 16):
        tag, value = struct.unpack_from("<qQ", data, pos)
        if tag == 0:
            break
        tags.append((tag, value))
    strings = next((v for t, v in tags if t == 5), None)
    ensure(strings is not None, "Missing ELF dynamic string table")
    load = next((h for h in headers if h[0] == 1 and h[3] <= strings < h[3] + h[5]), None)
    ensure(load is not None, "Unmapped ELF dynamic string table")
    offset = load[2] + strings - load[3]
    needed = []
    for tag, value in tags:
        if tag == 1:
            start = offset + value
            end = data.find(b"\0", start)
            ensure(0 <= start < end <= len(data), "Invalid ELF library name")
            name = data[start:end].decode("ascii")
            ensure("/" not in name and name not in (".", ".."), "Unexpected dependency path")
            needed.append(name)
    return interp, needed


def run(args, **kwargs):
    result = subprocess.run(args, capture_output=True, **kwargs)
    if result.returncode:
        message = result.stderr.decode(errors="replace").strip()
        raise VerificationError(
            f"{' '.join(str(a) for a in args[:3])}: {message or 'exit ' + str(result.returncode)}"
        )
    return result.stdout


def get_partitions(image):
    with image.open("rb") as file:
        sector = file.read(SECTOR)
    ensure(len(sector) == SECTOR and sector[510:] == b"\x55\xaa", "Invalid MBR")
    disk_id = struct.unpack_from("<I", sector, 440)[0]
    parts = []
    for i, kind in enumerate((0x0C, 0x83)):
        offset = 446 + 16 * i
        ensure(sector[offset + 4] == kind, f"Wrong partition type #{i + 1}")
        ensure(sector[offset] == (0x80 if i == 0 else 0), f"Wrong boot flag for partition #{i + 1}")
        start, length = struct.unpack_from("<II", sector, offset + 8)
        ensure(start >= 2048 and length and start % 2048 == 0,
               f"Invalid partition #{i + 1} alignment")
        parts.append((start * SECTOR, length * SECTOR))
    ensure(not any(sector[478:510]), "Unexpected additional MBR partition")
    ensure(parts[0][0] + parts[0][1] == parts[1][0],
           "Alcard MBR partitions must be contiguous")
    ensure(parts[0][0] == 1024 * 1024, "First Alcard FAT must start at 1 MiB")
    ensure(parts[-1][0] + parts[-1][1] <= image.stat().st_size,
           "Truncated partition table")
    return disk_id, parts


def extract_partition(image, start, length, target):
    with image.open("rb") as inp, target.open("xb") as output:
        inp.seek(start)
        left = length
        while left:
            chunk = inp.read(min(left, 1024 * 1024))
            ensure(chunk, "Truncated ext4 partition")
            output.write(chunk)
            left -= len(chunk)


def fsck(ext4):
    result = subprocess.run(
        ["e2fsck", "-fn", str(ext4)],
        stdout=subprocess.PIPE, stderr=subprocess.PIPE,
    )
    ensure(result.returncode == 0,
           f"ext4 e2fsck -fn failed (exit {result.returncode}): "
           + (result.stdout + result.stderr).decode(errors="replace")[-2400:])
    print("PASS: ext4 e2fsck -fn (no changes)")


class Ext4:
    """Read ext4 using debugfs, resolving Linux symlinks component-by-component.

    debugfs path lookup is not normal VFS lookup: intermediate symlinks in a
    merged-/usr Alpine filesystem must be expanded explicitly. No writes.
    """
    def __init__(self, path):
        self.path = path
        self._resolved = {}

    def _debugfs(self, command):
        result = subprocess.run(
            ["debugfs", "-R", command, str(self.path)],
            stdout=subprocess.PIPE, stderr=subprocess.PIPE,
        )
        diagnostics = result.stderr.decode(errors="replace")
        ensure(result.returncode == 0 and "Filesystem not open" not in diagnostics,
               f"debugfs failed for {command}: {diagnostics}")
        return result.stdout, diagnostics

    def _raw_stat(self, path):
        stdout, stderr = self._debugfs("stat " + path)
        exists = b"Inode:" in stdout and "not found" not in stderr.lower()
        return (stdout.decode(errors="replace"), exists)

    def _resolve(self, path):
        import posixpath
        ensure(path.startswith("/"), f"Expected absolute ext4 path: {path}")
        if path in self._resolved:
            return self._resolved[path]
        pending = [p for p in posixpath.normpath(path).split("/") if p]
        resolved = []
        links = 0
        while pending:
            component = pending.pop(0)
            candidate = "/" + "/".join(resolved + [component])
            metadata, found = self._raw_stat(candidate)
            if not found:
                return None
            if re.search(r"\bType:\s*symlink\b", metadata):
                links += 1
                ensure(links <= 32, f"Symlink cycle or excessive depth: {path}")
                match = re.search(r'Fast link dest:\s*"([^"]+)"', metadata)
                if match:
                    target = match.group(1)
                else:
                    raw, err = self._debugfs("cat " + candidate)
                    ensure("not found" not in err.lower(),
                           f"Cannot read symlink {candidate}")
                    target = raw.decode("utf-8").rstrip("\x00\n")
                ensure(target != "", f"Empty ext4 symlink: {candidate}")
                if target.startswith("/"):
                    expanded = target
                else:
                    expanded = posixpath.join("/" + "/".join(resolved), target)
                expanded = posixpath.normpath(expanded)
                pending = [p for p in expanded.split("/") if p] + pending
                resolved = []
            else:
                resolved.append(component)
        canonical = "/" + "/".join(resolved)
        self._resolved[path] = canonical
        return canonical

    def stat(self, path, required=True):
        canonical = self._resolve(path)
        if canonical is None:
            if required:
                raise VerificationError(
                    f"Missing ext4 path: {path} (after Linux symlink resolution). "
                    "If this is modules.dep, rebuild the image with the fixed "
                    "depmod -m /usr/lib/modules worker; old images cannot be "
                    "repaired by a read-only verifier.")
            return None
        stdout, found = self._raw_stat(canonical)
        ensure(found, f"Missing ext4 inode: {path}")
        return stdout

    def lstat(self, path, required=True):
        # Resolve only parents, so dangling or substituted final symlinks are
        # visible to service-policy checks instead of appearing absent.
        parent, _, name = path.rpartition("/")
        canonical = self._resolve(parent or "/")
        if canonical is not None:
            metadata, found = self._raw_stat(canonical.rstrip("/") + "/" + name)
            if found:
                return metadata
        if required:
            raise VerificationError(f"Missing ext4 inode: {path}")
        return None

    def cat(self, path):
        canonical = self._resolve(path)
        ensure(canonical is not None, f"Missing ext4 file: {path}")
        data, stderr = self._debugfs("cat " + canonical)
        ensure("not found" not in stderr.lower() and "invalid inode" not in stderr.lower(),
               f"Unable to read ext4 file {path}: {stderr.strip()}")
        return data

    def text(self, path):
        self.stat(path)
        return self.cat(path).decode("utf-8")


def root_metadata(ext4, manifest, disk_id, profile, parts):
    with ext4.open("rb") as inp:
        inp.seek(1024 + 0x68)
        root_uuid = uuid.UUID(bytes=inp.read(16))
        inp.seek(1024 + 0x78)
        label = inp.read(16).rstrip(b"\0")
    ensure(label == b"ALCARDROOT", f"Unexpected ext4 label {label!r}")
    ensure(manifest.get("root_uuid") == str(root_uuid), "ext4 UUID mismatches manifest")
    ensure(manifest.get("root_partuuid") == f"{disk_id:08x}-02",
           "Root PARTUUID mismatches MBR")
    ensure(manifest.get("profile") == profile, "Image profile mismatches manifest")
    ensure(manifest.get("format") == "Alcard-image-v3", "Missing current image provenance")
    ensure(manifest.get("disk_id") == f"{disk_id:08x}", "Manifest disk ID mismatch")
    ensure(len(manifest.get("partitions", [])) == 2, "Invalid manifest partitions")
    for declared, actual in zip(manifest["partitions"], parts):
        ensure((declared.get("start", 0) * SECTOR, declared.get("sectors", 0) * SECTOR) == actual,
               "Manifest partition bounds differ from MBR")
    print(f"PASS: ext4 label/UUID, manifest profile and PARTUUID {disk_id:08x}-02")


def fat_text(image, boot_start, path):
    return run(["mtype", "-i", f"{image}@@{boot_start}", f"::{path}"]).decode("utf-8")


def fat_copy(image, boot_start, path, output):
    run(["mcopy", "-n", "-i", f"{image}@@{boot_start}", f"::{path}", str(output)])
    ensure(output.is_file() and output.stat().st_size > 0,
           f"FAT payload extraction failed: {path}")


def profile_valid(text, profile):
    overlays = [s.strip() for s in text.splitlines() if s.strip().startswith("dtoverlay=")]
    ensure(overlays.count("dtoverlay=alcard-zero-v5") == 1,
           "Main LCD/board DTBO not selected exactly once")
    ensure(overlays.count("dtoverlay=alcard-bq27220-v5") == 1,
           "Battery DTBO not selected exactly once")
    imu = "dtoverlay=alcard-bmi270-bmm150"
    if profile == "v5":
        ensure([x for x in overlays if x.startswith("dtoverlay=imx219")] == ["dtoverlay=imx219,rotation=0"],
               "Full v5 must enable the upright IMX219 once")
        ensure(overlays.count(imu) == 1, "Full v5 must enable BMI270/BMM150")
        ensure("dtoverlay=alcard-bmi270-only" not in overlays,
               "Conflicting v5 IMU overlay")
    else:
        ensure(not any(x.startswith("dtoverlay=alcard-bmi270") or
                       x.startswith("dtoverlay=imx219") for x in overlays),
               "Lite enables absent IMU/camera")


def check_uboot_payload(fs, config, recovery, hashes):
    direct = ["[all]", "arm_64bit=1", "kernel=vmlinuz-rpi",
              "initramfs initramfs-rpi followkernel", "include alcard.cfg"]
    ensure(recovery.splitlines() == direct, "BOOT: invalid direct recovery configuration")
    ensure(config.splitlines() == [direct[0], direct[1], "kernel=alcard-uboot.bin",
                                   "auto_initramfs=0", direct[-1]],
           "BOOT: invalid v5 U-Boot configuration")
    sources = {
        "alcard-uboot.bin": "/usr/share/u-boot/rpi_arm64/u-boot.bin",
        "boot.scr": "/usr/share/alcard/boot/boot.scr",
        "alcard-menu.img": "/usr/share/alcard/boot/menu.img",
        "vmlinuz-rpi": f"/boot/alcard/{ABI}/vmlinuz-rpi",
        "initramfs-rpi": f"/boot/alcard/{ABI}/initramfs-rpi",
    }
    for name, path in sources.items():
        data = fs.cat(path)
        ensure(data and hashlib.sha256(data).hexdigest() == hashes[name],
               f"BOOT: ext4 {path} differs from FAT {name}")


def check_boot(image, parts, profile, fs, temp, identity, root_uuid):
    start = parts[0][0]
    with image.open("rb") as stream:
        stream.seek(start + 71)  # FAT32 BPB volume label
        label = stream.read(11).rstrip(b" ")
    ensure(label == b"ALCARDBOOT",
           "BOOT: wrong Alcard volume label for growroot")
    for name in boot_files(profile):
        expected = identity.get("boot_sha256", {}).get(name)
        ensure(isinstance(expected, str) and re.fullmatch(r"[a-f0-9]{64}", expected),
               f"Missing boot payload digest: {name}")
        data = run(["mtype", "-i", f"{image}@@{start}", f"::/{name}"])
        ensure(hashlib.sha256(data).hexdigest() == expected,
               f"BOOT: payload differs from manifest: {name}")
    config = fat_text(image, start, "/config.txt")
    cmdline = fat_text(image, start, "/cmdline.txt")
    board = fat_text(image, start, "/alcard.cfg")
    ensure(config.count("include alcard.cfg") == 1,
           "BOOT: missing/duplicate Alcard include")
    ensure("tryboot_a_b=1" not in config and "autoboot.txt" not in config,
           "BOOT: unexpected slot selection")
    ensure(f"root=UUID={root_uuid}" in cmdline.split(),
           "BOOT: wrong root filesystem UUID")
    ensure("rootfstype=ext4" in cmdline and "rootwait" in cmdline,
           "BOOT: incomplete ext4/rootwait options")
    if profile == "v5":
        check_uboot_payload(fs, config, fat_text(image, start, "/config-direct.txt"),
                            identity["boot_sha256"])
        ensure(identity["boot_sha256"]["tryboot.txt"] == identity["boot_sha256"]["config-direct.txt"],
               "BOOT: one-shot direct configuration differs from recovery copy")
        for path in ("extlinux/extlinux.conf", "boot/extlinux/extlinux.conf", "boot.scr.uimg",
                     "boot/boot.scr", "boot/boot.scr.uimg", "autoboot.txt"):
            ensure(subprocess.run(["mdir", "-i", f"{image}@@{start}", f"::/{path}"],
                                  capture_output=True).returncode != 0,
                   f"BOOT: conflicting boot selector {path}")
        ensure("fbcon=map:0" in cmdline.split(), "BOOT: missing v5 panel console mapping")
        ensure("dtoverlay=vc4-kms-v3d,cma-128" in board.splitlines(),
               "BOOT: missing standard v5 VC4 overlay")
        for overlay in ("vc4-kms-v3d.dtbo", "imx219.dtbo"):
            run(["mdir", "-i", f"{image}@@{start}", f"::/overlays/{overlay}"])
        fs.stat("/usr/lib/dri/vc4_dri.so")
    profile_valid(board, profile)
    ensure(fs.text("/boot/alcard.cfg") == board,
           "Selected FAT profile does not match APK-owned /boot/alcard.cfg in ROOT")
    initramfs = temp / "initramfs-rpi"
    fat_copy(image, parts[0][0], "/initramfs-rpi", initramfs)
    print("PASS: BOOT hashes/configuration, board profile, root filesystem UUID")
    return initramfs


def inspect_root(fs, profile, identity, variant):
    ensure(identity.get("profile") == profile and identity.get("variant") == variant,
           "Image identity profile/variant mismatch")
    ensure(json.loads(fs.text("/etc/alcard/image.json")) == identity,
           "Rootfs identity differs from external manifest")
    ensure(identity.get("kernel") == {"version": CATALOG.kernel_version, "abi": ABI},
           "Image identity kernel differs from recipe")
    world = set(fs.text("/etc/apk/world").splitlines())
    ensure(KERNEL_PKG in world, "Kernel not pinned in /etc/apk/world")
    ensure("alpine-base" in world, "Missing alpine-base in world")
    active = "alcard-board-zero-v5" + ("-lite" if profile == "v5-lite" else "")
    inactive = "alcard-board-zero-v5" + ("" if profile == "v5-lite" else "-lite")
    ensure(active in world and inactive not in world,
           "Wrong board profile in /etc/apk/world")
    for name in ("etc/inittab", "etc/fstab", "etc/modules", "etc/passwd",
                 "etc/shadow", "etc/apk/repositories", "sbin/init"):
        fs.stat("/" + name)
    inittab = fs.text("/etc/inittab")
    ensure(inittab.count("tty1::respawn:") == 1,
           "tty1 must have exactly one inittab owner")
    ensure(re.search(r"^tty1::respawn:/usr/libexec/alcard/tty1-dispatch\s*$", inittab, re.M),
           "tty1 must dispatch firstboot then greetd/getty; direct getty is obsolete")
    ensure(not re.search(r"^tty1::respawn:.*(?:getty|greetd).*$", inittab, re.M),
           "Concurrent login process on tty1")
    fstab = fs.text("/etc/fstab")
    ensure(re.search(r"^LABEL=ALCARDROOT\s+/\s+ext4\s+", fstab, re.M),
           "Missing persistent ext4 root in fstab")
    modules = set(fs.text("/etc/modules").splitlines())
    for mod in ("spi_bcm2835", "m5ioe1", "pwm_bl_m5stack",
                "panel_mipi_dbi", "tca8418_keypad_m5stack"):
        ensure(mod in modules, f"Missing /etc/modules entry {mod}")
    # Database is in /lib/apk/db on Alpine; /lib may be a merged-/usr
    # symlink, so check its real /usr/lib representation too.
    db_paths = ("/usr/lib/apk/db/installed", "/lib/apk/db/installed",
                "/var/lib/apk/db/installed")
    db_path = next((p for p in db_paths if fs.stat(p, required=False) is not None), None)
    ensure(db_path is not None, "No installed APK database in ext4 ROOT")
    installed = fs.text(db_path)
    packages = {}
    dependencies = {}
    audio_helpers = {"wpctl": "wireplumber", "pw-dump": "pipewire-tools",
                     "pipewire": "pipewire", "wireplumber": "wireplumber",
                     "pipewire-pulse": "pipewire-pulse", "flock": "flock"}
    audio_owners = {name: [] for name in audio_helpers}
    for entry in re.split(r"\n\s*\n", installed.strip()):
        fields = dict(line.split(":", 1) for line in entry.splitlines()
                      if len(line) > 2 and line[1] == ":")
        if "P" in fields and "V" in fields:
            packages[fields["P"]] = fields["V"]
            dependencies[fields["P"]] = fields.get("D", "").split()
            directory = None
            for line in entry.splitlines():
                if line.startswith("F:"):
                    directory = line[2:]
                elif line.startswith("R:") and directory == "usr/bin" and line[2:] in audio_owners:
                    audio_owners[line[2:]].append(fields["P"])
    expected_packages = {"alpine-base": None, "linux-rpi": CATALOG.kernel_version}
    if profile == "v5":
        for pin in CATALOG[active].dependencies:
            if pin.startswith("u-boot-raspberrypi="):
                name, version = pin.split("=", 1)
                expected_packages[name] = version
    expected_packages.update(CATALOG.versions((
        "alcard-keys", "alcard-bootctl", "alcard-kmods-rpi", "alcard-firmware-zero", "alcard-boot-zero",
        "alcard-bsp-zero", active, *GROUPS["user"],
    )))
    for package, version in expected_packages.items():
        found = packages.get(package)
        ensure(found is not None and (version is None or found == version),
               f"APK installed DB: expected {package}={version or 'installed'}, got {found!r}")
    for package in ("greetd", "greetd-agreety", "labwc", "foot", "dbus", "elogind",
                    "eudev", "eudev-openrc", "udev-init-scripts-openrc",
                    "linux-pam", "polkit-elogind", "polkit-common", "polkit-elogind-libs",
                    "pipewire", "wireplumber", "pipewire-tools", "pipewire-pulse", "pipewire-alsa", "flock",
                    "cloud-utils-growpart", "sfdisk", "partx", "e2fsprogs-extra",
                    "util-linux-misc", "findmnt", "blkid", "musl-utils", "iw"):
        ensure(package in packages, f"Full image is missing {package}")
    ensure(identity.get("packages") == packages, "Installed APK versions differ from provenance")
    for package, version in CATALOG.versions((
            "alcard-keys", "alcard-bootctl", "alcard-kmods-rpi", "alcard-firmware-zero", "alcard-boot-zero",
            "alcard-bsp-zero", active, *GROUPS["user"],
    )).items():
        entry = identity.get("local_apks", {}).get(package, {})
        ensure(entry.get("version") == version and entry.get("filename") == CATALOG[package].filename
               and re.fullmatch(r"[a-f0-9]{64}", entry.get("sha256", "")),
               f"Missing exact APK provenance: {package}")
    for owner, required in {
        "alcard-shell": {"wireplumber", "pipewire-tools"},
        "alcard-desktop-shell": {"pipewire", "wireplumber", "pipewire-pulse", "pipewire-alsa", "flock"},
    }.items():
        declared = {re.split(r"[<>=~]", dep, maxsplit=1)[0] for dep in dependencies.get(owner, [])}
        ensure(required <= declared, f"Installed {owner} misses audio dependencies: {sorted(required - declared)}")
    for name, owner in audio_helpers.items():
        ensure(audio_owners[name] == [owner],
               f"Expected {owner} to own /usr/bin/{name}, got {audio_owners[name]}")
        metadata = fs.lstat(f"/usr/bin/{name}")
        ensure(re.search(r"\bUser:\s*0\b", metadata)
               and re.search(r"\bGroup:\s*0\b", metadata),
               f"Unsafe {owner} /usr/bin/{name} ownership")
        if name == "pipewire-pulse":
            ensure(re.search(r"\bType:\s*symlink\b", metadata)
                   and re.search(r'Fast link dest:\s*"pipewire"', metadata),
                   "Expected pipewire-pulse -> pipewire vendor alias")
            # The target's package, root ownership and 0755 mode are checked
            # independently in this same loop before following the alias.
        else:
            ensure(re.search(r"\bType:\s*regular\b", metadata)
                   and re.search(r"\bMode:\s*0755\b", metadata),
                   f"Missing or unsafe {owner} /usr/bin/{name} executable")
        data = fs.cat(f"/usr/bin/{name}")
        interpreter, libraries = elf_dependencies(data)
        fs.stat(interpreter)
        for library in libraries:
            ensure(any(fs.stat(folder + library, required=False) is not None
                       for folder in ("/lib/", "/usr/lib/")),
                   f"Missing shared library for {name}: {library}")
        print(f"PASS: {owner} owns {name}, aarch64/musl sha256={hashlib.sha256(data).hexdigest()}")
    ensure(inactive not in packages, f"Inactive board profile installed: {inactive}")
    ensure(len(packages) >= 48, f"Unexpectedly small APK database ({len(packages)} entries)")
    dep_path = f"/usr/lib/modules/{ABI}/modules.dep"
    fs.stat(dep_path)
    dep = fs.text(dep_path)
    base = f"/usr/lib/modules/{ABI}/extra/alcard"
    for mod in MODULES:
        fs.stat(f"{base}/{mod}.ko")
        ensure(f"extra/alcard/{mod}.ko:" in dep,
               f"depmod metadata absent for {mod}")
    firmware_hashes = {
        "/usr/lib/firmware/cardputerzero,st7789v.bin":
            "cb8a403f7f7648622b386f312a5dd3e42d706c3419e1fd5216a36289d399fbe2",
        "/usr/lib/firmware/bmi270-init-data.fw":
            "2d75e68e343a13ff99be98261dfbd99d9e8c6f267da9e3c5aeb883276ad178db",
    }
    for firmware_path, checksum in firmware_hashes.items():
        fs.stat(firmware_path)
        actual = hashlib.sha256(fs.cat(firmware_path)).hexdigest()
        ensure(actual == checksum, f"Firmware SHA256 mismatch: {firmware_path}")
    for name in (
        "BCM4343A2.raspberrypi,0-compute-module.hcd.zst",
        "brcmfmac43439-sdio.raspberrypi,0-compute-module.bin.zst",
        "brcmfmac43439-sdio.raspberrypi,0-compute-module.txt.zst",
        "brcmfmac43439-sdio.raspberrypi,0-compute-module.clm_blob.zst",
    ):
        fs.stat("/lib/firmware/brcm/" + name)
    ensure(fs.lstat("/alcard.swap", required=False) is None, "Swap file must be created on the card")
    for command in ("swapon", "swapoff", "fallocate", "mkswap", "growpart", "resize2fs", "blockdev", "sfdisk", "partx", "findmnt", "blkid", "getconf"):
        ensure(any(fs.stat(folder + command, required=False) is not None
                   for folder in ("/usr/bin/", "/usr/sbin/", "/bin/", "/sbin/")),
               f"Missing storage executable: {command}")
    verify_release_keys(fs, "/etc")
    expected_world = {CATALOG[name].pin for name in GROUPS["session-roots"]}
    expected_world.update({
        "alcard-keys", "greetd", "greetd-agreety",
        "eudev", "eudev-openrc", "udev-init-scripts-openrc",
    })
    ensure(expected_world <= world,
           f"Full image /etc/apk/world missing: {sorted(expected_world - world)}")

    for path in (
        "/usr/bin/alcard-settings", "/usr/sbin/alcard-setupd",
        "/usr/libexec/alcard/tty1-dispatch",
        "/usr/libexec/alcard/firstboot-init",
        "/usr/libexec/alcard/start-session",
        "/usr/libexec/alcard/wayland-session",
        "/usr/libexec/alcard/shell-session",
        "/usr/libexec/alcard/session-client",
        "/usr/libexec/alcard/audio-session",
        "/usr/libexec/alcard/growroot", "/etc/init.d/alcard-growroot",
        "/usr/libexec/alcard/swapfile", "/etc/init.d/alcard-swap",
        "/usr/sbin/alcard-diag", "/sbin/poweroff",
        "/usr/bin/meshterm", "/usr/bin/alcard-meshterm", "/usr/bin/alcard-camera", "/usr/bin/alcard-settings-gui", "/usr/bin/alcard-shell", "/usr/bin/alcard-polkit-agent", "/usr/bin/alcard-lock",
        "/etc/alcard/labwc-shell/rc.xml",
        "/etc/alcard/labwc-shell/environment",
        "/etc/alcard/labwc-shell/autostart",
        "/etc/pam.d/alcard-lock",
        "/etc/pam.d/alcard-greetd",
        "/etc/greetd/alcard.toml",
        "/etc/alcard/foot.ini",
        "/usr/share/kbd/consolefonts/AlcardPixel-Regular-core-8x8.psf",
        "/usr/share/fonts/alcard/AlcardPixel-Regular.ttf",
        "/usr/share/fonts/alcard/AlcardPixel-Bold.ttf",
        "/usr/share/X11/xkb/symbols/alcard",
        "/usr/share/alcard/keyboard/layouts.json",
        "/usr/share/alcard/keyboard/console/us.bmap.gz",
        "/usr/share/alcard/keyboard/console/ru.bmap.gz",
        "/usr/share/alcard/keyboard/console/es.bmap.gz",
        "/usr/share/alcard/keyboard/console/de.bmap.gz",
    ):
        fs.stat(path)
    dispatch = fs.text("/usr/libexec/alcard/tty1-dispatch")
    ensure("--needs-hello" in dispatch and "greetd" in dispatch
           and "getty" in dispatch,
           "Firstboot dispatcher cannot choose Hello/greetd/getty")

    passwd = fs.text("/etc/passwd").splitlines()
    greeter = next((row.split(":") for row in passwd
                    if row.startswith("greeter:")), None)
    ensure(greeter is not None and len(greeter) >= 4
           and 0 < int(greeter[2]) < 1000,
           "Unprivileged greetd greeter account missing or is a normal user")
    print(f"PASS: full-image APKs, fonts, Hello/greetd, tty1 dispatcher, "
          f"{active}, module ABI and firmware hashes")

    # A warning is preferable to claiming OpenRC and hardware are healthy.
    warnings = []
    for service in ("/etc/runlevels/sysinit/devfs", "/etc/runlevels/sysinit/dmesg",
                    "/etc/runlevels/sysinit/udev",
                    "/etc/runlevels/sysinit/udev-trigger", "/etc/runlevels/sysinit/udev-settle",
                    "/etc/runlevels/boot/modules",
                    "/etc/runlevels/boot/fsck", "/etc/runlevels/boot/root",
                    "/etc/runlevels/boot/localmount", "/etc/runlevels/boot/alcard-growroot",
                    "/etc/runlevels/boot/alcard-swap",
                    "/etc/runlevels/shutdown/mount-ro", "/etc/runlevels/shutdown/killprocs",
                    "/etc/runlevels/default/udev-postmount", "/etc/runlevels/default/cgroups",
                    "/etc/runlevels/default/dbus", "/etc/runlevels/default/networkmanager"):
        fs.stat(service)  # mandatory: without these, early device/module setup is incomplete
    for level in ("sysinit", "boot", "default"):
        for service in ("mdev", "mdevd", "mdevd-init", "hwdrivers"):
            ensure(fs.stat(f"/etc/runlevels/{level}/{service}", required=False) is None,
                   f"Conflicting device manager remains enabled: {level}/{service}")
        ensure(fs.lstat(f"/etc/runlevels/{level}/elogind", required=False) is None,
               f"Competing elogind OpenRC autostart: {level}/elogind")
    print("PASS: essential OpenRC services registered "
          "(devfs, dmesg, udev/trigger/settle/postmount, modules, cgroups, dbus)")
    service_name = "org.freedesktop.login1.service"
    for folder in ("/etc/dbus-1/system-services", "/run/dbus-1/system-services",
                   "/usr/local/share/dbus-1/system-services"):
        ensure(fs.lstat(f"{folder}/{service_name}", required=False) is None,
               f"Conflicting elogind activation override: {folder}")
    activation = f"/usr/share/dbus-1/system-services/{service_name}"
    for path, mode in ((activation, "0644"), ("/usr/libexec/elogind/elogind", "0755")):
        metadata = fs.lstat(path)
        ensure(re.search(r"\bType:\s*regular\b", metadata)
               and re.search(r"\bMode:\s*" + mode + r"\b", metadata)
               and re.search(r"\bUser:\s*0\b", metadata)
               and re.search(r"\bGroup:\s*0\b", metadata)
               and re.search(r"\bLinks:\s*1\b", metadata),
               f"Missing or unsafe elogind activation asset: {path}")
    lines = [line.strip() for line in fs.text(activation).splitlines()
             if line.strip() and not line.lstrip().startswith("#")]
    ensure(len(lines) == 4 and lines[0] == "[D-BUS Service]" and set(lines[1:]) == {
        "Name=org.freedesktop.login1",
        "Exec=/usr/libexec/elogind/elogind --daemon",
        "User=root",
    }, "Unexpected vendor elogind D-Bus activation")
    print("PASS: vendor D-Bus activation owns elogind; no competing OpenRC autostart")
    shadow = fs.text("/etc/shadow")
    validate_root(shadow, variant)
    uid_zero = [row.split(":")[0] for row in passwd
                if len(row.split(":")) >= 4 and row.split(":")[2] == "0"]
    ensure(uid_zero == ["root"], "Unexpected UID 0 account in fresh image")
    ssh_enabled = identity.get("developer_ssh")
    ensure(type(ssh_enabled) is bool, "Missing explicit developer SSH policy")
    ensure({"openssh", "openssh-client-default", "openssh-sftp-server", "openssh-server", "openssh-server-common-openrc", "flatpak"} <= packages.keys(),
           "Missing SSH server, sshd OpenRC service or Graphics Flatpak support")
    if ssh_enabled:
        ensure(variant == "developer", "SSH is only supported in an explicit developer image")
        ensure("openssh-server" in packages and "openssh-server-common-openrc" in packages,
               "Missing developer SSH packages")
        fs.stat("/etc/runlevels/default/sshd")
        ensure(fs.text("/etc/ssh/sshd_config") == SSH_CONFIG, "Developer SSH must use key-only policy")
        key = fs.text("/root/.ssh/authorized_keys")
        ensure(public_key(key) == key, "Unexpected developer authorized_keys")
        metadata = fs.lstat("/root/.ssh/authorized_keys")
        ensure(re.search(r"\bType:\s*regular\b", metadata)
               and re.search(r"\bMode:\s*0600\b", metadata)
               and re.search(r"\bUser:\s*0\b", metadata), "Unsafe developer authorized_keys")
    else:
        ensure(fs.stat("/root/.ssh/authorized_keys", required=False) is None,
               "Unexpected preloaded root SSH key")
        for level in ("sysinit", "boot", "default"):
            ensure(fs.lstat(f"/etc/runlevels/{level}/sshd", required=False) is None,
                   "Unexpected SSH service autostart")
    for key_type in ("rsa", "ecdsa", "ed25519"):
        ensure(fs.lstat(f"/etc/ssh/ssh_host_{key_type}_key", required=False) is None,
               "Images must not share pre-generated SSH host private keys")
    print(f"PASS: strict {variant} root credentials and explicit SSH policy")
    return warnings


def inspect_initramfs(file, temp, *, abi=ABI, config=None):
    # mkinitfs default is gzip of newc CPIO. Insist on a valid archive,
    # rather than simply checking the FAT filename exists.
    with file.open("rb") as inp:
        magic = inp.read(2)
    ensure(magic == b"\x1f\x8b",
           "Initramfs is not gzip (first release requires mkinitfs default gzip)")
    listing = temp / "cpio-files.txt"
    errors = temp / "cpio-errors.txt"
    with gzip.open(file, "rb") as source, listing.open("wb") as out, errors.open("wb") as err:
        proc = subprocess.Popen(["cpio", "-it", "--quiet"], stdin=subprocess.PIPE,
                                stdout=out, stderr=err)
        try:
            shutil.copyfileobj(source, proc.stdin, 1024 * 1024)
        finally:
            proc.stdin.close()
        code = proc.wait()
    ensure(code == 0, "Corrupt initramfs CPIO: " + errors.read_text(errors="replace")[-1500:])
    names = set(name.removeprefix("./").lstrip("/")
                for name in listing.read_text(errors="replace").splitlines())
    ensure("init" in names, "Initramfs lacks /init")
    ensure("bin/busybox" in names or "usr/bin/busybox" in names,
           "Initramfs lacks BusyBox")
    print(f"PASS: gzip+cpio initramfs, {len(names)} archive entries, /init, BusyBox")
    warnings = []
    if not any(name.startswith(f"lib/modules/{abi}/") or
               name.startswith(f"usr/lib/modules/{abi}/") for name in names):
        warnings.append("Initramfs contains no kernel modules; verify required storage drivers are built in")
    if config is None:
        config = Path(f"/usr/src/linux-headers-{abi}/.config")
    if config.is_file():
        kconfig = config.read_text(errors="replace")
        ensure("CONFIG_SWAP=y" in kconfig.splitlines(), "Cardputer kernel requires swap support")
        match = re.search(r"^CONFIG_EXT4_FS=([ym])$", kconfig, re.M)
        ensure(match is not None, f"Matching Alpine kernel config does not enable EXT4_FS: {config}")
        if match.group(1) == "y":
            print("PASS: CONFIG_EXT4_FS=y (built-in; ext4.ko not required)")
        else:
            ensure(any(name.endswith("/ext4.ko") or name == "ext4.ko" for name in names),
                   "CONFIG_EXT4_FS=m but ext4.ko is missing from initramfs")
            print("PASS: CONFIG_EXT4_FS=m and ext4.ko included in initramfs")
        for option in ("CONFIG_MMC", "CONFIG_MMC_BLOCK", "CONFIG_MMC_BCM2835",
                       "CONFIG_BLK_DEV_INITRD", "CONFIG_DEVTMPFS", "CONFIG_FW_LOADER_COMPRESS_ZSTD"):
            ensure(re.search(r"^" + option + r"=y$", kconfig, re.M),
                   f"Matching kernel must provide built-in {option} for CM0 boot/firmware")
        print("PASS: built-in CM0 microSD drivers, devtmpfs and compressed firmware support")
    else:
        raise VerificationError("Matching linux-rpi-dev .config is required to establish boot driver support")
    return warnings


def verify_release_keys(fs, etc):
    recipe = CATALOG.root / "packaging/apk/alcard-keys"
    for rsa_key in recipe.glob("*.rsa.pub"):
        ensure(fs.cat(f"{etc}/apk/keys/{rsa_key.name}") == rsa_key.read_bytes(),
               f"Incorrect APK release key: {rsa_key.name}")
    ostree_key = etc + "/apk-ostree/keys/alcard-rc.pub"
    ensure(fs._resolve(ostree_key) == etc + "/apk-ostree/keys/alcard-rc.keys",
           "Incorrect OSTree release key link")
    ensure(fs.cat(ostree_key) == (recipe / "alcard-rc.pub").read_bytes(),
           "Incorrect OSTree release key list")


def check_factory_kernel(fs, target, abi, hashes, temp):
    # Direct FAT recovery boots the pinned reserve, which may predate a kernel update.
    for fat, tree in (("vmlinuz-rpi", "vmlinuz"), ("initramfs-rpi", "initramfs.img")):
        ensure(hashlib.sha256(fs.cat(f"{target}/usr/lib/modules/{abi}/{tree}")).hexdigest()
               == hashes[fat], "FAT recovery ABI mismatch")
    if abi != ABI:
        config = temp / "factory.config"
        config.write_bytes(fs.cat(f"{target}/boot/config-{abi}"))
        return config
    return None


def inspect_atomic(fs, img, parts, identity, root_uuid, temp, board_profile):
    ensure(identity.get("profile") == board_profile, "Wrong Atomic board identity")
    ensure(identity.get("edition") == "atomic" and identity.get("variant") == "normal",
           "Expected a normal Atomic image")
    ensure(json.loads(fs.text("/boot/alcard-image.json")) == identity, "Atomic identity mismatch")
    base = alcairn_base.load() if "alcairn_base_revision" in identity else None
    if base:
        ensure(identity["alcairn_base_revision"] == base["revision"],
               "Unexpected Alcairn base revision")
    required = {"alcard-keys", "apk-ostree", "apk-ostree-oci", "alcard-hello", "alcard-board-zero-" + board_profile}
    versions = CATALOG.versions(required)
    if "alcairn_aports_revision" in identity:
        ensure(identity["alcairn_aports_revision"] == CATALOG.aports_revision,
               "Unexpected alcairn-aports revision")
        versions.update(CATALOG.versions(CATALOG.aports))
    else:
        # Last independently checked recipe versions for the single-repository images.
        versions.update({"alcard-keys": "0.1.0-r0", "apk-ostree": "0.1.0-r16",
                         "apk-ostree-oci": "1.16.11-r4", "alcard-hello": "0.1.0-r31"})
    rows = identity["deployments"]
    ensure([r["role"] for r in rows] == ["0", "1"], "Expected default and reserve deployments")
    warnings = []
    menu = dict(line.split("=", 1) for line in fs.text("/boot/loader/uEnv.txt").splitlines())
    for row, suffix in zip(rows, ("", "2")):
        ensure(re.fullmatch("[0-9a-f]{64}", row["commit"]), "Invalid deployment checksum")
        target = "/ostree/deploy/alcard/deploy/" + row["commit"] + ".0"
        args = menu["bootargs" + suffix].split()
        link, = [v[7:] for v in args if v.startswith("ostree=")]
        ensure(fs._resolve(link) == target and "alcard.version=" + row["version"] in args,
               "Wrong Atomic boot entry")
        release = fs.text(target + "/usr/lib/os-release").splitlines()
        ensure("VERSION_ID=" + row["version"] in release and "VARIANT_ID=atomic" in release,
               "Wrong Atomic edition or version")
        validate_root(fs.text(target + "/etc/shadow"), "normal")
        installed = fs.text(target + "/usr/lib/apk/db/installed")
        for key_type in ("rsa", "ecdsa", "ed25519"):
            ensure(fs.lstat(f"{target}/etc/ssh/ssh_host_{key_type}_key", required=False) is None,
                   "Atomic image contains a host private key")
        ensure(fs.lstat(target + "/etc/runlevels/default/sshd", required=False) is None,
               "SSH already enabled in factory checkout")
        if row["role"] == "0":
            world = set(fs.text(target + "/etc/apk/world").splitlines())
            ensure("P:alcard-desktop-minimal\n" not in installed and
                   not any(root.split("=")[0] == "alcard-desktop-minimal" for root in world),
                   "Active Shell deployment contains the retired minimal package")
            if base:
                profile = base["profile"]
                expected = {*profile["bootstrap"], *profile["system"],
                            *(CATALOG[name].pin for name in profile["deployment"])}
                ensure(expected <= world, f"Missing shared Atomic roots: {sorted(expected - world)}")
            ensure("alcard-keys" in world,
                   "Missing alcard-keys in active Atomic APK world")
            verify_release_keys(fs, target + "/etc")
            for name in ("openssh", "openssh-client-default", "openssh-sftp-server", "openssh-server", "openssh-server-common-openrc", "flatpak"):
                ensure(f"P:{name}\n" in installed, "Missing Atomic package: " + name)
        for name in (versions if row["role"] == "0" else required - {"alcard-keys"}):
            if row["role"] == "1":
                ensure(f"P:{name}\n" in installed, "Missing recovery package: " + name)
                continue
            ensure(f"P:{name}\nV:{versions[name]}\n" in installed,
                   "Wrong installed Atomic package: " + name)
        if row["role"] == "0" and "alcard-store" in versions:
            fs.stat(target + "/usr/bin/alcard-store")
            store = fs.text(target + "/usr/share/applications/alcard-store.desktop")
            ensure("Exec=alcard-store %f" in store.splitlines(), "Missing Store file handler")
            ensure("Icon=alcard-store" in store.splitlines(), "Wrong Store launcher icon")
            for size in (16, 24):
                fs.stat(target + f"/usr/share/icons/hicolor/{size}x{size}/apps/alcard-store.png")
            for mime in ("application/vnd.flatpak", "application/vnd.flatpak.ref", "application/vnd.flatpak.repo"):
                ensure(mime + ";" in store, "Store MIME type missing: " + mime)
            ensure("P:flatpak-libs\n" in installed, "Store needs libflatpak")
        if "P:alcard-files\n" in installed:
            if row["role"] == "0":
                for component in (
                    "libexec/alcard/opp-channel", "bin/fusermount3", "lib/udev/rules.d/69-libmtp.rules", "lib/udev/mtp-probe",
                    "lib/gio/modules/libgvfsdbus.so", "libexec/gvfs/gvfsd-fuse", "libexec/gvfs/gvfsd-mtp",
                    "libexec/gvfs/gvfs-mtp-volume-monitor", "libexec/gvfs/gvfs-udisks2-volume-monitor",
                    "libexec/udisks2/udisksd", "share/dbus-1/system-services/org.freedesktop.UDisks2.service",
                    "share/dbus-1/services/org.gtk.vfs.MTPVolumeMonitor.service",
                    "share/dbus-1/services/org.gtk.vfs.UDisks2VolumeMonitor.service",
                ):
                    fs.stat(target + "/usr/" + component)
            fs.stat(target + "/usr/bin/alcard-files")
            desktop = fs.text(target + "/usr/share/applications/alcard-files.desktop")
            ensure("Exec=alcard-files %f" in desktop.splitlines(), "Invalid Files desktop entry")
        fs.stat(target + "/usr/bin/apk-ostree")
        if row["role"] == "0" and "alcairn_aports_revision" in identity:
            fs.stat(target + "/usr/libexec/apk-ostree/boot")
            fs.stat(target + "/usr/bin/cosign")
        kernel_abi = fs.text(target + "/usr/share/kernel/rpi/kernel.release").strip()
        ensure(re.fullmatch(r"[a-zA-Z0-9][a-zA-Z0-9._+-]*", kernel_abi),
               "Invalid kernel ABI in deployed tree")
        if row["role"] == "0":
            ensure(kernel_abi == ABI, "Active deployment has the wrong kernel ABI")
        for var, file in (("kernel_image", "vmlinuz"), ("ramdisk_image", "initramfs.img")):
            data = fs.cat(menu[var + suffix])
            ensure(data and data == fs.cat(f"{target}/usr/lib/modules/{kernel_abi}/{file}"),
                   "Atomic boot payload differs from deployment")
            if row["role"] == "0" and var == "ramdisk_image":
                initrd = temp / "active-initramfs"
                initrd.write_bytes(data)
                warnings.extend(inspect_initramfs(initrd, temp))
                ensure("ostree-prepare-root" in (temp / "cpio-files.txt").read_text(),
                       "Missing active OSTree handoff")
        if row["role"] == "1":
            factory_target, factory_abi = target, kernel_abi
    profiles = identity["profiles"]
    ensure(profiles == {"alcard-shell": rows[0]["commit"]}, "Expected the active Shell profile")
    for obsolete in ("alcard-base", "alcard-console"):
        for prefix in ("/ostree/alcard-factory-repo/refs/heads/", "/ostree/repo/refs/remotes/factory/"):
            ensure(fs.lstat(prefix + f"releases/{board_profile}/" + obsolete, required=False) is None,
                   "Obsolete factory profile: " + obsolete)
    ensure('"/sysroot/ostree/alcard-factory.pub"' in fs.lstat(factory_target + "/usr/etc/apk-ostree/keys/factory.pub"),
           "Deployment must trust the factory key installed with the card")
    ensure(hashlib.sha256(fs.cat("/ostree/alcard-factory.pub")).hexdigest()
           == identity["factory_key_sha256"], "Wrong factory signing key")
    for profile, commit in profiles.items():
        branch = f"releases/{board_profile}/" + profile
        ensure(fs.text("/ostree/alcard-factory-repo/refs/heads/" + branch).strip() == commit
               and fs.text("/ostree/repo/refs/remotes/factory/" + branch).strip() == commit,
               "Offline factory repository or cached profile mismatch")
    ensure(f"refspec=factory:releases/{board_profile}/alcard-shell" in fs.text(factory_target + ".origin").splitlines(),
           "Factory recovery has the wrong update origin")
    ensure(fs._resolve("/ostree/alcard-factory") == factory_target, "Factory recovery checkout mismatch")
    ensure("pinned=true" in fs.text(factory_target + ".origin").splitlines(), "Factory checkout is unpinned")
    fat_start = parts[0][0]
    profile_valid(fat_text(img, fat_start, "/alcard.cfg"), board_profile)
    for name in ("bcm2710-rpi-cm0.dtb", "alcard.cfg"):
        ensure(hashlib.sha256(fs.cat(f"{factory_target}/boot/{name}")).hexdigest() == identity["boot_sha256"][name],
               f"FAT recovery differs from its deployment: {name}")
    for name in (*boot_files(board_profile), "cmdline-recovery.txt"):
        file = temp / "payload"
        fat_copy(img, fat_start, "/" + name, file)
        ensure(hashlib.sha256(file.read_bytes()).hexdigest() == identity["boot_sha256"][name],
               "Wrong Atomic FAT payload: " + name)
        file.unlink()
    direct = fat_text(img, fat_start, "/config-direct.txt")
    ensure("cmdline=cmdline-recovery.txt" in direct.splitlines() and
           direct == fat_text(img, fat_start, "/tryboot.txt"), "Missing direct recovery configuration")
    ensure("kernel=alcard-uboot.bin" in fat_text(img, fat_start, "/config.txt").splitlines(),
           "U-Boot is not the default")
    ordinary = fat_text(img, fat_start, "/cmdline.txt").split()
    recovery = fat_text(img, fat_start, "/cmdline-recovery.txt").split()
    ensure(f"root=UUID={root_uuid}" in ordinary and not any(v.startswith("ostree=") for v in ordinary)
           and recovery == ordinary + ["rootflags=rw", "ostree=/ostree/alcard-factory", "alcard.boot=fat"],
           "Wrong factory recovery arguments")
    config = check_factory_kernel(fs, factory_target, factory_abi, identity["boot_sha256"], temp)
    initrd = temp / "factory-initramfs"
    fat_copy(img, fat_start, "/initramfs-rpi", initrd)
    warnings.extend(inspect_initramfs(initrd, temp, abi=factory_abi, config=config))
    ensure("ostree-prepare-root" in (temp / "cpio-files.txt").read_text(), "Missing OSTree handoff")
    print("PASS: Atomic deployments, release IDs, initramfs and pinned FAT recovery")
    return warnings


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--image", required=True, type=Path)
    parser.add_argument("--profile", required=True, choices=("v5", "v5-lite"))
    parser.add_argument("--variant", default="normal", choices=("normal", "developer"))
    parser.add_argument("--atomic", action="store_true")
    args = parser.parse_args()
    img = args.image.resolve(strict=True)
    ensure(img.is_file() and not args.image.is_symlink(), "Refusing non-regular image")
    for cmd in ("e2fsck", "debugfs", "mcopy", "mtype", "mdir", "cpio"):
        ensure(shutil.which(cmd), f"Required verifier tool is missing: {cmd}")
    manifest_path = args.image.with_suffix(".json")
    ensure(manifest_path.is_file() and not manifest_path.is_symlink(),
           "Missing image JSON manifest")
    manifest = json.loads(manifest_path.read_text())
    disk_id, parts = get_partitions(img)
    verify_parent = img.parent.parent / "verify"
    ensure(not verify_parent.is_symlink(), "Unsafe verification directory")
    verify_parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix=f"image-{args.profile}-", dir=verify_parent) as work:
        temporary = Path(work)
        ext4 = temporary / "root.ext4"
        extract_partition(img, *parts[1], ext4)
        fsck(ext4)
        root_metadata(ext4, manifest, disk_id, args.profile, parts)
        fs = Ext4(ext4)
        identity = manifest.get("identity", {})
        if args.atomic:
            warnings = inspect_atomic(fs, img, parts, identity, manifest["root_uuid"], temporary, args.profile)
        else:
            warnings = inspect_root(fs, args.profile, identity, args.variant)
            initramfs = check_boot(img, parts, args.profile, fs, temporary, identity, manifest["root_uuid"])
            warnings.extend(inspect_initramfs(initramfs, temporary))
        for message in warnings:
            print(f"WARN: {message}")
    print(f"PASS: deep offline verification completed for {args.profile}")
    print("NOTE: This does not prove physical CM0 boot, DRM/keyboard probe or on-device recovery.")


if __name__ == "__main__":
    try:
        main()
    except (VerificationError, OSError, UnicodeError, ValueError, json.JSONDecodeError) as exc:
        print(f"ERROR: {exc}", file=sys.stderr)
        sys.exit(1)
