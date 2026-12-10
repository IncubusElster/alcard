#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
# Run in the recipe build directory against verified APK extractions.
set -eu
mkdir -p tree/overlays
cp board-input/boot/alcard.cfg tree/
cp kernel-input/boot/bcm2710-rpi-cm0.dtb tree/
map=kernel-input/boot/overlays/overlay_map.dtb
cp "$map" tree/overlays/
overlay_names=$(sed -n 's/^dtoverlay=\([^,]*\).*/\1/p' tree/alcard.cfg)
for name in $overlay_names; do
    case "$name" in ''|*[!a-z0-9_-]*) exit 1 ;; esac
    source=kernel-input
    case "$name" in alcard-*) source=boot-input ;; esac
    cp "$source/boot/overlays/$name.dtbo" tree/overlays/
    # An overlay map may redirect the same name for the CM0 SoC.
    for soc in bcm2835 bcm2837; do
        mapped=$(fdtget -t s "$map" "/$name" "$soc" 2>/dev/null) || continue
        case "$mapped" in '') continue ;; *[!a-z0-9_-]*) exit 1 ;; esac
        cp "kernel-input/boot/overlays/$mapped.dtbo" tree/overlays/
    done
done
(cd tree && LC_ALL=C sha256sum alcard.cfg bcm2710-rpi-cm0.dtb overlays/*) > tree.sha256
