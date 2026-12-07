#!/usr/bin/env python3
"""Stage selected recipes and Git archives from their pinned objects in a fresh directory."""
import argparse
import io
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tarfile

from package_metadata import APORTS_PACKAGES, ROOT

OVERRIDES = {"alcairn-aports": "ALCARD_APORTS_SOURCE", "alcard-shell": "ALCARD_SHELL_SOURCE",
             "alcard-camera": "ALCARD_CAMERA_SOURCE", "alcard-settings": "ALCARD_HELLO_SOURCE",
             "alcard-lock": "ALCARD_LOCK_SOURCE", "alcard-polkit-agent": "ALCARD_POLKIT_SOURCE",
             "alcard-session": "ALCARD_SESSION_SOURCE", "apk-ostree": "ALCARD_APK_OSTREE_SOURCE"}


def repository(name, revisions, work):
    override = os.environ.get(OVERRIDES[name]) if name in OVERRIDES else None
    parent = Path(os.environ.get("ALCAIRN_SOURCE_DIR", ROOT.parent))
    local = Path(override) if override else parent / name
    base = os.environ.get("ALCAIRN_GIT_BASE")
    if name == "alcard" and not local.exists() and (ROOT / ".git").exists():
        local = ROOT
    if local.exists() or override:
        # CI stages a source tree without .git. Fetch immutable objects when
        # that tree (or a shallow clone) cannot supply the requested commit.
        for revision in revisions:
            probe = subprocess.run(["git", "-C", local, "cat-file", "-e", f"{revision}^{{commit}}"],
                                   stderr=subprocess.PIPE, text=True)
            if probe.returncode:
                if override or not base:
                    raise ValueError(f"Missing {name} commit {revision} in {local}: {probe.stderr.strip()}")
                break
        else:
            return local.resolve()
    if not base:
        raise ValueError(f"Missing {name} at {local}. Set ALCAIRN_SOURCE_DIR or ALCAIRN_GIT_BASE")
    destination = work / "fetch" / name
    subprocess.run(["git", "init", "--quiet", "--bare", destination], check=True)
    subprocess.run(["git", "-C", destination, "fetch", "--quiet", "--depth=1",
                    f"{base.rstrip('/')}/{name}.git", *sorted(revisions)], check=True)
    return destination


def stage(work, packages, recipes_only):
    revision = (ROOT / "packaging/alcairn-aports.rev").read_text().strip()
    if not re.fullmatch("[0-9a-f]{40}", revision):
        raise ValueError("Invalid alcairn-aports revision")
    inputs = work / "repositories"
    inputs.mkdir()
    aports = repository("alcairn-aports", [revision], work)
    actual = subprocess.check_output([sys.executable, ROOT / "tools/lock-aports.py", aports])
    if json.loads(actual) != json.loads((ROOT / "packaging/alcairn-aports.lock.json").read_text()):
        raise ValueError("Pinned recipes differ from the package lock")
    paths = [f"alcairn/{package}" for package in packages]
    snapshot = subprocess.check_output(["git", "-C", aports, "archive", revision,
                                        "prepare-sources.py", *paths])
    with tarfile.open(fileobj=io.BytesIO(snapshot)) as archive:
        archive.extractall(work, filter="data")
    if recipes_only:
        return
    sources = {}
    for path in paths:
        recipe = (work / path / "APKBUILD").read_text()
        for name, commit in re.findall(r"^[0-9a-f]{128}  ([a-z0-9-]+)-([0-9a-f]{40})\.tar$", recipe, re.M):
            sources.setdefault(name, set()).add(commit)
    for name, commits in sources.items():
        # All selected packages share the same Git object database for a project.
        repo = repository(name, commits, work)
        (inputs / name).symlink_to(repo)
    subprocess.run([sys.executable, work / "prepare-sources.py", inputs], check=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--recipes-only", action="store_true")
    parser.add_argument("work", type=Path, help="Existing empty scratch directory")
    parser.add_argument("packages", nargs="+", choices=sorted(APORTS_PACKAGES))
    args = parser.parse_args()
    if any(args.work.iterdir()):
        parser.error("Expected an empty staging directory")
    try:
        stage(args.work.resolve(), args.packages, args.recipes_only)
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        parser.exit(1, f"Could not prepare alcairn-aports: {error}\n")
