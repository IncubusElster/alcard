#!/usr/bin/env python3
"""Create deterministic APK inputs from native release binaries and session assets."""

import argparse
import gzip
import io
import pathlib
import struct
import tarfile

from package_metadata import Catalog
from shell_artwork import icon_paths


def native_binary(path):
    if path.is_symlink() or not path.is_file():
        raise SystemExit(f"Missing or symlinked package binary: {path}")
    data = path.read_bytes()
    if (len(data) < 64 or data[:6] != b"\x7fELF\x02\x01"
            or struct.unpack_from("<H", data, 18)[0] != 183
            or b"/lib/ld-musl-aarch64.so.1\0" not in data):
        raise SystemExit(f"Expected a native dynamically linked aarch64/musl ELF: {path}")
    return path, 0o755


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=pathlib.Path, required=True)
    parser.add_argument("--profile", choices=("apk-ostree", "shell", "camera", "polkit", "lock", "session"), required=True)
    parser.add_argument("--apk-ostree-source", type=pathlib.Path, help="Checkout providing apk-ostree runtime files")
    parser.add_argument("--shell-source", type=pathlib.Path, help="Standalone Shell checkout with its shared library submodule")
    parser.add_argument("--lock-source", type=pathlib.Path, help="Locker source directory containing the Alpine PAM policy")
    parser.add_argument("--target", type=pathlib.Path, required=True)
    parser.add_argument("--output", type=pathlib.Path, required=True)
    args = parser.parse_args()
    names = {"apk-ostree": "apk-ostree", "camera": "alcard-camera", "shell": "alcard-shell", "polkit": "alcard-polkit-agent",
             "lock": "alcard-lock", "session": "alcard-desktop-shell"}
    package = names[args.profile]
    version = Catalog(args.root)[package].pkgver
    files = {}
    if args.profile == "session":
        files["alcard-filechooser"] = native_binary(args.target / "release/alcard-filechooser")
        for name in ("alcard.portal", "alcard-portals.conf", "org.freedesktop.impl.portal.desktop.alcard.service"):
            files[name] = (args.root / "scripts/wayland" / name, 0o644)
        for name in ("vc4-hdmi.conf", "HiFi.conf"):
            files[f"vc4-hdmi/{name}"] = (args.root / "scripts/wayland/vc4-hdmi" / name, 0o644)
        for name in ("shell-session", "session-client", "audio-session", "rc.xml", "kanshi.conf", "foot-window.ini", "environment", "autostart", "restore-pointer", "startup.xcursor"):
            mode = 0o755 if name in ("shell-session", "session-client", "audio-session", "autostart", "restore-pointer") else 0o644
            files[name] = (args.root / "scripts/wayland" / name, mode)
    else:
        binary = args.target / "release" / package
        files[package] = native_binary(binary)
        if args.profile == "apk-ostree":
            runtime = (args.apk_ostree_source or args.root) / "packaging/apk/apk-ostree"
            for name in ("alcard-enroll-rc", "apk-ostree-finalize", "apk-ostreed", "apk-ostree-automatic", "apk-wrapper","org.alcard.ApkOstree1.service", "org.alcard.ApkOstree1.conf"):
                files[name] = (runtime / name, 0o644 if name.endswith((".conf",".service")) else 0o755)
        if args.profile == "camera":
            for name in ("alcard-camera.png", "capture-clock.c", "pipeline", "still.yaml", "video.yaml", "alcard-camera.desktop", "70-alcard-camera.rules"):
                files[name] = (args.root / "rust/apps/alcard-camera/data" / name, 0o755 if name == "pipeline" else 0o644)
        if args.profile == "shell":
            app = args.shell_source or args.root / "rust/apps/alcard-shell"
            artwork_root = args.shell_source / "vendor/alcairn-libs" if args.shell_source else args.root
            icons = artwork_root / "assets/icons"
            for path in icon_paths():
                files[f"icons/{path}"] = (icons / path, 0o644)
            files["alcard-radio-helper"] = native_binary(args.target / "release/alcard-radio-helper")
            policy = "org.alcard.radio.policy"
            files[policy] = (app / "data" / policy, 0o644)
        if args.profile == "lock":
            app = args.lock_source or args.root / "rust/apps/alcard-lock"
            files["alcard-lock.pamd"] = (app / "data/alcard-lock.alpine", 0o644)
    if args.output.is_symlink():
        raise SystemExit(f"Refusing symlinked archive: {args.output}")
    args.output.parent.mkdir(parents=True, exist_ok=True)
    with args.output.open("wb") as raw:
        with gzip.GzipFile(fileobj=raw, mode="wb", filename="", mtime=0) as zipped:
            with tarfile.open(fileobj=zipped, mode="w|", format=tarfile.USTAR_FORMAT) as archive:
                for name, (path, mode) in sorted(files.items()):
                    if path.is_symlink() or not path.is_file():
                        raise SystemExit(f"Missing or symlinked package input: {path}")
                    content = path.read_bytes()
                    item = tarfile.TarInfo(f"{package}-{version}/{name}")
                    item.size = len(content)
                    item.mode = mode
                    item.uid = item.gid = item.mtime = 0
                    archive.addfile(item, io.BytesIO(content))
    print(f"Prepared {package}: {len(files)} native package inputs")


if __name__ == "__main__":
    main()
