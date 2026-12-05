# Installation, first boot and login

**Language:** English · [Русский](../ru/installation.md)

> Scope: current source tree · Updated: 2026-12-03

Alcard targets Alpine 3.25 aarch64 on Cardputer Zero. Standard v5 supports Classic and Atomic; the v5 Lite builder produces Classic. Boot, the built-in display, keyboard selection and a signed Atomic update have been exercised on standard v5. Fresh installation of the current recipe remains a separate hardware test. See [Building](building.md) and [Boot and updates](boot-updates.md).

## Write the image to microSD

Keep the original factory card available for comparison and use a separate card for the first Alcard boot. Build and verify the required profile using [Building](building.md); the QEMU image is not a Cardputer image. A standard v5 image is used below. For Lite, substitute `alcard-zero-v5-lite-0.1.0` in both filenames. For Alcard Atomic on standard v5, use the matching `alcard-atomic-zero-v5-3.25.0-r1` image and checksum in both steps.

On the Linux host, inspect the card and verify the built image:

```sh
lsblk -o NAME,SIZE,MODEL,TRAN,MOUNTPOINTS
(cd .alcard-local/images && sha256sum -c alcard-zero-v5-0.1.0.img.sha256)
```

Unmount any mounted partitions belonging to the selected card before continuing. Set `ALCARD_SD` to the **whole card**, for example `/dev/sdX` or `/dev/mmcblkN`, not `/dev/sdX1` or `/dev/mmcblkNp1`. Writing the image replaces the card's partition table and contents.

```sh
ALCARD_SD=/dev/sdX
ALCARD_IMAGE=.alcard-local/images/alcard-zero-v5-0.1.0.img
sudo dd if="$ALCARD_IMAGE" of="$ALCARD_SD" bs=4M iflag=fullblock conv=fsync status=progress
sudo cmp -n "$(stat -c %s "$ALCARD_IMAGE")" "$ALCARD_IMAGE" "$ALCARD_SD"
sync
```

A successful `cmp` prints nothing and returns zero. Safely eject the card, insert it while the Cardputer is powered off, and start the device. Do not rewrite the card after it contains data you want to retain: this initial-image procedure is not an in-place update.

The graphical image includes Camera and MeshTerm. MeshTerm opens from the application menu after Hello. See the [Cap setup instructions](hardware.md#cap-lora-1262-and-meshterm).

## Use the full card capacity

The first boot runs the OpenRC service `alcard-growroot` before normal login. It extends partition 2 and its ext4 filesystem to the available end of the card, preserving the BOOT partition, the ROOT start, UUID and PARTUUID. The image's default 2048 MiB ROOT is the initial size, not the final capacity of a larger card.

The service checks the expected Alcard MBR layout and the mounted `ALCARDROOT` filesystem before making changes. An unsupported layout or a resize failure is recorded without preventing boot. It does not reboot the device automatically. If the kernel cannot update the mounted partition's size immediately, a normal reboot allows the next service run to finish growing ext4. An interrupted filesystem resize is retried rather than hidden behind an already-completed marker.

After ROOT expansion, OpenRC enables a 4 GiB swap file at `/alcard.swap` on classic or `/var/alcard.swap` on Atomic in all three installation modes. Creating it requires 4 GiB plus 256 MiB free on ROOT. On a smaller or full card the system boots without it and tries again on the next boot. Check `cat /proc/swaps`. Use `df -h /` on Classic or `df -h /sysroot` on Atomic for the physical ROOT filesystem. Diagnostic details and the supported retry route are in [Boot and updates](boot-updates.md).

## Initial image and available modes

The initial image contains Hello/Settings, console fonts and keyboard layouts, the hardware profile, both graphical session profiles, and the services needed by them. The retired `ALCARD_WITH_WAYLAND` switch is not required. Hello chooses which installed mode to retain as the default.

| Hello choice | Setup plan value | `/etc/alcard/default-session` | Login and session |
| --- | --- | --- | --- |
| Graphics | `graphics` | `alcard-shell` | greetd/agreety → PAM/elogind → labwc → supervised Shell and polkit-agent; independent locker |
| Graphics Minimal | `graphics_minimal` | `labwc` | greetd/agreety → PAM/elogind → labwc with fullscreen Foot |
| Console | `console` | `console` | getty/login → ordinary login shell; optional graphical/login packages removed |

Hello initially selects the first available mode in this order: Graphics, Graphics Minimal, Console. A user's explicit available choice survives a refresh of the checks. Unavailable choices cannot be submitted. The frontend and privileged backend independently check installed packages, executables, ownership, modes and the required PAM components. The backend repeats the check before changing accounts and before saving the selected session. When Atomic selects another signed profile, its own session components become available on the next boot. Hello verifies that the transactional client is available before applying that choice.

The older serialized plan value `graphical` still means Graphics Minimal. A saved `labwc` value still launches Foot; an upgrade does not silently reinterpret it as Shell. `start-session` accepts only the three saved values above. A missing selection defaults to Console; an unknown value is rejected.

## Hello lifecycle

On a fresh image, `tty1-dispatch` invokes `firstboot-init`, which arms the first boot through `alcard-setupd --arm-firstboot` and runs:

```sh
alcard-settings --hello
```

The canonical flag is `--hello`; `--firstboot` remains an alias. Ordinary `alcard-settings` opens the installed settings browser. `--demo`, a separate demo home, and a factory-reset entry point are not current CLI features.

Hello contains six steps:

1. **Welcome:** system language EN/RU/ES and keyboard selection. Original US is mandatory and first; RU, ES and DE are optional additions.
2. **Account and security:** username, display name, user password and confirmation, doas choice, optional root password and confirmation. At least one administrative route must remain available.
3. **Network:** Ethernet state, Wi-Fi discovery and optional connection through NetworkManager. The strongest available signal for each SSID determines its position. The list scrolls with the selection. Selecting a network opens a masked password field. In Hello r19, Tab shows or hides the current entry. Each new entry starts masked. Skipping network setup is supported.
4. **Date and time:** timezone and optional NTP. With the timezone highlighted, press 5 or Space for the installed zone list, F/X to move, Enter to select, and Esc to cancel. Press 6 on the time page for direct entry. Hello r18 on the 3.24.4-rc2 card uses 5 for direct entry.
5. **Session:** one of the three available installation modes.
6. **Review and finish:** a summary without secrets, followed by a real apply operation.

The first-boot launcher loads the original US console keymap before account/password input on tty1. Selecting future layouts does not change that input mapping while creating the account. See [Settings](settings.md) and [Fonts and keyboard](fonts-keyboard.md) for normal post-install language/layout behavior.

The backend keeps its state in `/var/lib/alcard/`: `hello.pending` records an armed setup, `hello.progress` identifies resumable account provisioning, and `hello.complete` marks successful completion. Completion is written only after provisioning and session finalization succeed. The launcher retries while setup remains pending. A partially completed apply can be resumed, but it is not a transaction with rollback: account/password changes may already have succeeded before a later failure.

Automatic arming is restricted to a fresh system without a usable administrator or ordinary user, or an existing valid pending setup. Explicit root `--hello` can also initialize an uncompleted Alpine installation with an existing root password, provided no ordinary user already exists. It cannot reconfigure an already completed installation. Do not delete markers to simulate a reset; authenticated factory reset is a separate planned feature.

## What Console removes and retains

On a fresh Atomic image, Hello runs before the first login. The backend checks `/run/ostree-booted` and the profile file `/usr/lib/alcard/default-session`, then runs `apk-ostree rebase PROFILE --cache-only` against the on-card factory repository. All three choices work offline. If the selected session changes, Hello completes account setup and requests a reboot. Accounts, home files and saved NetworkManager connections survive the switch.

| Hello | Atomic profile | Installed session |
| --- | --- | --- |
| Console | `alcard-base` | getty, TUI Settings and networking |
| Graphics Minimal | `alcard-console` | labwc and Foot |
| Graphics | `alcard-shell` | Alcard Shell with the graphical agents and the Foot fallback |

To switch later, sign in as the Hello administrator and run `apk-ostree rebase alcard-console`, inspect `apk-ostree status` and reboot. Short names follow the selected profile remote and branch prefix. An explicit `REMOTE:BRANCH` selects another source. Local package requests carry forward. U-Boot entry 0 starts the selected deployment and entry 1 the previous one. After an ordinary upgrade and reboot, these are the two normal deployments. FAT recovery starts the kernel and initramfs from FAT and uses the pinned factory deployment on ext4. Once the factory version leaves the normal pair, it appears as a third deployment marked `[pinned]` in `apk-ostree status`.

Classic Alcard removes the following installed packages with `apk del` when Hello selects Console.

```text
alcard-meshterm
alcard-camera
alcard-desktop-shell
alcard-shell
alcard-polkit-agent
alcard-lock
alcard-desktop-minimal
alcard-fonts-gui
greetd-agreety
greetd
```

Classic Hello checks that the listed packages are absent. It lets APK resolve unused dependencies and saves `console`. It does not manually prune shared libraries or the BSP. An interrupted retry skips packages already removed. Only a known dangling elogind default-runlevel link is removed by this cleanup.

Hello/Settings, console fonts, keyboard, account tools, device management, system D-Bus and NetworkManager remain available. BlueZ is also a dependency of the console-capable Hello/Settings package. Removing the graphical stack therefore does not remove normal Settings or networking. The `alcard-hello` package does not depend on greetd, labwc, Foot or Shell.

On classic Alcard both graphical choices retain the full installed package set. Graphics Minimal preserves Shell packages for inspection and repair, although its own profile does not depend on Shell. Choosing the fallback does not perform a reset, and a failed Graphics session does not automatically switch to it.

## SSH and Flatpak

Both the classic image and each current Atomic profile include OpenSSH. On the Network page of Hello, select **Enable SSH** to start the server and enable it on later boots. The checkbox starts clear on a normal installation. Connect with the account created in Hello. The first start generates the device's host keys. An upgrade preserves the installed system's SSH configuration.

Since 3.24.4-rc4, each current base profile contains the full Alpine `openssh` package, including the outgoing SSH client and SFTP server. If an older card explicitly requested `openssh`, use `apk-ostree upgrade --uninstall=openssh` when moving to this base to retire that request in the same deployment.

Graphics includes the Alpine Flatpak client. User installations live under the user's home directory. Shell searches both user and system Flatpak desktop exports. Install the aarch64 runtime required by the application's manifest from the chosen Flatpak repository. The image ships without game assets or a preloaded application runtime.

## Enable SSH after Hello

On current Classic and Atomic installations, use the following commands in a local administrator terminal if you left **Enable SSH** clear in Hello:

```sh
doas rc-update add sshd default
doas rc-service sshd start
ip -4 addr show
ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub
```

OpenRC generates the host keys at first start. Connect as the ordinary Hello user and check the host fingerprint against the device.

Factory images from 3.24.4-rc2 shipped without sshd. On such a card, layer `openssh-server openssh-server-common-openrc` through its privileged apk-ostree client, reboot into the new deployment, then enable the service as above.

## Who owns login and the session

`tty1-dispatch` is the sole inittab owner of tty1: pending Hello first, then getty for Console or greetd/agreety for an installed graphical session. A separate greetd OpenRC service must not compete for the same VT. Agreety runs the fixed `/usr/libexec/alcard/start-session`; arbitrary commands are not read from the saved selection.

Graphical user login uses the `alcard-greetd` PAM service. Distribution auth/account/password checks remain in place; required `pam_elogind.so type=wayland` opens the actual graphical login session before the launcher starts. The greeter uses the distribution `greetd` PAM service. The unprivileged `greeter` account has a locked password, `/sbin/nologin` and no password aging/account expiry.

The graphical launchers require a non-root user and a private `XDG_RUNTIME_DIR` established by the real login stack. They select `LIBSEAT_BACKEND=logind` and select GLES2 when the VC4 render and SPI display nodes are present, otherwise Pixman. OpenRC owns system D-Bus, cgroups and device services; elogind uses its vendor D-Bus activation path. An installed but inactive `elogind-openrc` subpackage is acceptable; a competing elogind supervisor is not. [Security](security.md) documents administration, authentication and recovery boundaries.

On graphical and console login, `xdg-user-dirs-update` initializes standard directories in the user’s home. Applications can resolve their configured locations with `xdg-user-dir PICTURES` and `xdg-user-dir VIDEOS`.

The main Graphics profile uses a private session bus, `shell-session` and `session-client`. Closing a launched Foot window does not end that session. Graphics Minimal starts Foot as the compositor's session client; exiting that Foot ends labwc and returns to login. Minimal does not provide the main profile's service-loss supervision.

Daemon and early failed-PAM stderr are redirected to the root-only volatile `/run/alcard-greetd/daemon.log`; greeter/user descriptors return to the VT. The file is truncated on a new daemon start, not kept under a permanent byte cap. Treat it as local diagnostic data, not a public artifact.

## Graphics Minimal and diagnostic recovery

Minimal provides fullscreen Foot with Alcard Pixel Regular/Bold TTF, no font antialiasing, zero padding and a dark palette. The target at 320×170 is 40×21 cells with two spare vertical pixels. The configured size and generated font metrics do not by themselves prove exact physical cell rendering.

These read-only checks are useful in an installed graphical environment:

```sh
foot --check-config --config=/etc/alcard/foot.ini
fc-match 'Alcard Pixel:style=Regular:pixelsize=8'
```

On Atomic, use `apk-ostree rebase alcard-console --reboot` to switch to Foot. In a configured classic VM, root can select the installed diagnostic session as follows.

```sh
mkdir -p /etc/alcard
printf 'labwc\n' > /etc/alcard/default-session
chmod 644 /etc/alcard/default-session
```

Log out and log in again through the real VT greeter. This changes a fixed login target only: it neither installs missing packages nor reruns Console cleanup. A user-facing installed-mode switch in Settings is not implemented. Use an available diagnostic VT or the guest's serial console to repair a broken selection; graphical launchers are not intended to run as root.

The development root-password option belongs to image construction and has different first-boot behavior. See [Building](building.md); do not treat a diagnostic image as a normal release image.

## VM and hardware boundaries

The serial QEMU firstboot runner uses `ttyAMA0`, where the dispatcher always uses getty after Hello, regardless of the saved graphical choice. It can check firstboot and persistence but does not exercise agreety or a graphical VT login. The separate real-login VM uses VT1, virtio DRM and keyboard input to exercise actual greetd/PAM/elogind.

Use the current CI result for the source and package set being installed. Installed-package, three-mode VM and physical Cardputer acceptance have separate scopes. On a standard v5, boot, automatic ROOT expansion, tty login, the Graphics desktop and PNG icons have been observed on the built-in screen. Full peripheral acceptance and a fresh-card test of each new image remain open. See [Testing](testing.md) and [Current status](status.md) for the relevant gates.

## Source map

- [CLI and Hello](../../rust/apps/alcard-settings/src/main.rs), [firstboot apply boundary](../../rust/apps/alcard-settings/src/firstboot.rs).
- [Provisioning and mode finalization](../../rust/apps/alcard-setupd/src/apply.rs), [session runtime validation](../../rust/crates/alcard-setup-protocol/src/session_runtime.rs).
- [tty1 dispatcher](../../scripts/hello/tty1-dispatch), [firstboot launcher](../../scripts/hello/firstboot-init), [fixed session dispatcher](../../scripts/hello/start-session).
- [Graphics launcher](../../scripts/wayland/shell-session), [supervisor](../../scripts/wayland/session-client), [Minimal launcher](../../scripts/wayland/wayland-session).
