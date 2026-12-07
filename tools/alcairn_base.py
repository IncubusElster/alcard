#!/usr/bin/env python3
"""Export the pinned Alcairn base and configure OpenRC in an offline target."""
import argparse
import json
from pathlib import Path
import posixpath
import re
import subprocess

ROOT = Path(__file__).resolve().parents[1]
PHASES = ("bootstrap", "system", "deployment")


def names(value):
    if not isinstance(value, list) or not all(isinstance(n, str) and re.fullmatch(
            r"[a-z0-9][a-z0-9+_.-]*", n) for n in value) or len(value) != len(set(value)):
        raise ValueError(f"Invalid package or service list: {value!r}")
    return value


def validate(lock):
    if not re.fullmatch(r"[a-f0-9]{40}", lock["revision"]):
        raise ValueError("Expected a full Alcairn commit")
    profile = lock["profile"]
    if not re.fullmatch(r"[0-9]+\.[0-9]+", profile["alpine_series"]):
        raise ValueError("Invalid Alpine series")
    packages = [name for phase in PHASES for name in names(profile[phase])]
    if any(not profile[phase] for phase in PHASES) or len(packages) != len(set(packages)):
        raise ValueError("Empty or overlapping Alcairn APK phases")
    for field in ("runlevels", "deployment_runlevels", "optional_runlevels"):
        for level, services in profile[field].items():
            if level not in ("sysinit", "boot", "default", "shutdown"):
                raise ValueError(f"Unknown OpenRC runlevel: {level}")
            names(services)
    return lock


def load(root=ROOT):
    return validate(json.loads((root / "packaging/alcairn-base.lock.json").read_text()))


def configure(target, boot_services, system_only):
    root = target.resolve(strict=True)
    if root == Path("/") or any((root / p).is_symlink() for p in ("etc", "etc/init.d", "etc/runlevels")):
        raise ValueError("Expected an offline Alpine root with ordinary OpenRC directories")
    profile = load()["profile"]
    release = (root / "etc/alpine-release").read_text().strip()
    if not release.startswith(profile["alpine_series"] + "."):
        raise ValueError(f"Alpine release {release} does not match the Alcairn base")
    required = profile["runlevels"]
    required["boot"] = names(required["boot"] + boot_services)
    levels_to_apply = [(True, required), (False, profile["optional_runlevels"])]
    if not system_only:
        levels_to_apply.append((True, profile["deployment_runlevels"]))
    for mandatory, levels in levels_to_apply:
        for level, services in levels.items():
            directory = root / "etc/runlevels" / level
            if directory.is_symlink():
                raise ValueError(f"Unexpected runlevel symlink: {directory}")
            directory.mkdir(parents=True, exist_ok=True)
            for name in services:
                if not (root / "etc/init.d" / name).is_file():
                    if mandatory:
                        raise ValueError(f"Required OpenRC service missing: {name}")
                    continue
                link = directory / name
                if link.is_symlink():
                    actual = posixpath.normpath(posixpath.join("/etc/runlevels", level, str(link.readlink())))
                    if actual != "/etc/init.d/" + name:
                        raise ValueError(f"Conflicting service link: {link}")
                else:
                    link.symlink_to("../../init.d/" + name)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    lock = commands.add_parser("lock")
    lock.add_argument("checkout", type=Path)
    lock.add_argument("commit", help="Full Alcairn commit ID")
    setup = commands.add_parser("configure")
    setup.add_argument("target", type=Path)
    setup.add_argument("--system-only", action="store_true", help="Omit deployment services on mutable roots")
    setup.add_argument("--boot-service", action="append", default=[])
    args = parser.parse_args()
    try:
        if args.command == "configure":
            configure(args.target, args.boot_service, args.system_only)
        else:
            if not re.fullmatch(r"[0-9a-f]{40}", args.commit):
                raise ValueError("Expected a full Alcairn commit")
            profile = subprocess.check_output(["git", "-C", args.checkout, "show",
                                               args.commit + ":profiles/atomic-base.json"])
            print(json.dumps(validate({"revision": args.commit, "profile": json.loads(profile)}), indent=2))
    except (KeyError, TypeError, ValueError, OSError, subprocess.CalledProcessError) as error:
        parser.exit(1, f"ERROR: {error}\n")
