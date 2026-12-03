#!/bin/sh
# Exercise the shipped reader and timer without a real battery or power action.
set -eu
. "$(dirname "$0")/../scripts/hello/battery-guard"
root=$(mktemp -d)
trap 'rm -r "$root"' EXIT
mkdir "$root/gauge"
reading() {
    printf '%s\n' POWER_SUPPLY_TYPE=Battery "POWER_SUPPLY_STATUS=$1" "POWER_SUPPLY_CAPACITY=$2" > "$root/gauge/uevent"
}
observe() {
    if ! battery_sample "$root"; then level=; fi
    step
    now=$((now + 1))
}
publish() { notice=$1; }
orderly_shutdown() { calls=$((calls + 1)); }
source= remaining= notice= now=0 last=0 calls=0
reading Discharging 5; observe; test "$notice" = low
reading Discharging 4; observe; test "$notice" = low
reading Discharging 3; observe; test "$notice" = 5
observe; test "$notice" = 4
reading Charging 2; observe; test "$notice" = cancel
reading Discharging 0; observe; test "$notice" = 5
reading Discharging 4; observe; test "$notice" = cancel
reading Discharging 3; observe; observe; test "$notice" = 4
now=$((now + 10)); observe; test "$notice" = 5
mkdir "$root/ac"
printf '%s\n' POWER_SUPPLY_TYPE=USB POWER_SUPPLY_ONLINE=1 > "$root/ac/uevent"
observe; test "$notice" = cancel
echo POWER_SUPPLY_TYPE=USB > "$root/ac/uevent"
observe; test -z "$level"
echo POWER_SUPPLY_ONLINE=0 >> "$root/ac/uevent"
observe; test "$notice" = 5
mkdir "$root/other"; cp "$root/gauge/uevent" "$root/other/uevent"
observe; test "$notice" = cancel
echo POWER_SUPPLY_SCOPE=Device >> "$root/other/uevent"
observe; test "$notice" = 5
reading Discharging 101; observe; test "$notice" = cancel
reading Unknown 0; observe; test -z "$level"
reading Discharging 0; echo POWER_SUPPLY_PRESENT=0 >> "$root/gauge/uevent"; observe; test -z "$level"
reading Discharging 0
for expected in 5 4 3 2 1; do observe; test "$notice" = "$expected"; test "$calls" = 0; done
observe; test "$notice" = off; test "$calls" = 1
now=$((now + 20)); observe; test "$calls" = 1
for lang in en ru es; do for state in low 5 1 cancel off; do test -n "$(battery_text "$lang" "$state")"; done; done
echo 'PASS: battery telemetry, warning, five ticks, cancellation and single orderly shutdown request'
