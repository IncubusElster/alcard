#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
set -euo pipefail
case ${2:-all} in
    all) packages=(alcard-files alcard-store alcard-settings-gui alcard-shell alcard-camera alcard-polkit-agent alcard-lock alcard-desktop-shell) ;;
    shell|camera|files|store|lock|settings-gui) packages=("alcard-$2") ;;
    session) packages=(alcard-desktop-shell) ;;
    polkit) packages=(alcard-polkit-agent) ;;
    apk-ostree) packages=(apk-ostree) ;;
    *) echo 'Unknown session package profile' >&2; exit 2 ;;
esac
exec bash "$(dirname "$0")/build-aports.sh" "${1:?expected check or build}" "${packages[@]}"
