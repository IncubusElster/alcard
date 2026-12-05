# SPDX-License-Identifier: GPL-3.0-or-later
# Installed under U-Boot's higher-priority boot.scr.uimg name. Unmanaged
# firmware configurations still execute their original boot.scr and menu.
setenv bootctl_slot
if fdt addr ${fdt_addr} && fdt get value fwargs /chosen bootargs; then
    for arg in ${fwargs}; do
        if test "${arg}" = "alcard.slot=a"; then setenv bootctl_slot a; fi
        if test "${arg}" = "alcard.slot=b"; then setenv bootctl_slot b; fi
    done
fi
setenv bootctl_script boot.scr
if test -n "${bootctl_slot}"; then setenv bootctl_script alcard-${bootctl_slot}/boot.scr; fi
if fatload mmc ${devnum}:1 ${scriptaddr} ${bootctl_script} && iminfo ${scriptaddr}; then
    echo "Alcard boot script: ${bootctl_script}"
    source ${scriptaddr}
fi
