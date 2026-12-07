#!/usr/bin/env python3
"""Image provenance and explicit normal/developer credential policy.

Runs only in the offline builder/verifier. No passwords, public keys or host
paths are included in the public manifest.
"""
import argparse
import base64
import csv
from datetime import datetime, timezone
import hashlib
import json
from pathlib import Path
import re
import struct
import subprocess

import alcairn_base
from package_metadata import Catalog, GROUPS, literal

BOOT_FILES = (
    "bootcode.bin", "start.elf", "fixup.dat", "vmlinuz-rpi", "initramfs-rpi",
    "bcm2710-rpi-cm0.dtb", "config.txt", "cmdline.txt", "alcard.cfg",
    "overlays/alcard-zero-v5.dtbo", "overlays/alcard-bq27220-v5.dtbo",
    "overlays/alcard-bmi270-bmm150.dtbo", "overlays/alcard-bmi270-only.dtbo",
)

SSH_CONFIG = """# Explicit Alcard developer image; host keys are generated on first boot.
PermitRootLogin prohibit-password
PasswordAuthentication no
KbdInteractiveAuthentication no
PermitEmptyPasswords no
PubkeyAuthentication yes
AuthenticationMethods publickey
AuthorizedKeysFile .ssh/authorized_keys
AllowUsers root
X11Forwarding no
Subsystem sftp internal-sftp
"""
SHA512_CRYPT = re.compile(r"\$6\$(?:rounds=[0-9]+\$)?[./0-9A-Za-z]{1,16}\$[./0-9A-Za-z]{86}")


def boot_files(profile):
    if profile == "v5":
        return BOOT_FILES + ("boot.scr", "alcard-menu.img", "alcard-uboot.bin",
                             "config-direct.txt", "tryboot.txt")
    return BOOT_FILES


def root_password(shadow):
    entries = [row.split(":") for row in shadow.splitlines() if row.startswith("root:")]
    if len(entries) != 1 or len(entries[0]) != 9:
        raise ValueError("Expected exactly one valid root entry in /etc/shadow")
    return entries[0][1]


def validate_root(shadow, variant):
    value = root_password(shadow)
    if variant == "normal":
        if not value or not value.startswith(("!", "*")):
            raise ValueError("Normal image requires a locked root password")
    elif variant == "developer":
        if SHA512_CRYPT.fullmatch(value) is None:
            raise ValueError("Developer image requires a valid SHA-512 crypt root password")
    else:
        raise ValueError("Unknown image variant")


def public_key(text):
    """Accept one bare OpenSSH public key, never options or private keys."""
    lines = [row.strip() for row in text.splitlines() if row.strip()]
    if len(lines) != 1:
        raise ValueError("Expected one OpenSSH public key")
    parts = lines[0].split()
    allowed = {"ssh-ed25519", "ssh-rsa", "ecdsa-sha2-nistp256",
               "ecdsa-sha2-nistp384", "ecdsa-sha2-nistp521"}
    if len(parts) < 2 or parts[0] not in allowed:
        raise ValueError("Expected a bare Ed25519, RSA or ECDSA public key")
    try:
        data = base64.b64decode(parts[1], validate=True)
        offset = 0

        def field():
            nonlocal offset
            if offset + 4 > len(data):
                raise ValueError("Truncated SSH public key")
            length = struct.unpack_from(">I", data, offset)[0]
            offset += 4
            if offset + length > len(data):
                raise ValueError("Truncated SSH public key")
            result = data[offset:offset + length]
            offset += length
            return result

        if field() != parts[0].encode():
            raise ValueError("SSH public key type mismatch")
        if parts[0] == "ssh-ed25519":
            if len(field()) != 32:
                raise ValueError("Invalid Ed25519 public key length")
        elif parts[0] == "ssh-rsa":
            exponent, modulus = field(), field()
            if not exponent or int.from_bytes(exponent, "big") < 3 or len(modulus) < 256:
                raise ValueError("RSA public key must have at least 2048 bits")
        else:
            curve = parts[0].removeprefix("ecdsa-sha2-")
            if field() != curve.encode():
                raise ValueError("ECDSA curve mismatch")
            point = field()
            if len(point) != {"nistp256": 65, "nistp384": 97, "nistp521": 133}[curve] or point[0] != 4:
                raise ValueError("Invalid ECDSA public point")
        if offset != len(data):
            raise ValueError("Trailing SSH public key data")
    except (ValueError, struct.error) as error:
        raise ValueError("Invalid SSH public key") from error
    # Comments are not needed in the target and can contain personal metadata.
    return f"{parts[0]} {parts[1]}\n"


def provision(root, variant, password_file=None, ssh_key_file=None):
    root = root.resolve(strict=True)
    if root == Path("/"):
        raise ValueError("An offline rootfs is required")
    shadow = root / "etc/shadow"
    text = shadow.read_text()
    current = root_password(text)
    password = None
    if variant == "developer":
        if password_file is None or password_file.is_symlink() or not password_file.is_file():
            raise ValueError("Missing regular developer password hash file")
        if password_file.stat().st_mode & 0o777 != 0o600:
            raise ValueError("dev-root-password.hash must have permission mode 0600")
        password = password_file.read_text().strip()
        if SHA512_CRYPT.fullmatch(password) is None:
            raise ValueError("Expected a single valid SHA-512 crypt hash")
    elif variant == "normal" and current == "":
        # alpine-base initializes root with an empty password.
        password = "!"
    if password is not None:
        rows = []
        for row in text.splitlines():
            fields = row.split(":")
            if fields[0] == "root":
                fields[1] = password
                row = ":".join(fields)
            rows.append(row)
        text = "\n".join(rows) + "\n"
        shadow.write_text(text)
    validate_root(text, variant)
    if ssh_key_file is not None:
        if variant != "developer":
            raise ValueError("ALCARD_DEV_SSH_KEY requires ALCARD_DEV_ROOT=1")
        if not ssh_key_file.is_absolute() or ssh_key_file.is_symlink() or not ssh_key_file.is_file():
            raise ValueError("ALCARD_DEV_SSH_KEY must be an absolute regular public-key file")
        key = public_key(ssh_key_file.read_text())
        directory = root / "root/.ssh"
        directory.mkdir(mode=0o700, parents=True, exist_ok=True)
        directory.chmod(0o700)
        target = directory / "authorized_keys"
        target.write_text(key)
        target.chmod(0o600)
        (root / "etc/ssh/sshd_config").write_text(SSH_CONFIG)
        service = root / "etc/init.d/sshd"
        if not service.is_file():
            raise ValueError("Missing openssh-server/openssh-server-common-openrc")
        link = root / "etc/runlevels/default/sshd"
        link.parent.mkdir(parents=True, exist_ok=True)
        if link.exists() or link.is_symlink():
            raise ValueError("Unexpected pre-enabled sshd service")
        link.symlink_to("../../init.d/sshd")
        # Keep this an offline file operation: a staged rootfs has no /dev and
        # must not need a host-device bind mount just to validate a public key.
        # The deep verifier checks the same key format and fixed SSH policy.
    print(f"PASS: {variant} image credentials; SSH {'enabled with public key' if ssh_key_file else 'disabled'}")


def checksum(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def source_identity(root):
    def git(*args):
        return subprocess.check_output(["git", "-c", f"safe.directory={root}", "-C", str(root), *args])
    commit = git("rev-parse", "HEAD").decode().strip()
    dirty = bool(git("status", "--porcelain", "--untracked-files=normal"))
    digest = hashlib.sha256()
    paths = set(git("ls-files", "--cached", "--others", "--exclude-standard", "-z").split(b"\0"))
    for name in sorted(paths - {b""}):
        path = root / name.decode()
        digest.update(name + b"\0")
        if path.is_symlink():
            digest.update(b"link\0" + str(path.readlink()).encode())
        elif path.is_file():
            digest.update(checksum(path).encode())
        else:
            digest.update(b"deleted")
        digest.update(b"\0")
    return {"commit": commit, "dirty": dirty, "tree_sha256": digest.hexdigest()}


def identity(root, sysroot, boot, repo, profile, variant, dev_ssh, aports_repo=None):
    catalog = Catalog(root)
    packages = {}
    database = next((sysroot / name for name in (
        "usr/lib/apk/db/installed", "lib/apk/db/installed", "var/lib/apk/db/installed",
    ) if (sysroot / name).is_file()), None)
    if database is None:
        raise ValueError("Missing installed APK database")
    for entry in database.read_text().split("\n\n"):
        fields = dict(row.split(":", 1) for row in entry.splitlines()
                      if len(row) >= 2 and row[1] == ":")
        if "P" in fields and "V" in fields:
            packages[fields["P"]] = fields["V"]
    names = ("alcard-keys", "alcard-bootctl", "alcard-kmods-rpi", "alcard-firmware-zero", "alcard-boot-zero",
             "alcard-bsp-zero", "alcard-board-zero-" + profile, *GROUPS["user"])
    if "apk-ostree" in packages:
        names += ("apk-ostree", "apk-ostree-oci")
    local = {}
    for name in names:
        package = catalog[name]
        if packages.get(name) != package.version:
            raise ValueError(f"Installed APK does not match recipe: {name}")
        directory = aports_repo if aports_repo and name in catalog.aports else repo
        local[name] = {"version": package.version, "filename": package.filename,
                       "sha256": checksum(directory / package.filename)}
    return {
        "schema": 1,
        "built_at_utc": datetime.now(timezone.utc).isoformat(timespec="seconds"),
        "profile": profile, "variant": variant, "developer_ssh": bool(dev_ssh),
        "source": source_identity(root),
        **({"alcairn_aports_revision": catalog.aports_revision} if aports_repo else {}),
        "alpine": (sysroot / "etc/alpine-release").read_text().strip(),
        "kernel": {"version": catalog.kernel_version, "abi": catalog.kernel_abi},
        "bsp_revision": literal((root / "packaging/apk/alcard-kmods-rpi/APKBUILD").read_text(), "_m5rev"),
        "firmware_revision": literal((root / "packaging/apk/alcard-firmware-zero/APKBUILD").read_text(), "_m5rev"),
        "packages": dict(sorted(packages.items())),
        "local_apks": local,
        "patches": {str(path.relative_to(root)): checksum(path)
                    for path in sorted((root / "patches/m5stack").glob("*.patch"))},
        "boot_sha256": {name: checksum(boot / name) for name in boot_files(profile)},
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    credentials = commands.add_parser("credentials")
    credentials.add_argument("--root", required=True, type=Path)
    credentials.add_argument("--variant", required=True, choices=("normal", "developer"))
    credentials.add_argument("--password-file", type=Path)
    credentials.add_argument("--ssh-key-file", type=Path)
    manifest = commands.add_parser("manifest")
    for name in ("root", "sysroot", "boot", "repo", "output"):
        manifest.add_argument("--" + name, required=True, type=Path)
    manifest.add_argument("--profile", choices=("v5", "v5-lite"), required=True)
    manifest.add_argument("--variant", choices=("normal", "developer"), required=True)
    manifest.add_argument("--dev-ssh", action="store_true")
    manifest.add_argument("--aports-repo", type=Path, help="Signed Atomic APK directory for this architecture")
    manifest.add_argument("--roles", type=Path, help="Atomic deployment inventory from compose")
    args = parser.parse_args()
    if args.command == "credentials":
        provision(args.root, args.variant, args.password_file, args.ssh_key_file)
    else:
        result = identity(args.root, args.sysroot, args.boot, args.repo, args.profile, args.variant, args.dev_ssh, args.aports_repo)
        if args.roles:
            with args.roles.open() as stream:
                result["deployments"] = list(csv.DictReader(stream, delimiter="\t"))
            with args.roles.with_name("profiles.tsv").open() as stream:
                result["profiles"] = {row["profile"]: row["commit"] for row in csv.DictReader(stream, delimiter="\t")}
            result["factory_key_sha256"] = checksum(args.roles.with_name("factory.pub"))
            result["edition"] = "atomic"
            result["alcairn_base_revision"] = alcairn_base.load(args.root)["revision"]
            result["boot_sha256"]["cmdline-recovery.txt"] = checksum(args.boot / "cmdline-recovery.txt")
        payload = json.dumps(result, indent=2, sort_keys=True) + "\n"
        args.output.write_text(payload)
        if args.roles:
            return
        target = args.sysroot / "etc/alcard/image.json"
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_text(payload)


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        raise SystemExit(f"ERROR: {error}")
