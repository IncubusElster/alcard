#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
# Run the ignored integration test with a private XDG home, Flatpak and D-Bus.
set -eu
test_binary=$(realpath "${1:?pass the compiled alcard-settings-core unit test binary}")
test_name=settings::access::tests::isolated_flatpak_and_portals
"$test_binary" --list | grep -Fx "$test_name: test" >/dev/null
scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT
export ALCARD_FLATPAK_FIXTURE="$scratch" HOME="$scratch/home"
export XDG_DATA_HOME="$scratch/data" XDG_CONFIG_HOME="$scratch/config" XDG_CACHE_HOME="$scratch/cache" XDG_RUNTIME_DIR="$scratch/run"
export FLATPAK_SYSTEM_DIR="$scratch/system" FLATPAK_CONFIG_DIR="$scratch/etc-flatpak"
unset FLATPAK_USER_DIR DBUS_SESSION_BUS_ADDRESS
mkdir -p "$HOME" "$XDG_RUNTIME_DIR"
chmod 700 "$XDG_RUNTIME_DIR"
cd "$scratch"
mkdir -p runtime/files runtime/usr app/files/bin app/export/share/applications
ref=org.alcard.AccessPlatform/$(flatpak --default-arch)/stable
printf '[Runtime]\nname=org.alcard.AccessPlatform\nruntime=%s\nsdk=%s\n' "$ref" "$ref" >runtime/metadata
printf '[Application]\nname=org.alcard.AccessTest\nruntime=%s\nsdk=%s\ncommand=game\n[Context]\nsockets=wayland;pulseaudio;\ndevices=dri;\nfilesystems=xdg-documents:ro;\n[Environment]\nMODE=original\n' "$ref" "$ref" >app/metadata
touch runtime/usr/fixture app/files/bin/game
flatpak build-export --runtime repo runtime stable >/dev/null
flatpak build-export repo app stable >/dev/null
flatpak remote-add --user --no-gpg-verify isolated "file://$scratch/repo"
flatpak install --user -y isolated org.alcard.AccessTest >/dev/null
dbus-run-session -- "$test_binary" --ignored --exact "$test_name" --nocapture
