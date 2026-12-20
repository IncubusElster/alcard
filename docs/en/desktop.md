# Desktop Shell and interaction

**Language:** English · [Русский](../ru/desktop.md)

> Scope: current source tree · Updated: 2026-12-20

The Graphics session runs `alcard-shell` under labwc. Shell provides four persistent screens: **Home, Recent, Notifications and Menu**. Quick settings, application options and dialogs are subordinate views.

The target display is 320×170. The visual vocabulary takes inspiration from compact phone interfaces, with original Alcard assets and a keyboard-first layout. Five 64-pixel softkey slots occupy the bottom 16 pixels; each label fits six 8-pixel glyphs. Graphical labels do not print the physical key numbers. Larger surfaces use integer nearest-neighbour scaling with preserved aspect ratio and margins.

On the built-in display, windows are borderless. Shell reserves an 18-pixel status row above a focused windowed application and releases it in fullscreen. With only the handheld display, Foot opens maximized using Alcard Pixel at 8 px. Personal Foot settings take precedence over the session defaults.

In Graphics on the standard v5, Shell, Settings, notifications, MeshTerm and Camera use the built-in display (`SPI-1`). When an HDMI monitor is active (`HDMI-A-1`), newly opened ordinary windows go there with a title bar and borders. Foot opens centered, up to 640×384. Applications marked `Terminal=true` request an 80×30 character window on HDMI. The session runs kanshi with `/etc/alcard/kanshi.conf` to enable the monitor at its preferred mode whenever the cable is connected. Fn+Esc returns keyboard focus to Home on the handheld. Choose a running window in Recent to give it focus again. On HDMI disconnect, labwc moves windows to the remaining output and Shell requests maximization for windowed apps. The standard v5 profile enables HDMI audio. The Graphics session package supplies the `vc4-hdmi` ALSA stereo profile so WirePlumber can expose the monitor alongside the built-in speaker and microphone. In Graphics, use `wpctl status` to list available PipeWire sinks and `wpctl set-default ID` to select the output for new streams.

On a card previously used to test VC4, check `/etc/alcard/labwc-shell/environment` if HDMI appears connected in sysfs but only `SPI-1` appears in Wayland. A local `WLR_DRM_DEVICES=/dev/dri/by-path/platform-3f204000.spi-card` entry overrides the launcher at compositor startup. Remove that specific entry and sign in again.

Outside text entry, the physical F/Z/X/C keys move up/left/down/right. Hover or select a tile to scroll its long label. The status bar shows the active application name and groups active links next to the battery and clock. A crossed Ethernet icon indicates no active link.

## Keys, focus and context

| Slot | Keyboard aliases | Role outside text entry | Future controller role |
| --- | --- | --- | --- |
| 4 | Enter | Primary action | A |
| 5 | Space | Options, context or selection | X |
| 6 | Tab | Special action | Share |
| 7 | F3 without modifiers | Secondary action; Menu search | Y |
| 8 | Esc | Back or cancel | B |

Controller names describe the interaction model; the Shell has no gamepad backend. Files and graphical Settings share the gilrs controller backend. Y opens search in Files and filters the timezone list in Settings. Physical 4–8 are independent of the active XKB layout only outside an editor. Shell bindings apply only while its surface owns keyboard focus. They do not consume digits, Space, Tab, F3 or Esc from another application.

The current dialog or editor takes priority over the underlying screen. In text entry, digits 4–8 and Space are text. Enter submits, Esc discards, Left/Right/Home/End move the cursor, Backspace/Delete remove characters and Ctrl+U clears the field. UTF-8 positions are counted in characters, with XKB compose providing the text. Search accepts 96 characters; the reusable nonsecret editor allows 1,024, accepts at most 32 characters per event and shows a 32-cell viewport. These controls do not handle authentication secrets.

Held keys on focus arrival, key repeats and unsupported modifier combinations cannot confirm an action. A fresh modifier snapshot is required after entering focus. Confirmations use only the labelled bottom actions: 4/Enter confirms and 8/Esc cancels; there is no second row of internal buttons or left/right button selection. A vanished selected window is not replaced silently with its neighbour.

### Home and the global shortcut

Home binds **4 = Recent, 5 = Quick settings, 6 = Menu, 7 = empty, 8 = Notifications**. Its physical slot 8 is a destination; Esc and Backspace retain the semantic Back action and leave an already open Home at Home. Plain Esc in an external application remains that application's Esc.

The installed labwc profile maps a **lone Super_L release** to cursor hiding followed by `alcard-shell --home`. On the physical keyboard, Fn+Esc produces this virtual Super key; there is no held-Esc timer. Super combinations retain their normal meaning. Home requests return to Shell without terminating or freezing the foreground application. Lock suppresses Home through the compositor's lock policy and Shell's lock state.

The first Shell map becomes fullscreen and undecorated. During graphical login the VT caret is hidden and labwc starts with a transparent arrow. The login launcher restores the caret on exit. The normal pointer theme loads on first map. The pointer is hidden on first map and Home, and reappears with pointer activity; mouse-follow focus is disabled. These are ordinary Shell window rules, not the mechanism securing lock surfaces. See [Fonts and keyboard](fonts-keyboard.md) and [Security](security.md).

## Menu, Recent and applications

Menu displays up to twelve applications in a 4×3 grid. Additional rows scroll into view with the arrow keys or mouse wheel. A scrollbar on the right shows the visible portion when the grid overflows. Search shares the launch status row above the softkeys. 4/Enter activates the most recently used matching window or launches the application; 5/Space opens options; 7/F3 edits the search; 8/Esc returns Home. Search matches the localized name and desktop ID without case sensitivity. Editing updates a match count; only Enter changes the applied filter. An empty query shows everything, and Esc preserves the previous filter and selection.

The menu prefers a desktop entry name in the current language, then its English name, then its default name. Desktop discovery follows XDG application locations and respects `Hidden`, `NoDisplay`, desktop visibility and `TryExec`. A higher-priority hidden entry masks a lower-priority entry with the same desktop ID. Exec is parsed into a program and arguments, not evaluated as a shell command. `DBusActivatable=true` currently uses an available Exec fallback; native D-Bus application activation is not implemented. `Terminal=true` launches through Foot with the installed Alcard profile, the desktop ID as app ID, and the entry's working directory. Missing or invalid terminal prerequisites produce a launch error. The menu shows **Foot** and skips the two service launchers, **Foot Client** and **Foot Server**. Custom shortcuts with other desktop IDs remain available.

Graphics discovers desktop entries and PNG icons exported by both user and system Flatpak installations. One app can export several launchers. On standard v5, OpenGalaxy’s two games appeared as separate launchers with their own icons. The Flatpak apps section in the main Settings menu groups them by application ID.

Recent lists running windows in MRU order and up to 12 closed-application entries retained in memory. Matching uses desktop ID/app ID and `StartupWMClass`, not a title substring or a guessed process. An application with several windows exposes a keyed window picker. Close sends the compositor's graceful foreign-toplevel close request; it does not send a process-kill signal. If foreign-toplevel support is absent, window operations are unavailable.

Launch and window operations distinguish an attempt from an observed result:

| Operation | Observed contract |
| --- | --- |
| Launch | Starting until a matching new window, a failure, or a 15-second unconfirmed deadline |
| Early child failure | A nonzero exit has a short 350 ms grace period for a window event; a zero-exit wrapper can still be waiting for its window |
| No observed new window | Unconfirmed; retry is explicit and warns that another instance may be created |
| Activate or close | Wait for the relevant window event; a 5-second missing acknowledgement is not reported as success |
| Late events | Update the tracked operation without unexpectedly changing focus or targeting another window |

An existing window whose app ID changes is not evidence of a newly launched window. Selection and confirmations retain stable IDs while inventories change. There is no fabricated progress percentage for an operation without a measurable backend.

**MeshTerm** uses its own fullscreen Foot profile on the handheld. The [hardware guide](hardware.md#cap-lora-1262-and-meshterm) covers the LoRa Cap, font and network preset.

## File chooser for sandboxed apps

In Graphics, an application can open the Alcard file chooser through the XDG desktop portal. The session bus starts the Rust backend on demand. Files opens a dedicated Wayland dialog with the Shell theme and five softkeys. Press 7, Tab or gamepad Y for live search. In a text field Enter accepts, Esc cancels the edit and number keys type digits. Use F/X or the arrow keys to move, Enter/4 to open a folder or file, Backspace for the parent folder and Esc/8 to cancel. Use 5 or Space to mark or unmark individual items in a multiple selection. Press 4 or Enter to confirm the marked set, the current folder in folder mode, or the destination for a batch. In these modes Right or 6 opens the highlighted folder.

To save, press 6, edit the name and press Enter. Saving over a regular file opens a second confirmation. Close it with Esc to continue editing. The document portal gives a sandboxed caller a document URI for the selection. The chooser displays local files and folders; application-defined controls and filter selection are outside this version.

## Quick settings

Home 5/Space opens one scrollable list, in this fixed order:

| Row | Interaction |
| --- | --- |
| Brightness | Left/Right changes the level by approximately five percentage points |
| Volume | Left/Right changes volume; 5/Space toggles mute |
| Wi-Fi | 4/Enter opens the network list; 5/Space toggles power |
| Bluetooth | 4/Enter opens the device list; 5/Space toggles power |
| Logout | 4/Enter opens confirmation |
| Reboot | 4/Enter opens confirmation |
| Power off | 4/Enter opens confirmation |
| Lock | 4/Enter starts the separate locker immediately, without another confirmation |
| Sleep | 4/Enter opens confirmation and the lock-before-suspend flow |

After Linux shuts down, move the power slider left to **OFF** to fully disconnect power from the Cardputer Zero.

7 refreshes and 8 returns Home. Radio lists use 4 for details, 7 for refresh and 8 for Back; details scroll with arrows. Unavailable controls show a reason. Pending operations retain their identity when a view closes and reopens, and are not submitted twice by repeated keys.

Shell quick settings let you toggle radios, discover devices and view details. Open graphical or terminal Settings to enter Wi-Fi passwords, manage profiles or pair Bluetooth devices. NetworkManager controls Wi-Fi, including radio power. Bluetooth uses BlueZ. Its power control can also change the Bluetooth soft block through a checked `/dev/rfkill` device. Reading status leaves radio state unchanged. An unavailable service has a distinct status from “off”.

`alcard-radio-helper` accepts only fixed status/Wi-Fi/Bluetooth operations. Read-only status is unprivileged; operations requiring authority use the installed pkexec policy and graphical agent. There is no general command or device-path argument. Reads, discovery, JSON output and child lifetimes are bounded: the helper watchdog is 10 seconds and the Shell worker has a 12-second deadline. A successful mutation is followed by readback. The UI does not claim an optimistic state, continuously rescan or automatically repeat a failed mutation.

Logout, reboot and power-off use elogind's login1 API. Capability discovery distinguishes allowed, authentication required, denied, blocked, unsupported and unavailable. The operation rechecks its real user/session identity and applicable inhibitors before sending; logout targets the verified current session. Reboot and power-off retain inhibitor checks rather than force flags. A challenge goes through the separate polkit agent; Shell never collects the password.

Read-only preflight has a six-second budget and an interactive system operation up to 120 seconds. A service accepting a request is not proof that logout or a power cycle has completed. Losing the reply after sending gives an unknown outcome. Accepted or unknown requests keep their duplicate-submission latch; Back hides the card but does not cancel the submitted operation. Retry on an unavailable card refreshes capabilities, not the destructive operation. Suspend has its own stricter coordination described in [Power and audio](power-audio.md).

## Notifications

Shell implements `org.freedesktop.Notifications` on the session bus with plain body text and actions. History is in memory and bounded to 64 entries; it is not persistent across login. Titles allow 128 characters, bodies 4,096, application/action labels 64, and action keys 128. An incoming notification can contain at most 64 action pairs. The command queue is bounded to 32 and UI snapshots coalesce.

The Home bell counts unread history, including entries whose external action lifetime has expired. Merely seeing a banner or opening the list does not mark a message read. **4/Enter reads the selected notification**; it never implicitly invokes its default action. **5/Space opens context**, where named/default actions, deletion, clearing and service retry are separate choices. Within context, 5 selects and 8 returns. Detail text uses a 36-column, ten-row viewport with line/page scrolling and shows the local time/source.

Every replacement increments a generation and becomes unread. UI commands carry `(id, generation)`, so an old detail or confirmation cannot operate on a replacement. Replacing the open message returns to the list. Expired ordinary messages stay readable with external actions disabled; transient entries are removed on their lifecycle close. A sender's `CloseNotification` removes its active notification and history. User deletion/clearing emits the appropriate close reasons. A normal external action closes the notification; a resident one remains available.

The normal default expiration is five seconds. Critical, resident and explicit zero-timeout notifications do not auto-expire; other notifications honour positive explicit timeouts. A banner remains for at most four seconds, independently of history. It is suppressed while Notifications, a modal dialog, authentication or lock owns attention, and old suppressed banners are not replayed later. The overlay takes no keyboard focus, has an empty input region and does not reserve desktop space.

If the service disconnects, old history remains readable but its external actions are disabled. Retry is available in context; reconnect uses a 2–30 second backoff, does not replace another notification server, and does not reactivate stale actions. Internal notifications have a bounded queue during reconnection. HTML, remote images, notification sounds, do-not-disturb scheduling and disk history are not implemented.

## Status and presentation

Home's battery status distinguishes absent, unavailable and a valid 0%. Device-scope batteries are excluded; multiple batteries are not combined into an invented energy-weighted total. Wi-Fi and Ethernet are separate physical-interface indicators. Network states distinguish unavailable/absent, disabled, disconnected, connecting, link only, addressed and routed. “Routed” does not prove Internet access, DNS resolution or portal completion. Wi-Fi strength maps valid negative dBm readings to four levels; a failed read is not zero signal.

Graphite is the default theme for Shell, Hello and Settings. A cyan stripe marks the selected list row on the graphite background. An outline marks the selected app in the grid. On a Linux text console the selection uses a contrasting fill from the terminal palette. Classic and Emerald are also available. An existing explicit theme selection takes precedence over the default.

Choose a theme in **Settings → Appearance → Theme**. Palettes are plain TOML files. For a given name the first match wins in `$XDG_CONFIG_HOME/alcard/themes` (normally `~/.config/alcard/themes`), `/etc/alcard/themes`, then `/usr/share/alcard/themes`. The `alcard-hello` package installs the last directory. To customise Graphite before first-user creation, place a copy of `graphite.toml` in `/etc/alcard/themes`.

To add a theme, copy a palette under a new name:

```sh
themes="${XDG_CONFIG_HOME:-$HOME/.config}/alcard/themes"
mkdir -p "$themes"
cp /usr/share/alcard/themes/graphite.toml "$themes/night.toml"
```

In `night.toml`, set `id = "night"` and a display `name` in `[theme]`, then edit the `#RRGGBB` colours in `[palette]`. Open the theme list and select `night`. To override an existing theme, keep its original filename.

A minimal `~/.config/alcard/shell.toml` is:

```toml
schema_version = 1
theme = "graphite"
locale = "auto"
```

The `theme` field accepts a name or a local TOML path. Explicit `accent` (`#RRGGBB`) and `icon_style` (`solid`/`outline`) settings override palette values. The per-user `locale` accepts `auto`/`en`/`ru`/`es`. A configured system language takes precedence. See [Settings](settings.md).

CLI `--theme`, `--icon-style`, `--accent` and `--locale` override corresponding values without writing a file. A relative theme path in the file is resolved from its directory; a CLI path is resolved from the current directory. Config and theme files are limited to 16 KiB each. Unknown fields, incompatible schema, invalid types or values reject the complete candidate. Missing configuration uses defaults and explicit CLI values; invalid startup configuration is diagnosed with a safe default presentation.

Shell, Hello and Settings watch the preferences file and the selected palette. Saving a valid edit updates the open screen and preserves the current selection. Invalid edits leave the last valid palette in place. Shell also accepts SIGHUP to reload preferences and clear the icon cache. An active locker or polkit password prompt keeps its presentation until it closes.

Shell loads its 69 PNG assets from `/usr/share/alcard/icons`. The source files are in `assets/icons`. Coloured icons use `solid/16x16`, `solid/24x24`, `outline/16x16` and `outline/24x24`; status icons use alpha masks in `status`. Theme colours tint the masks; the battery fill, counts and state markers follow live data. Override individual files under `$XDG_DATA_HOME/alcard/themes/<theme-id>/` or, for all themes, `$XDG_DATA_HOME/alcard/icons/`, keeping the same relative paths. The default data home is `~/.local/share`. Missing, unreadable or incorrectly sized overrides fall back to the next matching file. Send SIGHUP to Shell after saving a PNG. Other desktop icons use local PNG resolution with semantic/generic fallback. The resolver limits files to 256 KiB, dimensions to 1–256, chunks to 256 and decoder allocation to 1 MiB; rejects APNG, invalid chunk structure and data after IEND; and resolves local PNG symlinks to a regular file before opening it for reading. FIFO and device targets are rejected. It considers at most five XDG data roots plus `$HOME/.icons` and 96 candidate paths; names/paths are bounded to 128/1,024 bytes. Network URLs, SVG and recursive scans are absent. The LRU holds at most 64 positive/negative entries and 512 KiB of scaled pixels, with draw sizes 1–64. These are cache bounds, not a total process-RAM measurement.

Open `assets/icons/editor.html` to edit coloured icons with the 16-colour palette, or `assets/icons/status/editor.html` for status masks. Save the resulting PNG at the matching size and path.

## Architecture and verification boundary

Shell uses SCTK/calloop with one Wayland connection/event queue, tiny-skia rendering and ARGB8888 `wl_shm`. Each surface has at most two SHM buffers. Glyph geometry is cached. The main interactive surface is an xdg-toplevel with app ID `alcard-shell`; notifications use a separate noninteractive overlay. It does not put a permanent panel over other applications.

Rendering follows dirty state, configure events and frame callbacks; a callback alone does not create a continuous redraw loop. The clock updates by minute and ordinary status polling is coalesced at five seconds. Missing optional protocols disable their corresponding features: no layer-shell means history without banners, and no foreign-toplevel means no fabricated window control. Idle, brightness, audio and suspend have separate bounded policies documented in [Power and audio](power-audio.md).

Relevant source: [model/navigation](../../rust/apps/alcard-shell/src/model.rs), [input](../../rust/apps/alcard-shell/src/input.rs), [desktop entries](../../rust/apps/alcard-shell/src/desktop.rs), [launch tracking](../../rust/apps/alcard-shell/src/launch.rs), [notifications](../../rust/apps/alcard-shell/src/notifications.rs), [system actions](../../rust/apps/alcard-shell/src/system.rs), [radio operations](../../rust/apps/alcard-shell/src/radio_system.rs), [icon cache](../../rust/apps/alcard-shell/src/icon_cache.rs), [labwc profile](../../scripts/wayland/rc.xml).

Source tests, native/headless scenarios and installed-session acceptance verify different layers. The current NetworkManager/Settings service paths require focused installed-system acceptance. Actual display, keyboard, power, audio and radio behaviour still require [hardware acceptance](hardware.md); see [Testing](testing.md) and [Current status](status.md).

## Files

Open **Files** from Applications. Both panels start in your home directory. Each keeps its own location, selection and search. Use Left/Right or Z/C to switch tabs and Up/Down or F/X to move through a list. The third tab controls sorting, hidden files and Trash.

Press **4** to open, **5** for actions, **6** to share or to paste after copying or cutting, **7** to search and **8** to go back. Tab or controller Y also opens search. The list filters as you type. Enter accepts the filter and Esc restores the previous selection. Going back from the filesystem root closes Files.

Use the context menu to create a folder, rename, select multiple items, copy, move, view properties or delete. Trash supports restoration. Permanent deletion asks for confirmation. Files opens documents using their desktop MIME handler. Opening a local `.flatpak`, `.flatpakref` or `.flatpakrepo` asks for confirmation and passes the file to `alcard-store.desktop` when installed. If the Store is missing, Files shows a message and preserves your place.

The Store manages Flatpaks for the current user. Switch between Catalog, Installed, Updates and Settings with Left/Right or Z/C. Select with Up/Down or F/X. Press **4** for the main action, **5** for details, **6** for the Catalog display filter, **7** for live search and **8** to go back or exit. Review the source, download size, runtimes and requested access before confirming. Removing an app keeps its data.

On first launch the Store offers Alcairn and Flathub with the public keys in the bundled repository descriptors. Accept or decline once. Manage sources individually under Settings afterwards. The Cardputer source group selects one repository, initially Alcairn. External display lists apps from the remaining repositories. This grouping makes no hardware compatibility claim. Changing monitors leaves the saved filter alone. Both choices are stored under `$XDG_CONFIG_HOME/alcard-store` (default `~/.config/alcard-store`).

The Store follows ordinary window routing on HDMI. Its initial desktop window is 960×540 when space permits. Resizing adapts the row count and the pixel scale. Store Settings can add Alcairn, Flathub or an HTTPS link to a `.flatpakrepo` with a GPG key. Remove unused runtimes there before removing a source they still use. A local bundle needs temporary disk space for a private copy and may need a network connection for missing runtimes. Only open files you trust.

### Places, USB drives and Android

On Panel 1 press **Left / Z** to slide out Places. Either panel also has **Places** in its actions. Navigate with Up/Down or F/X. Press **Right / C** or **8 / Esc** to close it. The list includes Home, existing XDG folders, Trash, the filesystem root, favorites and detected devices. Add a folder to favorites from its actions. In Places press **5** to change a bookmark label, reorder it, view its path or remove the bookmark. Local favorites share the GTK 3 bookmarks file under the XDG configuration directory.

**4** opens a device, connecting it first if needed. **5** shows actions including properties, available space when reported and safe ejection where supported. Confirm ejection for the whole drive. **6** mounts or unmounts the selected volume, **7** refreshes. Close open files before retrying a busy drive. Unmounting or unplugging a device sends affected panels home and clears clipboard selections referring to it.

Follow the [USB host instructions](hardware.md). Open the MTP device and its internal storage, then use Copy in one panel and Paste in the other. Files supports copying files and folders in either direction. To protect originals, MTP offers Skip and Keep both on conflicts and disables Cut and Replace. An interrupted upload may leave a partial item. Verify the destination before removing the original.

### Share via Bluetooth

Select a file or mark several entries, then choose **Share → Bluetooth** with **6** or controller Share. When Paste occupies that key, use the actions menu (**5**, or **4** in selection mode). Files can turn Bluetooth on with your confirmation. Paired devices appear above available ones. Press **7**, Tab or controller Y to search again, **5** for details and **4** to select or pair. Check the name, address, attachments and total size before sending. The receiver must support Bluetooth Object Push (OPP) and may ask you to accept each file.

After confirmation, Files looks up the recipient's Object Push service and prefers its RFCOMM channel. This can be slower but avoids a connection reset observed with a large ZIP on standard v5. If the channel is unavailable or BlueZ reports that the connection failed, Files leaves transport selection to BlueZ. Once sending begins, retry is manual to avoid duplicates.

Files offers to pack each folder as a temporary ZIP including hidden files. Allow space for the uncompressed contents in the user cache. Links, special files and unsupported names stop preparation. Leave the originals in place until the queue finishes. Cancellation and normal completion remove the temporary archives.

The progress view shows the current file, transferred bytes and estimated speed and time when enough data is available. Press **4** to hide it and **6** or **Bluetooth transfer** in actions to return. After an error, **4** retries the current file and **5** skips it. **8** or Esc cancels the remaining work. Files reports the sent and skipped counts. The receiver keeps completed files. Incoming transfers are outside this workflow.

## Camera

Open Camera (the standalone `alcard-camera` APK) from Applications in Graphics on a camera-equipped v5. The fullscreen viewfinder shows a themed battery icon in its upper right corner. Its fill shows the charge level and a bolt indicates charging. The five keys along the bottom follow the same order as the Shell.

| Key | Viewfinder action |
| --- | --- |
| 4 | Take a JPEG with the current framing, or start/stop video recording |
| 5 | Open the settings for the current photo or video mode |
| 6 | Open the gallery. Select a capture to view a photo or play a video with sound |
| 7 | Switch between photo and video |
| 8 | Exit. During recording, confirm to finish and save the MP4 |

In video settings, Z/C or the left/right arrows switch the **Quality** row between 720p and 1080p. Both target 30 fps. In photo settings the first row switches between 4:3 and 16:9. Use F/X or up/down to reach **Resolution**, then Z/C to choose 2 or 8 MP. Press 4 or Enter to save, or 8 or Esc to discard pending changes.

Camera remembers the last photo or video mode as soon as you press 7. It saves the confirmed aspect ratio, photo resolution and video quality in `$XDG_CONFIG_HOME/alcard/camera.toml` (default `~/.config/alcard/camera.toml`). Reopening in video mode starts the viewfinder with recording off. Missing or invalid settings default to photo mode, 4:3, 2 MP and 720p. If saving fails, a warning appears and the choices remain active for this session.

Photos default to 4:3 at 2 MP (1640×1232). This mode requests 20 fps. At 8 MP (3280×2464, 15 fps requested) Camera asks the ISP for a second, 410×308 preview stream. It pairs the outputs by timestamp and retains the large buffer for the shutter. If the paired stream is unavailable or stalls, Camera resumes single-stream preview at the selected photo resolution. Choose 8 MP when detail matters more than preview speed. The 4:3 viewfinder uses the full sensor field. The 16:9 viewfinder shows the same central crop as the JPEG (1632×918 or 3264×1836). The shutter encodes the last preview frame submitted to Wayland in the background.

Video uses hardware H.264 and the session's default microphone through PipeWire, with mono AAC audio at 48 kHz. The viewfinder shows the elapsed time during recording. Camera saves into the `Camera` subdirectory of the user's XDG Pictures or Videos directory. The gallery shows twelve previews in a four-column, three-row grid, newest first. A play marker identifies videos. Use the arrow keys or F/Z/X/C to move up, left, down or right. The grid scrolls by row and shows a scrollbar when more captures are available.

Camera applies a 70 Hz high-pass filter, 22 dB of gain and a soft limiter when recording from the built-in microphone with the headset jack unplugged. The input is selected at the start of each recording.

Both video modes target 6 Mbit/s for H.264 and 96 kbit/s for AAC, about 2.74 GB per hour before container overhead. Camera has no recording timer limit. Power, the SD card and memory for the MP4 index can limit long takes. Camera checks the destination before capture and once per second while recording. It leaves a base reserve of 64 MiB plus 2 KiB per recorded second for finalization. A warning appears when available space falls within 64 MiB of that reserve. At the reserve it ends the recording and saves the MP4.

To delete the selected photo or video, press the third softkey (`6`) in the gallery. Check the filename and press `4` to delete or `8` to cancel.
