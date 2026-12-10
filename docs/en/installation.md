# Installation, first boot and login

**Language:** English · [Русский](../ru/installation.md)

> Scope: current source tree · Updated: 2026-12-09

Alcard targets Alpine 3.25 aarch64 on Cardputer Zero. Standard v5 and v5 Lite have separate Atomic images. Use the image matching the board printed on your device. Boot, the built-in display, keyboard selection and a signed Atomic update have been exercised on standard v5. The operator confirmed a clean installation of Atomic `3.25.0-rc7` on standard v5. All physical Cardputer tests use standard v5. Lite has a separate board profile and image with software verification only. The project has no Lite board and does not plan to acquire one. See [Building](building.md) and [Boot and updates](boot-updates.md).

## Write the image to microSD

Keep the factory card and use a separate microSD for the first boot. Build and verify the Atomic v5 card using the [build guide](building.md). Set `ALCARD_PROFILE` to `v5` or `v5-lite` and use the release printed by your build.

On the Linux host, inspect the card and verify the built image:

```sh
lsblk -o NAME,SIZE,MODEL,TRAN,MOUNTPOINTS
ALCARD_PROFILE=v5
ALCARD_RELEASE=3.25.0-r1
ALCARD_NAME="alcard-atomic-zero-${ALCARD_PROFILE}-${ALCARD_RELEASE}.img"
(cd .alcard-local/images && sha256sum -c "$ALCARD_NAME.sha256")
```

Unmount any mounted partitions belonging to the selected card before continuing. Set `ALCARD_SD` to the **whole card**, for example `/dev/sdX` or `/dev/mmcblkN`, not `/dev/sdX1` or `/dev/mmcblkNp1`. Writing the image replaces the card's partition table and contents.

```sh
ALCARD_SD=/dev/sdX
ALCARD_IMAGE=".alcard-local/images/$ALCARD_NAME"
sudo dd if="$ALCARD_IMAGE" of="$ALCARD_SD" bs=4M iflag=fullblock conv=fsync status=progress
sudo cmp -n "$(stat -c %s "$ALCARD_IMAGE")" "$ALCARD_IMAGE" "$ALCARD_SD"
sync
```

A successful `cmp` prints nothing and returns zero. Safely eject the card, insert it while the Cardputer is powered off, and start the device. Do not rewrite the card after it contains data you want to retain: this initial-image procedure is not an in-place update.

The graphical image includes Camera and MeshTerm. MeshTerm opens from the application menu after Hello. See the [Cap setup instructions](hardware.md#cap-lora-1262-and-meshterm).

## Use the full card capacity

The first boot runs the OpenRC service `alcard-growroot` before normal login. It extends partition 2 and its ext4 filesystem to the available end of the card, preserving the BOOT partition, the ROOT start, UUID and PARTUUID. The image's default 2048 MiB ROOT is the initial size, not the final capacity of a larger card.

The service checks the expected Alcard MBR layout and the mounted `ALCARDROOT` filesystem before making changes. An unsupported layout or a resize failure is recorded without preventing boot. It does not reboot the device automatically. If the kernel cannot update the mounted partition's size immediately, a normal reboot allows the next service run to finish growing ext4. An interrupted filesystem resize is retried rather than hidden behind an already-completed marker.

After ROOT expansion, OpenRC enables a 4 GiB swap file at `/var/alcard.swap`. Creation requires another 256 MiB of free space.

## Installed session

The Atomic image for standard v5 starts Alcard Shell under labwc. Hello sets up the account, language, keyboard, network and clock. Settings opens a borderless Wayland window below the Shell status bar on the handheld. Run `alcard-settings` for the terminal interface. Serial login remains available for recovery.
## Hello lifecycle

On a fresh image, `tty1-dispatch` invokes `firstboot-init`, which arms the first boot through `alcard-setupd --arm-firstboot` and runs:

```sh
alcard-settings --hello
```

The canonical flag is `--hello`; `--firstboot` remains an alias. Ordinary `alcard-settings` opens the installed settings browser. `--demo`, a separate demo home, and a factory-reset entry point are not current CLI features.

Hello has five steps.

1. **Welcome:** system language EN/RU/ES and keyboard selection. Original US is mandatory and first; RU, ES and DE are optional additions.
2. **Account and security:** username, display name, user password and confirmation, doas choice, optional root password and confirmation. At least one administrative route must remain available.
3. **Network:** Ethernet state, Wi-Fi discovery and optional connection through NetworkManager. The strongest available signal for each SSID determines its position. The list scrolls with the selection. Selecting a network opens a masked password field. In Hello r19, Tab shows or hides the current entry. Each new entry starts masked. Skipping network setup is supported.
4. **Date and time:** timezone and optional NTP. With the timezone highlighted, press 5 or Space for the installed zone list, F/X to move, Enter to select, and Esc to cancel. Zones appear in UTC offset order, then alphabetically. Press 7 or Tab to filter as you type. Enter keeps the filter and Esc restores the previous list. Press 6 on the time page for direct entry. Hello r18 on the 3.24.4-rc2 card uses 5 for direct entry.
5. **Review and finish:** a summary without secrets, followed by a real apply operation.

The first-boot launcher loads the original US console keymap before account/password input on tty1. Selecting future layouts does not change that input mapping while creating the account. See [Settings](settings.md) and [Fonts and keyboard](fonts-keyboard.md) for normal post-install language/layout behavior.

The backend keeps its state in `/var/lib/alcard/`: `hello.pending` records an armed setup, `hello.progress` identifies resumable account provisioning, and `hello.complete` marks successful completion. Completion is written only after provisioning and session finalization succeed. The launcher retries while setup remains pending. A partially completed apply can be resumed, but it is not a transaction with rollback: account/password changes may already have succeeded before a later failure.

Automatic arming is restricted to a fresh system without a usable administrator or ordinary user, or an existing valid pending setup. Explicit root `--hello` can also initialize an uncompleted Alpine installation with an existing root password, provided no ordinary user already exists. It cannot reconfigure an already completed installation. Do not delete markers to simulate a reset; authenticated factory reset is a separate planned feature.

## Migrate an older card

On an older Atomic card running Console or Foot, record the booted origin with `apk-ostree status --booted` and back up important files. While its signed Shell sibling is still available, run the commands below as the Hello administrator. The short name keeps the existing remote and branch prefix. A factory origin selects the Shell version shipped on that card. Select the trusted release channel separately when its update is available.

```sh
apk-ostree rebase alcard-shell --preview
apk-ostree rebase alcard-shell
apk-ostree status
```

Verify the staged origin ends in `/alcard-shell` before rebooting. Check login, home files and NetworkManager profiles on the new deployment. Keep the previous boot entry and original card until these checks pass. The Shell dispatcher ignores old overrides in `/etc/alcard/default-session`. For Classic, back up home, network profiles and local configuration, write Atomic to a separate card, complete Hello and restore the desired data.
## SSH and Flatpak

The Atomic image includes OpenSSH. On the Network page of Hello, select **Enable SSH** to start the server and enable it on later boots. The checkbox starts clear on a normal installation. Connect with the account created in Hello. The first start generates the device's host keys. An upgrade preserves the installed system's SSH configuration.

Since 3.24.4-rc4, each current base profile contains the full Alpine `openssh` package, including the outgoing SSH client and SFTP server. If an older card explicitly requested `openssh`, use `apk-ostree upgrade --uninstall=openssh` when moving to this base to retire that request in the same deployment.

Graphics includes the Alpine Flatpak client. User installations live under the user's home directory. Shell searches both user and system Flatpak desktop exports. Install the aarch64 runtime required by the application's manifest from the chosen Flatpak repository. The image ships without game assets or a preloaded application runtime.

## Enable SSH after Hello

On Atomic installations, use the following commands in a local administrator terminal if you left **Enable SSH** clear in Hello:

```sh
doas rc-update add sshd default
doas rc-service sshd start
ip -4 addr show
ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub
```

OpenRC generates the host keys at first start. Connect as the ordinary Hello user and check the host fingerprint against the device.

Factory images from 3.24.4-rc2 shipped without sshd. On such a card, layer `openssh-server openssh-server-common-openrc` through its privileged apk-ostree client, reboot into the new deployment, then enable the service as above.

## Who owns login and the session

After Hello, `tty1-dispatch` starts greetd/agreety on tty1. Agreety invokes `/usr/libexec/alcard/start-session`. The serial console uses getty.

Graphical user login uses the `alcard-greetd` PAM service. Distribution auth/account/password checks remain in place; required `pam_elogind.so type=wayland` opens the actual graphical login session before the launcher starts. The greeter uses the distribution `greetd` PAM service. The unprivileged `greeter` account has a locked password, `/sbin/nologin` and no password aging/account expiry.

The graphical launchers require a non-root user and a private `XDG_RUNTIME_DIR` established by the real login stack. They select `LIBSEAT_BACKEND=logind` and select GLES2 when the VC4 render and SPI display nodes are present, otherwise Pixman. OpenRC owns system D-Bus, cgroups and device services; elogind uses its vendor D-Bus activation path. An installed but inactive `elogind-openrc` subpackage is acceptable; a competing elogind supervisor is not. [Security](security.md) documents administration, authentication and recovery boundaries.

On graphical and console login, `xdg-user-dirs-update` initializes standard directories in the user’s home. Applications can resolve their configured locations with `xdg-user-dir PICTURES` and `xdg-user-dir VIDEOS`.

The main Graphics profile uses a private session bus, `shell-session` and `session-client`. Closing a launched Foot window does not end that session.

Daemon and early failed-PAM stderr are redirected to the root-only volatile `/run/alcard-greetd/daemon.log`; greeter/user descriptors return to the VT. The file is truncated on a new daemon start, not kept under a permanent byte cap. Treat it as local diagnostic data, not a public artifact.

## Terminal diagnostics

```sh
foot --check-config --config=/etc/alcard/foot.ini
fc-match 'Alcard Pixel:style=Regular:pixelsize=8'
```
## VM and hardware boundaries

The card-image probe boots the active, reserve and pinned recovery deployments. The login VM exercises the virtual terminal, greetd, PAM and elogind.

Use the current CI result for the source and package set being installed. Installed-package, Shell VM and physical Cardputer acceptance have separate scopes. On a standard v5, boot, automatic ROOT expansion, tty login, the Graphics desktop and PNG icons have been observed on the built-in screen. Peripheral results are recorded per device. See [Testing](testing.md) and [Current status](status.md) for the relevant gates.

## Source map

- [CLI and Hello](../../rust/apps/alcard-settings/src/main.rs), [firstboot apply boundary](../../rust/apps/alcard-settings/src/firstboot.rs).
- [Provisioning and mode finalization](../../rust/apps/alcard-setupd/src/apply.rs), [session runtime validation](../../rust/hello/alcard-setup-protocol/src/session_runtime.rs).
- [tty1 dispatcher](../../scripts/hello/tty1-dispatch), [firstboot launcher](../../scripts/hello/firstboot-init), [fixed session dispatcher](../../scripts/hello/start-session).
- [Graphics launcher](../../scripts/wayland/shell-session), [supervisor](../../scripts/wayland/session-client).
