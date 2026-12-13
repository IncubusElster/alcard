#!/usr/bin/env bash
# Alcard build entrypoint. Paths are always resolved from the repository root.
# Use the pre-provisioned Alpine aarch64 Distrobox. Never create it here.
set -euo pipefail

PROJECT_ROOT="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)"
BOX_NAME="${ALCARD_BUILD_BOX:-alcard-arm64}"

usage() {
  cat <<'HELP'
Usage: ./build.sh <command> [arguments]

Commands:
  release-dev VERSION PREVIOUS [v5|v5-lite]     Prepare a signed rcN from built APKs
  release-stable VERSION PREVIOUS [v5|v5-lite]  Prepare a signed rN from built APKs
  all-v5            Rebuild v5 APKs and build the verified Atomic card
  audit             Static check of scripts, APKBUILD and full-image package graph
  doctor            Check ARM64 Distrobox/kernel-module build environment
  kmods             Build alcard-kmods-rpi in persistent Distrobox
  firmware-check    Check ARM64 Distrobox/firmware build environment
  firmware          Build alcard-firmware-zero in persistent Distrobox
  boot-check        Check ARM64 Distrobox/Device Tree build environment
  boot              Build alcard-boot-zero board overlays APK
  bootctl           Build the signed Cardputer boot control package
  board-v5-check    Check standard v5 profile package prerequisites
  board-v5          Build alcard-board-zero-v5 package
  board-lite-check  Check v5 Lite profile package prerequisites
  board-v5-lite     Build alcard-board-zero-v5-lite package
  keyboard-check    Check alcard-keyboard-zero US/RU/ES/DE APK prerequisites
  keyboard          Build signed alcard-keyboard-zero APK
  hello-check       Check aarch64 Hello APK build prerequisites
  hello             Build signed aarch64 alcard-hello APK
  fonts-check       Check Alcard Pixel PSF2 APK prerequisites
  fonts             Build signed noarch alcard-fonts-console APK
  fonts-gui-check   Check Alcard Pixel TTF APK dependencies
  fonts-gui         Build signed Alcard Pixel TTF fonts package
  shell-check       Test SCTK/tiny-skia Shell in existing ARM64 container
  polkit-check      Test graphical polkit agent in the existing ARM64 Distrobox
  lock-check        Test session locker and PAM client in the existing ARM64 Distrobox
  shell-apk-check   Check native Shell, agent, locker and session APK prerequisites
  meshterm-apk      Build the Cardputer Zero MeshTerm APK
  files-apk         Build the standalone file manager APK
  store-apk         Build the standalone Flatpak Store APK
  camera-apk        Build the standalone camera APK
  shell-apks        Build signed Shell, GUI Settings, Files, camera, agent, locker and session APKs
  shell-install-verify Install signed session APKs in a disposable Alpine rootfs
  bsp-check         Check dependency-only BSP metapackage build prerequisites
  keys              Build signed alcard-keys APK
  bsp               Build alcard-bsp-zero signed meta APK
  verify-bsp        Verify standard v5 profile, DT and kernel DRM config
  verify-bsp-lite   Verify v5 Lite profile, DT and kernel DRM config
  install-check     Check isolated Alpine rootfs install prerequisites
  install-verify-lite Install/verify v5 Lite packages in isolated rootfs
  install-verify    Install/verify packages into disposable Alpine aarch64 rootfs
  qemu-hello-check  Check Alpine aarch64 QEMU Hello image prerequisites
  qemu-hello        Build Alpine aarch64 QEMU Hello image
  apk-ostree-oci    Build the signed OSTree native container transport APK
  apk-ostree        Build the signed apk-ostree client APK
  ostree-compose-v5 Compose and verify active (0) and reserve (1) v5 trees
  image-check-v5    Check Atomic v5 image prerequisites
  image-atomic-v5   Build and verify the Alcard Atomic v5 raw microSD image
  image-verify-v5 <release>  Verify a local Atomic v5 card by release ID
  help              Show this help

Prepare the container and install needed Alpine packages once beforehand.
Set ALCARD_BUILD_BOX to override the default container name (alcard-arm64).
Use the -v5-lite suffix for the corresponding Lite compose, image and all commands.
Sources, intermediate files and APK outputs remain in .alcard-local/.
HELP
}

case ${1:-} in
  release-dev|release-stable)
    worker="$PROJECT_ROOT/scripts/prepare-$1.sh"
    shift
    exec bash "$worker" "$@"
    ;;
esac

if [[ ( ${1:-} == image-verify-v5 || ${1:-} == image-verify-v5-lite ) && $# -eq 2 ]]; then
  exec bash "$PROJECT_ROOT/scripts/verify-image-zero.sh" "$2" "${1#image-verify-}"
fi
[[ $# -eq 1 ]] || { usage >&2; exit 2; }
profile=
case "$1" in
  help|-h|--help) usage; exit 0 ;;
  audit)          exec bash "$PROJECT_ROOT/scripts/audit-build.sh" ;;
  all-v5|all-v5-lite) exec bash "$PROJECT_ROOT/scripts/build-all-zero.sh" "${1#all-}" ;;
  doctor)         worker='build-kmods-rpi.sh'; stage='check' ;;
  kmods)          worker='build-kmods-rpi.sh'; stage='build' ;;
  firmware-check) worker='build-firmware-zero.sh'; stage='check' ;;
  firmware)       worker='build-firmware-zero.sh'; stage='build' ;;
  bootctl)         worker='build-bootctl.sh'; stage='build' ;;
  boot-check)     worker='build-boot-zero.sh'; stage='check' ;;
  boot)           worker='build-boot-zero.sh'; stage='build' ;;
  board-v5-check) worker='build-board-zero.sh'; stage='check'; profile='v5' ;;
  board-v5)       worker='build-board-zero.sh'; stage='build'; profile='v5' ;;
  board-lite-check) worker='build-board-zero.sh'; stage='check'; profile='v5-lite' ;;
  board-v5-lite)  worker='build-board-zero.sh'; stage='build'; profile='v5-lite' ;;
  keyboard-check) worker='build-keyboard-zero.sh'; stage='check' ;;
  keyboard)       worker='build-keyboard-zero.sh'; stage='build' ;;
  hello-check)    worker='build-hello.sh'; stage='check' ;;
  hello)          worker='build-hello.sh'; stage='build' ;;
  fonts-check)    worker='build-fonts-console.sh'; stage='check' ;;
  fonts)          worker='build-fonts-console.sh'; stage='build' ;;
  fonts-gui-check) worker='build-wayland-apk.sh'; stage='check'; profile='fonts-gui' ;;
  fonts-gui)       worker='build-wayland-apk.sh'; stage='build'; profile='fonts-gui' ;;
  shell-check)     worker='check-shell.sh'; stage='test' ;;
  polkit-check)    worker='check-polkit.sh'; stage='check' ;;
  lock-check)      worker='check-lock.sh'; stage='check' ;;
  shell-apk-check)  worker='build-shell-apk.sh'; stage='check'; profile='all' ;;
  meshterm-apk)     worker='build-meshterm.sh'; stage='build' ;;
  files-apk)        worker='build-shell-apk.sh'; stage='build'; profile='files' ;;
  store-apk)        worker='build-shell-apk.sh'; stage='build'; profile='store' ;;
  camera-apk)       worker='build-shell-apk.sh'; stage='build'; profile='camera' ;;
  shell-apks)       worker='build-shell-apk.sh'; stage='build'; profile='all' ;;
  shell-install-verify) worker='verify-session-install.sh'; stage='install' ;;
  qemu-hello-check) worker='build-qemu-hello-aarch64.sh'; stage='check' ;;
  qemu-hello)       worker='build-qemu-hello-aarch64.sh'; stage='build' ;;
  keys)           worker='build-keys.sh'; stage='build' ;;
  bsp-check)      worker='build-bsp-zero.sh'; stage='check' ;;
  bsp)            worker='build-bsp-zero.sh'; stage='build' ;;
  verify-bsp)     worker='verify-bsp-zero.sh'; stage='all'; profile='v5' ;;
  verify-bsp-lite) worker='verify-bsp-zero.sh'; stage='all'; profile='v5-lite' ;;
  install-check)  worker='verify-install-zero.sh'; stage='check' ;;
  install-verify) worker='verify-install-zero.sh'; stage='install'; profile='v5' ;;
  install-verify-lite) worker='verify-install-zero.sh'; stage='install'; profile='v5-lite' ;;
  apk-ostree-oci) worker='build-ostree-oci.sh'; stage='build' ;;
  apk-ostree) worker='build-shell-apk.sh'; stage='build'; profile='apk-ostree' ;;
  atomic-init) worker='build-aports.sh'; stage='build'; profile='alcairn-atomic-init' ;;
  ostree-compose-v5|ostree-compose-v5-lite) worker='build-image-zero.sh'; stage='compose'; profile=${1#ostree-compose-} ;;
  image-check-v5|image-check-v5-lite) worker='build-image-zero.sh'; stage='check'; profile=${1#image-check-} ;;
  image-atomic-v5|image-atomic-v5-lite) worker='build-image-atomic.sh'; stage='build'; profile=${1#image-atomic-} ;;
  *) usage >&2; exit 2 ;;
esac

args=("$stage")
if [[ -n $profile ]]; then
  args+=("$profile")
fi
case "$worker" in
  build-image-atomic.sh|build-image-zero.sh|build-qemu-hello-aarch64.sh|verify-session-install.sh)
    exec bash "$PROJECT_ROOT/scripts/$worker" "${args[@]}" ;;
esac
command -v distrobox >/dev/null 2>&1 || {
  echo 'Missing distrobox on the host' >&2
  exit 1
}
exec distrobox enter --no-tty --name "$BOX_NAME" -- \
  bash "$PROJECT_ROOT/scripts/$worker" "${args[@]}"
