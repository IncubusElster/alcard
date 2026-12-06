#!/usr/bin/env bash
# Build signed Alcard Hello APK in the existing Alpine aarch64 Distrobox.
set -euo pipefail

ROOT="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd -P)"
source "$ROOT/scripts/package-metadata.sh"
LOCAL="$ROOT/.alcard-local"
SOURCE="${ALCARD_HELLO_SOURCE:-$ROOT}"
LIBS="$ROOT/rust/crates"
if [[ -n "${ALCARD_HELLO_SOURCE:-}" ]]; then
    SOURCE="$(cd -- "$SOURCE" && pwd -P)"
    LIBS="$SOURCE/vendor/alcairn-libs/rust/crates"
fi
PKG=alcard-hello
VER="$(alcard_package pkgver "$PKG")"
WORK="$LOCAL/work/aports/alcard/$PKG"
REPO="$LOCAL/packages/alcard/aarch64"

fail() { echo "ERROR: $*" >&2; exit 1; }

check() {
    [[ "$(apk --print-arch)" == aarch64 ]] ||
        fail "Requires Alpine aarch64 Distrobox"
    [[ "$(id -u)" != 0 ]] ||
        fail "Do not run abuild or cargo as root"

    # Distrobox shares the host's home and PATH; rustup shims from the
    # host can be found by command -v but cannot run inside Alpine musl.
    # Require and execute Alpine's native aarch64 Rust toolchain explicitly.
    [[ -x /usr/bin/cargo && -x /usr/bin/rustc ]] ||
        fail "Missing native Alpine Rust toolchain: install cargo and rust"
    /usr/bin/cargo --version >/dev/null 2>&1 ||
        fail "Alpine cargo cannot execute"
    /usr/bin/rustc --version >/dev/null 2>&1 ||
        fail "Alpine rustc cannot execute"

    for cmd in abuild python3 apk tar gzip grep; do
        command -v "$cmd" >/dev/null || fail "Missing $cmd"
    done
    apk info -e alpine-sdk >/dev/null 2>&1 || fail "Install alpine-sdk"
    [[ -s "$SOURCE/rust/Cargo.toml" && -s "$SOURCE/rust/Cargo.lock" ]] ||
        fail "Missing Rust workspace or Cargo.lock"

    if ! grep -qx 'name = "zeroize"' "$SOURCE/rust/Cargo.lock"; then
        fail "Cargo.lock is stale: regenerate and commit rust/Cargo.lock with the supported toolchain before building; APK builds use --locked"
    fi
    [[ -s "$ROOT/packaging/apk/$PKG/APKBUILD" ]] ||
        fail "Missing APKBUILD"
    for name in battery-guard alcard-battery.initd tty1-dispatch firstboot-init start-session alcard-greetd.toml alcard-settings.desktop; do
        [[ -s "$SOURCE/scripts/hello/$name" ]] || fail "Missing Hello asset: $name"
    done
    [[ -s "$SOURCE/scripts/pam/alcard-greetd.alpine" ]] || fail 'Missing Alcard login PAM profile'

    echo "==> $PKG build prerequisites OK"
}

build() {
    check
    # Keep native aarch64/musl artifacts and dependency cache away from shared
    # host rustup/Cargo state, just like the independent graphical workspaces.
    export PATH="/usr/bin:/bin:/usr/sbin:/sbin:$PATH"
    export RUSTC=/usr/bin/rustc RUSTDOC=/usr/bin/rustdoc
    unset RUSTC_WRAPPER RUSTC_WORKSPACE_WRAPPER CARGO_BUILD_TARGET CARGO_ENCODED_RUSTFLAGS RUSTFLAGS
    export CARGO_HOME="$LOCAL/cargo-home/hello-aarch64-musl"
    export CARGO_TARGET_DIR="$LOCAL/cargo-target/hello-aarch64-musl"
    (
        cd "$SOURCE/rust"
        /usr/bin/cargo build --release --locked --bins --message-format=json-render-diagnostics \
            -p alcard-settings -p alcard-setupd |
            python3 "$ROOT/tools/verify-production-build.py" build hello "$CARGO_TARGET_DIR"
    )

    mkdir -p "$WORK" "$REPO"
    cp "$ROOT/packaging/apk/$PKG/APKBUILD" "$ROOT/packaging/apk/$PKG/$PKG.post-upgrade" "$WORK/"

    python3 - "$SOURCE" "$WORK/$PKG-$VER.tar.gz" "$PKG-$VER" "$CARGO_TARGET_DIR" "$LIBS" <<'PY'
import gzip
import io
import pathlib
import sys
import tarfile

root = pathlib.Path(sys.argv[1])
output = pathlib.Path(sys.argv[2])
prefix = sys.argv[3]
target = pathlib.Path(sys.argv[4])
files = {
    "alcard-settings": target / "release/alcard-settings",
    "alcard-setupd": target / "release/alcard-setupd",
    "org.bluez.service": root / "scripts/radios/org.bluez.service",
    "bluetooth.conf": root / "scripts/radios/bluetooth.conf",
    "alcard-settings.desktop": root / "scripts/hello/alcard-settings.desktop",
    "tty1-dispatch": root / "scripts/hello/tty1-dispatch",
    "battery-guard": root / "scripts/hello/battery-guard",
    "alcard-battery.initd": root / "scripts/hello/alcard-battery.initd",
    "firstboot-init": root / "scripts/hello/firstboot-init",
    "alcard-user-dirs.sh": root / "scripts/hello/alcard-user-dirs.sh",
    "start-session": root / "scripts/hello/start-session",
    "alcard-greetd.toml": root / "scripts/hello/alcard-greetd.toml",
    "alcard-greetd.pamd": root / "scripts/pam/alcard-greetd.alpine",
}
theme_dir = pathlib.Path(sys.argv[5]) / "alcard-settings-core/themes"
palettes = sorted(theme_dir.glob("*.toml"))
if not palettes:
    raise SystemExit(f"No bundled themes in {theme_dir}")
for palette in palettes:
    files[f"themes/{palette.name}"] = palette
with output.open("wb") as target:
    with gzip.GzipFile(fileobj=target, mode="wb", filename="", mtime=0) as gz:
        with tarfile.open(fileobj=gz, mode="w|", format=tarfile.USTAR_FORMAT) as tar:
            for name, path in sorted(files.items()):
                content = path.read_bytes()
                entry = tarfile.TarInfo(f"{prefix}/{name}")
                entry.size = len(content)
                entry.mode = 0o644 if name.endswith((".toml", ".pamd", ".desktop", ".conf", ".service", ".rules")) else 0o755
                entry.uid = entry.gid = entry.mtime = 0
                tar.addfile(entry, io.BytesIO(content))
PY

    (
        cd "$WORK"
        abuild checksum
        /bin/sh -n APKBUILD || fail "Invalid APKBUILD"
        REPODEST="$LOCAL/packages" abuild -d
    )

    [[ -s "$REPO/$(alcard_package filename "$PKG")" ]] ||
        fail "Missing signed APK: $REPO/$(alcard_package filename "$PKG")"
    echo "==> Built: $REPO/$(alcard_package filename "$PKG")"
}

case "${1:-}" in
    check) check ;;
    build) build ;;
    *) fail "Usage: $0 check|build" ;;
esac
