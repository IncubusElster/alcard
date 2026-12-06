#!/usr/bin/env bash
# Build signed native runtime APKs in the existing Alpine aarch64 environment.
# No container creation, package installation, keys or privileged host changes.
set -euo pipefail
ROOT="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd -P)"
source "$ROOT/scripts/package-metadata.sh"
LOCAL="$ROOT/.alcard-local"
PROFILE="${2:-all}"
SHELL_APP="${ALCARD_SHELL_SOURCE:-$ROOT/rust/apps/alcard-shell}"
LOCK_APP="${ALCARD_LOCK_SOURCE:-$ROOT/rust/apps/alcard-lock}"
case "$PROFILE" in apk-ostree|shell|camera|polkit|lock|session|all) ;; *) echo 'Expected apk-ostree|shell|camera|polkit|lock|session|all' >&2; exit 2 ;; esac
fail() { echo "ERROR: $*" >&2; exit 1; }

check() {
    [[ "$(apk --print-arch)" == aarch64 ]] || fail 'Requires Alpine aarch64'
    [[ "$(id -u)" != 0 ]] || fail 'Never run Cargo or abuild as root'
    for tool in cargo rustc rustdoc; do
        [[ -x /usr/bin/$tool ]] || fail "Missing native /usr/bin/$tool"
    done
    /usr/bin/rustc -vV | grep -E '^host: aarch64-(unknown|alpine)-linux-musl$' >/dev/null ||
        fail 'Requires the native Alpine aarch64 Rust toolchain'
    for tool in abuild python3 pkg-config; do
        command -v "$tool" >/dev/null || fail "Missing $tool"
    done
    apk info -e alpine-sdk >/dev/null || fail 'Install alpine-sdk in the build environment'
    if [[ "$PROFILE" != apk-ostree ]]; then
        pkg-config --exists xkbcommon || fail 'Install libxkbcommon-dev'
    fi
    if [[ "$PROFILE" == camera || "$PROFILE" == all ]]; then
        pkg-config --exists gstreamer-app-1.0 gstreamer-video-1.0 || fail 'Install gst-plugins-base-dev for Camera'
        pkg-config --exists gstreamer-base-1.0 || fail 'Install gstreamer-dev for Camera'
    fi
    if [[ "$PROFILE" == polkit || "$PROFILE" == all ]]; then
        pkg-config --exists glib-2.0 gio-2.0 polkit-gobject-1 polkit-agent-1 ||
            fail 'Install glib-dev and polkit-elogind-dev'
    fi
    if [[ "$PROFILE" == lock || "$PROFILE" == all ]]; then
        apk info -e linux-pam-dev >/dev/null || fail 'Install linux-pam-dev'
        [[ -s "$LOCK_APP/data/alcard-lock.alpine" ]] || fail 'Missing Locker PAM policy'
    fi
    [[ -s "$ROOT/tools/stage-shell-apk.py" ]] || fail 'Missing package staging tool'
    # Audio clients are target runtime helpers, not Cargo build dependencies.
    # The signed-install verifier checks package ownership, ELF and mode.
    # Do not mistake the build host's PATH for the target's dependency closure.
    if [[ "$PROFILE" == shell || "$PROFILE" == all ]]; then
        for dependency in wireplumber pipewire-tools networkmanager-cli bluez polkit-elogind; do
            grep -Eq "^depends=\"([^\" ]+ )*$dependency( [^\" ]+)*\"$" \
                "$ROOT/packaging/apk/alcard-shell/APKBUILD" ||
                fail "Shell must declare the $dependency runtime dependency"
        done
        grep -Fq 'dbus>=1.16.2' "$ROOT/packaging/apk/alcard-shell/APKBUILD" ||
            fail 'Shell requires D-Bus with /etc/dbus-1/system-services precedence'
        [[ -s "$SHELL_APP/data/org.alcard.radio.policy" ]] || fail 'Missing Shell radio policy'
    fi
    if [[ "$PROFILE" == session || "$PROFILE" == all ]]; then
        for dependency in pipewire wireplumber pipewire-pulse pipewire-alsa flock kanshi; do
            grep -Eq "^depends=\"([^\" ]+ )*$dependency( [^\" ]+)*\"$" \
                "$ROOT/packaging/apk/alcard-desktop-shell/APKBUILD" ||
                fail "Graphics must declare the $dependency runtime dependency"
        done
        [[ -s "$ROOT/scripts/wayland/audio-session" ]] || fail 'Missing audio session helper'
    fi
    echo "==> Alcard runtime APK prerequisites OK ($PROFILE)"
}

build_one() {
    local profile="$1" package version apk_file work
    case "$profile" in
        apk-ostree) package=apk-ostree ;;
        shell) package=alcard-shell ;;
        camera) package=alcard-camera ;;
        polkit) package=alcard-polkit-agent ;;
        lock) package=alcard-lock ;;
        session) package=alcard-desktop-shell ;;
    esac
    version="$(alcard_package pkgver "$package")"
    apk_file="$(alcard_package filename "$package")"
    work="$LOCAL/work/aports/alcard/$package"
    [[ ! -L "$work" ]] || fail "Refusing symlinked package work directory: $work"
    mkdir -p "$work" "$LOCAL/packages/alcard/aarch64"
    local manifest="$ROOT/rust/apps/$package/Cargo.toml"
    local -a binaries=(--bins) stage_args=()
    case "$profile" in
        session) manifest="$ROOT/rust/apps/alcard-filechooser/Cargo.toml"; binaries=(--bin alcard-filechooser) ;;
        apk-ostree)
            local source_root="${ALCARD_APK_OSTREE_SOURCE:-$ROOT}"
            manifest="$source_root/rust/apps/apk-ostree/Cargo.toml"
            binaries=(--bin apk-ostree)
            stage_args=(--apk-ostree-source "$source_root")
            ;;
        polkit) manifest="${ALCARD_POLKIT_SOURCE:-$ROOT/rust/apps/alcard-polkit-agent}/Cargo.toml" ;;
        lock)
            manifest="$LOCK_APP/Cargo.toml"
            stage_args=(--lock-source "$LOCK_APP")
            ;;
        shell)
            manifest="$SHELL_APP/Cargo.toml"
            binaries=(--bin alcard-shell --bin alcard-radio-helper)
            if [[ -n "${ALCARD_SHELL_SOURCE:-}" ]]; then
                stage_args=(--shell-source "$SHELL_APP")
            fi
            ;;
    esac
    /usr/bin/cargo build --release --locked "${binaries[@]}" --message-format=json-render-diagnostics \
        --manifest-path "$manifest" |
        python3 "$ROOT/tools/verify-production-build.py" build "$profile" "$CARGO_TARGET_DIR"
    cp "$ROOT/packaging/apk/$package/APKBUILD" "$work/APKBUILD"
    python3 "$ROOT/tools/stage-shell-apk.py" --root "$ROOT" --profile "$profile" "${stage_args[@]}" \
        --target "$CARGO_TARGET_DIR" --output "$work/$package-$version.tar.gz"
    (
        cd "$work"
        abuild checksum
        /bin/sh -n APKBUILD
        REPODEST="$LOCAL/packages" abuild -d
    )
    [[ -s "$LOCAL/packages/alcard/aarch64/$apk_file" ]] ||
        fail "Signed APK missing for $package"
    echo "==> Built $apk_file"
}

case "${1:-}" in
    check) check ;;
    build)
        check
        # Distrobox shares the host home and PATH; never use its glibc rustup shims.
        export PATH="/usr/bin:/bin:/usr/sbin:/sbin:$PATH"
        export RUSTC=/usr/bin/rustc RUSTDOC=/usr/bin/rustdoc
        unset RUSTC_WRAPPER RUSTC_WORKSPACE_WRAPPER CARGO_BUILD_TARGET CARGO_ENCODED_RUSTFLAGS RUSTFLAGS
        export CARGO_HOME="$LOCAL/cargo-home/packages-aarch64-musl"
        export CARGO_TARGET_DIR="$LOCAL/cargo-target/packages-aarch64-musl"
        if [[ "$PROFILE" == all ]]; then
            for profile in shell camera polkit lock session; do build_one "$profile"; done
        else
            build_one "$PROFILE"
        fi
        ;;
    *) fail 'Usage: build-shell-apk.sh check|build [apk-ostree|shell|camera|polkit|lock|session|all]' ;;
esac
