"""Check the Cargo artifacts used by the APK builders and the installed package files."""

import argparse
import hashlib
import json
from pathlib import Path
import sys
import stat
import subprocess
import tarfile

from package_metadata import Catalog

from shell_artwork import icon_paths


BINARIES = {
    "hello": {"alcard-settings": "usr/bin", "alcard-setupd": "usr/sbin"},
    "camera": {"alcard-camera": "usr/bin"},
    "shell": {"alcard-shell": "usr/bin", "alcard-radio-helper": "usr/libexec/alcard"},
    "polkit": {"alcard-polkit-agent": "usr/bin"},
    "lock": {"alcard-lock": "usr/bin"},
}
PACKAGES = {"camera": "alcard-camera", "hello": "alcard-hello", "shell": "alcard-shell",
            "polkit": "alcard-polkit-agent", "lock": "alcard-lock"}
ASSETS = {
    "hello": {*(f"usr/share/alcard/themes/{theme.name}" for theme in
                (Path(__file__).resolve().parents[1] / "rust/crates/alcard-settings-core/themes").glob("*.toml")),
              "etc/alcard/bluetooth.conf", "etc/dbus-1/system-services/org.bluez.service",
              "usr/local/share/dbus-1/system-services/org.bluez.service",
              "usr/share/applications/alcard-settings.desktop", "usr/libexec/alcard/tty1-dispatch", "usr/libexec/alcard/firstboot-init",
              "usr/libexec/alcard/battery-guard", "etc/init.d/alcard-battery", "etc/runlevels/default/alcard-battery",
              "usr/libexec/alcard/start-session", "etc/profile.d/alcard-user-dirs.sh", "etc/greetd/alcard.toml", "etc/pam.d/alcard-greetd"},
    "camera": {"usr/share/icons/hicolor/24x24/apps/alcard-camera.png", "usr/lib/gstreamer-1.0/libgstalcardcamera.so", "usr/share/applications/alcard-camera.desktop", "usr/libexec/alcard/camera-pipeline",
              "usr/share/alcard/camera/still.yaml", "usr/share/alcard/camera/video.yaml", "usr/lib/udev/rules.d/70-alcard-camera.rules"},
    "shell": {"usr/share/polkit-1/actions/org.alcard.radio.policy",
              *(f"usr/share/alcard/icons/{path}" for path in icon_paths())},
    "polkit": set(),
    "lock": {"etc/pam.d/alcard-lock"},
}


def verify_build(lines, profile, target):
    expected = {"apk-ostree": {"apk-ostree"}, "session": {"alcard-filechooser"}}.get(profile) or set(BINARIES[profile])
    found = set()
    finished = False
    for line in lines:
        entry = json.loads(line)
        if entry["reason"] == "build-finished":
            finished = entry["success"]
        if entry["reason"] != "compiler-artifact":
            continue
        kinds = set(entry["target"]["kind"])
        if entry["profile"]["test"] or kinds & {"test", "bench", "example"}:
            raise ValueError("Test or development artifact in production build")
        if "bin" not in kinds:
            continue
        name = entry["target"]["name"]
        path = target / "release" / name
        executable = entry.get("executable")
        if (name not in expected or not executable or Path(executable).resolve() != path
                or not path.is_file() or entry["profile"]["opt_level"] == "0"):
            raise ValueError(f"Unexpected release binary {entry.get('executable')}")
        found.add(name)
    if not finished or found != expected:
        raise ValueError(f"Incomplete release build for {profile}: {sorted(found)}")


def verify_installed(root, targets):
    database = next((root / path for path in ("usr/lib/apk/db/installed", "lib/apk/db/installed",
                                              "var/lib/apk/db/installed") if (root / path).is_file()), None)
    if database is None:
        raise ValueError("Missing installed APK database")
    packages = {}
    for record in database.read_text().strip().split("\n\n"):
        fields = record.splitlines()
        package = next((line[2:] for line in fields if line.startswith("P:")), None)
        if package not in PACKAGES.values():
            continue
        files = set()
        directory = ""
        for line in fields:
            if line.startswith("F:"):
                directory = line[2:]
            elif line.startswith("R:"):
                files.add(str(Path(directory) / line[2:]))
        packages[package] = files
    for profile, binaries in BINARIES.items():
        actual = packages.get(PACKAGES[profile], set())
        expected = set(ASSETS[profile])
        for name, parent in binaries.items():
            rel = f"{parent}/{name}"
            expected.add(rel)
            directory = "hello-aarch64-musl" if profile == "hello" else "packages-aarch64-musl"
            built = targets / directory / "release" / name
            installed = root / rel
            if installed.is_symlink() or digest(built) != digest(installed):
                raise ValueError(f"Installed executable differs from release build: {rel}")
        if actual != expected:
            raise ValueError(f"{PACKAGES[profile]} package file mismatch: {sorted(actual ^ expected)}")


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").digest()


def session_receipt(source, rootfs, runtime, output):
    catalog = Catalog(source)
    local = source / ".alcard-local"
    release = local / "cargo-target/packages-aarch64-musl/release"
    files = {
        "usr/bin/alcard-shell": ("alcard-shell", release / "alcard-shell", 0o755),
        "usr/libexec/alcard/alcard-radio-helper": ("alcard-shell", release / "alcard-radio-helper", 0o755),
        "usr/libexec/alcard/alcard-filechooser": ("alcard-desktop-shell", release / "alcard-filechooser", 0o755),
        "usr/share/polkit-1/actions/org.alcard.radio.policy": (
            "alcard-shell", source / "rust/apps/alcard-shell/data/org.alcard.radio.policy", 0o644),
        "etc/dbus-1/system-services/org.bluez.service": (
            "alcard-hello", source / "scripts/radios/org.bluez.service", 0o644),
        "etc/alcard/bluetooth.conf": ("alcard-hello", source / "scripts/radios/bluetooth.conf", 0o644),
    }
    records = {}
    for path, (name, built, mode) in files.items():
        package = catalog[name]
        apk = local / "packages/alcairn/aarch64" / package.filename
        with tarfile.open(apk, "r:gz", ignore_zeros=True) as archive:
            member = archive.getmember(path)
            if not member.isfile() or (member.uid, member.gid, member.mode) != (0, 0, mode):
                raise ValueError(f"Wrong APK file or permissions: {path}")
            with archive.extractfile(member) as content:
                hashes = {"staged": hashlib.file_digest(content, "sha256").hexdigest()}
        hashes["built"] = digest(built).hex()
        for label, directory in (("clean_rootfs", rootfs), ("installed_container", runtime)):
            installed = directory / path
            info = installed.lstat()
            if not stat.S_ISREG(info.st_mode) or (info.st_uid, info.st_gid, stat.S_IMODE(info.st_mode)) != (0, 0, mode):
                raise ValueError(f"Wrong {label} file or permissions: {path}")
            hashes[label] = digest(installed).hex()
        owner = subprocess.check_output(["apk", "--root", runtime, "info", "--who-owns", "/" + path], text=True)
        identity = f"{name}-{package.version}"
        if len(set(hashes.values())) != 1 or not owner.strip().endswith(f" is owned by {identity}"):
            raise ValueError(f"Owner or SHA-256 mismatch for {path}: {owner.strip()}, {hashes}")
        records["/" + path] = {"sha256": hashes, "mode": f"{mode:04o}", "package": identity}
        print(f"PASS: built/APK/clean-rootfs/runtime {path} {hashes['built']}")
    output.write_text(json.dumps({"schema": 1, "status": "PASS",
                                  "scope": "Session binaries and radio assets in signed APKs and both installations",
                                  "files": records}, indent=2) + "\n")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="operation", required=True)
    build = sub.add_parser("build")
    build.add_argument("profile", choices=[*BINARIES, "apk-ostree", "session"])
    build.add_argument("target", type=Path)
    installed = sub.add_parser("installed")
    installed.add_argument("root", type=Path)
    installed.add_argument("targets", type=Path)
    receipt = sub.add_parser("session-receipt")
    for name in ("source", "rootfs", "runtime", "output"):
        receipt.add_argument(name, type=Path)
    args = parser.parse_args()
    if args.operation == "build":
        verify_build(sys.stdin, args.profile, args.target.resolve())
    elif args.operation == "installed":
        verify_installed(args.root, args.targets)
    else:
        session_receipt(args.source, args.rootfs, args.runtime, args.output)
