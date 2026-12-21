# Settings and system configuration

**Language:** English · [Русский](../ru/settings.md)

> Scope: current source tree · Updated: 2026-12-20

Settings opens a borderless Wayland window below the Shell status bar on the handheld. Run `alcard-settings` for the terminal interface. The application uses the Shell theme, pixel font and selection highlight. Enter/4 opens a row, F/X moves the selection and Escape returns to the previous page. Lists load on entry and reload after changes. The Network list also refreshes automatically. Its active connection uses the third softkey for a menu. Tab opens the filter in the time zone picker. The home page starts with its settings list. Inside a section the header shows its path, such as **Language & keyboard / System language**.

```sh
alcard-settings
alcard-settings --help
```

`alcard-settings --hello` is the guarded first-boot wizard, described in [Installation](installation.md). It is not a way to reset or reconfigure an already completed installation. The TUI needs an interactive input and output terminal; 40×21 is the compact target.

On Atomic, open **System → System updates** to see the running version and check the enrolled channel. The update includes the signed U-Boot bundle on standard v5. A bootloader-only update offers the same install action. A Hello administrator can install the available release and choose a later reboot or confirm installation with an immediate reboot. The progress view names the current stage. During a cold check, Settings shows the metadata phase and the bytes received for the current transfer. APK index refresh has its own phase. The installed 3.24.4-rc13 bridge reports native transfer counters, but its Settings rounds small transfers to 0.0 MiB. After the first boot into the updated 3.25 client, sub-KiB transfers are shown in bytes. Registry downloads show bytes received and a percentage of the compressed content missing from the local cache when the image manifest supplies sizes. An animated bar indicates activity during verification, local preparation and boot file updates, or when the transfer total is unknown. A registry check verifies the Cosign-signed manifest. Checks resolve layered requests against the installed base. An exact plan for a changed OCI base requires preview or installation. Both Settings views use the prepared or staged version and disable conflicting actions while the backend is busy, including an external lock. When the base stays current, **APK changes** lists changed packages and dependencies with their installed and proposed versions. A dash marks an addition or removal. If the OS also changes, the list shows changes to explicitly layered APKs alongside the available OS version. After staging an update or switching channels, **Reboot** uses the update service’s existing administrator authorization. **Later** keeps the prepared version for the next boot. Press Esc or 8 to cancel a check. OSTree uses zero network retries and a 20-second low-speed window for HTTP. Settings also cancels metadata checks after 90 seconds without transfer progress. An interrupted check can be retried. The next boot version appears after installation. The terminal equivalents are `apk-ostree system-update --check`, `apk-ostree system-update` and `apk-ostree status`.

On a standard v5 running `3.24.4-rc13`, you can run the separate 3.24 Settings build before the first check. This command downloads the signed APK and runs Settings as your current user. Open **System → System updates** to check and install through the existing system service. After reboot, open Settings from the menu.

```sh
(
    set -e
    work=$(mktemp -d)
    trap 'rm -rf -- "$work"' EXIT
    package="$work/alcard-settings-bridge-3.24.4-r0.apk"
    wget -O "$package" "https://alcard.166-1-227-122.sslip.io/apk/v3.24/alcard/aarch64/${package##*/}"
    apk verify "$package"
    apk extract --no-chown --destination "$work" "$package"
    "$work/usr/bin/alcard-settings-bridge"
)
```

**System → Update channel** shows the device image, version and selected channel for the next boot as plain text. Only alternative channels declared by the target are selectable below. Select and confirm `dev` for release candidates, `stable` for stable releases across Alpine series, or `3.25` for stable 3.25.x releases only. This stages the signed release for the existing profile with its requested packages and leaves reboot to the user. Future system updates follow that channel. On a factory installation first configure the signed public remote with `doas alcard-enroll-rc`. Selecting a channel before its first publication leaves the current deployment in place. The CLI equivalent is `apk-ostree system-update --channel=stable`.

Each board installs its own `/usr/lib/apk-ostree/target.json`. Hello reads the target name offline. Settings and `apk-ostree system-update --channel=dev` select the signed ref and OCI image for that board. The factory remote supplies offline recovery. Registry history and signatures come from GHCR. The signed Ed25519 remote is an independent alternative. Older clients need a trusted transition release containing the new client, board package, Cosign public key and helper before switching.

**System → Bootloader** shows the board, running U-Boot, default and available bundle when `alcard-bootctl` is installed. Stage, trial on reboot, confirm and cancel use the same checks as the CLI. [Boot and recovery](boot-updates.md)

## Flatpak apps

On Atomic, **Flatpak apps** appears in the main Settings menu when the Flatpak client is installed. OpenGalaxy has two game launchers and appears once in this list. Open the app to see its full ref and installation. Each installed branch and installation has its own pair of permission views.

Use **Store → Updates** or run `flatpak update --user` to update applications and runtimes for your account. Manage permissions in Settings.

**Declared permissions** come from the installed app metadata. **Effective permissions** show the sandbox context Flatpak resolves for the current user, including overrides. Each socket, device and filesystem has its own row. D-Bus entries identify the bus, name and policy. Select a row to read a long value. These views are read-only. Portal decisions and access to individual documents are tracked separately.

Open **App access** under the installed ref. The seven collapsible groups cover basic permissions, files and folders, devices and USB filters, D-Bus, portal decisions, selected documents and advanced rules. F/X or the vertical arrows select a row, Enter/4 expands a group or shows rule details, Space/5 toggles a checkbox, and Z/C or the horizontal arrows change a mode inline. On an environment variable, 5 edits its value. Use the **+** rows to enter a custom path, bus name, USB filter, variable, persistent path or generic policy.

Changes are saved immediately for the current user and app ID, across its installed branches. Restart the app to use new sandbox settings. The status line identifies the source of the selected rule. Use 7 to remove your override for that row and inherit the current defaults. **Reset my sandbox rules** clears the app’s private overrides after confirmation. Filesystem rows describe individual rules. Parent paths and more specific exceptions also affect access. Likewise, “All devices” and an entire D-Bus socket give broader access than an individual device or bus-name rule. “Create” grants read/write access and creates a missing directory. An inherited persistent directory can be inspected; Flatpak offers no per-path deny for this setting.

**Portal decisions** lists recorded resources. Z/C changes recognized choices, 5 toggles binary choices, including individual inhibit permissions, and 7 forgets the selected resource decision for this app. Inhibit flags share one resource, so resetting it restores all its defaults. Opaque records can be inspected or forgotten. **Selected documents** shows grants from the document portal. Select a document and confirm to revoke this app’s rights while retaining the original file and grants to other apps. A sandbox reset preserves both portal decisions and document grants.

## Navigation

| Context | Keys | Result |
| --- | --- | --- |
| List | Up/Down | Select a row, skipping headings |
| List | Enter/4 | Open, edit, choose or perform the row’s action |
| Current connection | 4 / 5 / 6 / 7 | Profile / disconnect / menu / information |
| Other terminal rows | Tab / 6 | Move down / refresh the page |
| Lists outside the network overview | Space/5 | Secondary action where shown, otherwise activate the row |
| List | Esc/8, Backspace or Shift+Tab | Return; exit from the top level |
| Text/password field | Ordinary characters, digits 4–8 and Space | Enter text, not softkey actions |
| Text/password field | Backspace | Delete the last character |
| Text/password field | Enter / Esc | Submit / discard the edit |
| Choice | Up/Down/Tab, then Enter/4 | Choose a value |
| Confirmation | Enter/4 / Esc/8 | Confirm / cancel |

The footer describes the current context. TUI Tab moves focus outside the timezone picker; it is not the graphical Shell's slot-6 alias. Shell F3/7 bindings also do not define TUI shortcuts. Ctrl+C exits or requests cancellation where supported. During an external authentication prompt, Ctrl+C belongs to the foreground command; the TUI restores its terminal screen afterward.

Inventory reads and most service actions run outside the render loop. A pending read can be left with Back. Wi-Fi connection and Bluetooth pairing have explicit cancellation paths; Back does not promise to undo every already submitted system operation. Failed or unavailable services are shown as such, rather than as an invented disabled state.

## Main menu

| Section | Implemented rows and actions |
| --- | --- |
| System | Edit hostname; view current user, Alpine version and kernel version |
| Language and keyboard | One system language; retained layouts; fixed US boot layout; graphical switching hint; active console layout when running on a numbered Linux VT |
| Date and time | Timezone, NTP on/off, local date/time; manual time is editable only with NTP disabled |
| Network | Wi-Fi power, Ethernet/Wi-Fi interfaces, nearby networks, connection state and saved profiles |
| Bluetooth | Adapter power, discovery, device details, pairing, connection/disconnection and removal |
| Display and power | Available brightness control and battery percentage; Shell idle and battery-policy preferences when Shell is installed |
| Sound | Current default output volume and mute; choose an available PipeWire audio sink |
| Appearance | Shared theme (Graphite by default), local TOML palettes and accent colour. Shell also offers solid/outline icons |
| Flatpak apps | Installed applications and sandbox permissions when Flatpak is present |

There is no “Alcard version” row. Account creation/password administration belong to first boot; installed-mode switching, factory reset and a package manager are not current Settings features.

## System, language and keyboard

Hostname accepts 1–63 ASCII letters, digits or hyphens, with no leading or trailing hyphen. The backend changes the running hostname and `/etc/hostname`.

The system language choices are English, Russian and Spanish. The backend writes the validated locale into `/etc/profile.d/alcard-locale.sh`. Settings reloads its language after an operation and requests a reload of the invoking user's installed Shell. The Shell/shared configuration loader honours an explicit CLI locale first, then the system language, then the older per-user locale field or environment/default fallback. Normal Settings exposes one system-language setting, not competing per-application language selectors. Already-running third-party applications may need a new login/start to inherit the environment.

Settings, Shell, locker and polkit-agent share `alcard_l10n::Locale`. Automatic fallback uses the first non-empty variable in `LC_ALL`, `LC_MESSAGES`, `LANG` order, recognizes supported language prefixes without case sensitivity and falls back to English for an unsupported value. An explicit system/CLI language still takes precedence. The JSON catalogs and application-specific labels retain EN/RU/ES text.

Camera also reads the system language when opened. Shell passes its current language to every new application, including programs launched through Foot. Gettext applications receive English as the fallback. MeshTerm 1.0.2 ships an English-only interface. Messages from other nodes keep their original text.

Original US cannot be removed and stays first. RU/ES/DE can be enabled or disabled. Their letter mappings change while the original symbol layer is retained. The saved selection is `/etc/alcard-keyboards`; generated XKB settings are in `/etc/alcard/keyboard-xkb.env`. Multiple graphical layouts use Alt+Shift after the next login. The boot console remains US. On a numbered Linux VT, Settings can temporarily load one of the retained console layouts and records it in `/run/alcard-active-layout`; a terminal emulator does not expose this VT-only row. See [Fonts and keyboard](fonts-keyboard.md).

## Date and time

Timezone is an installed IANA zone such as `America/Montevideo`. The backend validates the name and zone file before updating `/etc/localtime` and `/etc/timezone`. In Settings and Hello, the list is ordered by current UTC offset (including daylight saving time), then alphabetically by IANA name. Press 7 or Tab to open the filter above the softkeys. Graphical Settings also accepts controller Y. Typing a city, zone name or offset immediately hides other rows. Backspace updates the list, Enter keeps the filter, and Esc restores the previous filter and selection. Choose the installed timezone from the list with F/X or the arrow keys and confirm with Enter. Settings requests administrator authentication to save it.

NTP uses the installed OpenRC service, preferring `chronyd` and falling back to `ntpd`. Toggling it changes both the running service and its default-runlevel registration. Manual local time uses the exact format `YYYY-MM-DD HH:MM:SS`, is validated by `date`, and is rejected while either NTP service is enabled/running. If `/dev/rtc0` exists, successful manual time setting also writes the hardware clock in UTC.

## NetworkManager

NetworkManager owns Wi-Fi/Ethernet connections, DHCP, saved profiles and network secrets in Hello and installed Settings. Inventory and profile operations use fixed `/usr/bin/nmcli` with structured arguments, not command-shell interpolation. Cancellable Wi-Fi activation uses the system D-Bus API. The underlying Wi-Fi implementation is NetworkManager's responsibility; Alcard no longer starts a separate standalone `wpa_supplicant`/DHCP workflow alongside it.

**Saved networks** opens the profile list. **Current network** and **Available networks** are headings that navigation skips. On an active Wi-Fi or Ethernet connection, press 4 to edit its profile, 5 to confirm disconnection, 6 for autoconnect and DHCP options, or 7 (Tab, controller Y) for interface and IP details. The Wi-Fi menu also offers **Forget** with confirmation. Disconnect targets the displayed activation. Profile changes use its UUID.

Press 4 on an available network to connect. Wi-Fi entries show SSID, signal and security. Each adapter lists the strongest entry per visible SSID and omits its current SSID. The Wi-Fi switch follows the list when a managed adapter exists. The first view uses NetworkManager’s cache. Background scans repeat after 15 seconds while the list is open and can fall back to the cache if policy denies scanning.

Selection follows the adapter and SSID when signal strength changes. If the target disappears, focus returns to **Saved networks**. Password entry and confirmation suspend refresh and discard pending results. The dialog retains the original adapter and SSID throughout the operation.

For WPA/WPA2/WPA3 Personal and WEP, both Settings frontends open a masked Wi-Fi password field. Enter submits and Esc cancels. Open and Enhanced Open (OWE) networks only need confirmation. Enterprise networks require an existing compatible profile. When a password is supplied, a new activation excludes open access points with the same SSID.

A temporary D-Bus agent supplies the password only to the expected NetworkManager owner for this connection. Passwords stay out of command arguments. Settings reuses compatible saved profiles and restricts new ones to the current user through [NetworkManager connection permissions](https://networkmanager.dev/docs/api/latest/settings-connection.html). These profiles require an active login. Hello runs as root before login and creates system profiles. Editing or forgetting a shared profile can still require administrator authentication. Activation does not check Internet access.

The cancellable client tracks the exact `ActiveConnection` returned by its activation request and the unique service owner. Cancellation or timeout revokes its pending secret and requests deactivation of that object; it never disconnects by interface or saved-profile UUID. An already connected matching network is left active. A delayed reply can be cleaned up by a bounded background operation. If NetworkManager has not returned the handle or acknowledged cleanup, the caller receives an explicit unconfirmed-cancellation result rather than a guarantee that the connection stopped. A restarted daemon or a different connection is not a substitute cancellation target.

Starting a new activation may replace the previous connection. Cancellation does not restore it. Hello and both Settings frontends use the same cancellable `network::connect_until` path.

Saved Ethernet/Wi-Fi profiles are selected by UUID. The profile page supports:

- activation and autoconnect on/off;
- an IPv4 address with prefix, gateway and IPv4 DNS values;
- switching back to DHCP;
- forgetting a profile after confirmation.

Setting an address selects manual IPv4. Returning to DHCP clears the manual address/gateway/DNS and restores automatic DNS. After editing, explicitly activate the profile to apply it to the device. IPv6 information is visible, but a full IPv6 editor, VPN and enterprise Wi-Fi configuration are not implemented in this UI.

The upgrade hook imports only the known single Wi-Fi profile format created by older Alcard Hello versions. It retains original files, enables `dbus` and `networkmanager`, and removes the old `networking`/standalone `wpa_supplicant` runlevel ownership for the next boot. Unrecognised legacy data is rejected instead of guessed. This is a compatibility path, not the current connection backend.

## Bluetooth

Settings and [Files](desktop.md) share the BlueZ pairing agent from `alcard-bluetooth`. Start a file transfer in Files.

Settings uses BlueZ: power, bounded discovery and device actions through `bluetoothctl`, with a dedicated D-Bus agent for pairing. Devices are grouped under **Paired** and **Available**. The detail page offers Pair for a new device, Connect for a paired offline device and Disconnect for a connected device. Paired devices also offer Forget. Removing a device requires confirmation. When a code must be typed on the remote device, Settings shows the code and only offers cancellation.

The pairing agent supports PIN, passkey and numeric confirmation, binds requests to the selected device and the unique BlueZ service owner, and unregisters when finished. Daemon `Cancel` closes the outstanding prompt and resolves its pending callback; `Release` also ends the registered session. User cancellation requests `CancelPairing`; it does not claim to revoke an already completed pairing. Pairing and connection are distinct operations. A missing controller/service or denied permission is an unavailable result. Physical Bluetooth interoperability is still an acceptance item.

Interactive rejections and cancellations use the BlueZ `Rejected` and `Canceled` error names. A cancellation queued during agent registration prevents a subsequent `Pair` call. Discovery and registration still use the existing per-method timeout of 90 seconds; they do not yet have immediate cancellation, and connection establishment has no separate global deadline. These pre-pair responsiveness limits are distinct from closing an active pairing prompt.

The shared installed Bluetooth configuration disables automatic adapter power-on (`AutoEnable=false`). Shell quick settings can list/toggle radios but do not contain this pairing UI; see [Desktop](desktop.md).

## Display, power and sound

In **Display and power**, highlight a numeric setting and press Left/Right or Z/C. In graphical Settings you can also use the controller D-pad. The value appears on the right, for example `< 75% >` or `< 300 s >`. Each press changes brightness or a battery threshold by five percentage points, or a timer by five seconds. Enter keeps the list open.

Brightness appears when `brightnessctl` can read the backlight. Dimming stops at 5%. After a 300 ms pause, Settings sends the final value to `login1.SetBrightness` for the active, unlocked local session. No administrator password is requested. The displayed charge is read-only.

With Shell installed, set the lock and screen-off timers and keep the critical battery threshold below the warning threshold. Zero disables a timer. To disable automatic lock, first reduce screen-off to the lock time and press Left again to reach zero. Right from zero restores screen-off at the lock time if locking is enabled. Automatic suspend remains a separate switch. See [Power and audio](power-audio.md) for limits and defaults.

In **Sound**, select **Volume**. The current value appears on the right as `< 50% >`. Press Left/Right or Z/C to change the default output by five percentage points per press within 0–100%. Graphical Settings also accepts the controller D-pad. The value updates after WirePlumber reports the new level. Enter leaves the list open. Mute is independent.

Sound uses the current user's PipeWire/WirePlumber service. It lists Audio/Sink outputs, identifies the default when available and sets the chosen sink as default. Output IDs are checked against a fresh list. There is no full route/profile editor. The Graphics session starts the audio stack; Minimal and Console do not start it automatically. Their Sound page depends on separately available services and does not silently launch daemons. Volume is a software control, not a measured speaker level or guarantee about codec gain.

## Preferences and authorization

Appearance and Shell policy settings are stored in `$XDG_CONFIG_HOME/alcard/shell.toml`, normally `~/.config/alcard/shell.toml`. Saving uses a per-file lock, validates the whole candidate, writes a private temporary file, then atomically replaces the target and syncs the directory. An invalid existing configuration is reported rather than overwritten as if it were valid. Successful writes request SIGHUP only for matching `/usr/bin/alcard-shell` processes owned by the caller, with pidfds protecting against PID reuse.

System mutations use the root-only `alcard-setupd --setting KEY VALUE` allowlist. This path cannot perform firstboot account provisioning. The TUI temporarily leaves alternate-screen/raw mode for doas or su. For saved profile changes, Settings checks the applicable NetworkManager permission (`settings.modify.own` or `settings.modify.system`). Permission to perform an operation is still enforced by the target backend. User-controlled values are separate arguments; the fixed su wrapper preserves argument boundaries.

Both frontends use the same settings browser and validated operations. Graphical administrator actions request authorization through the session polkit agent. [Security](security.md)

## Source and verification

- [TUI browser](../../rust/apps/alcard-settings/src/settings.rs), [desktop entry](../../scripts/hello/alcard-settings.desktop).
- [Shared row/action model](../../rust/crates/alcard-settings-core/src/settings.rs), [NetworkManager client](../../rust/crates/alcard-settings-core/src/network.rs), [pairing](../../rust/crates/alcard-settings-core/src/pairing.rs).
- [Preferences](../../rust/crates/alcard-settings-core/src/preferences.rs), [shared language resolution](../../rust/crates/alcard-l10n/src/locale.rs), [privileged settings](../../rust/apps/alcard-setupd/src/settings.rs), [shared configuration writes](../../rust/apps/alcard-setupd/src/system_config.rs), [legacy network migration](../../rust/apps/alcard-setupd/src/network_upgrade.rs).

Current NetworkManager/TUI runtime operations, cancellation, authentication routes and persistence require focused installed-system acceptance. Parser, argument and rendering tests do not establish all service behavior. See [Testing](testing.md) and [Current status](status.md).
