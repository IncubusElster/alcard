# Cardputer Zero hardware and BSP

**Language:** English · [Русский](../ru/hardware.md)

> Scope: current source tree · Updated: 2026-12-09

The initial hardware target is **M5Stack Cardputer Zero v5, ARM64, Compute Module 0 / RP3A0 (BCM2837)**. The selected software base is Alpine `3.25.1`, `linux-rpi=6.18.68-r0`, ABI `6.18.68-0-rpi`. Driver provenance and package/DT contracts are described below. Physical device acceptance remains open.

A driver existing in Linux source, an enabled Alpine Kconfig option, a successful package build and a working physical device are four different claims. This page identifies the implementation and the remaining checks without treating one as evidence for another.

The standard v5 image enables VC4 with `dtoverlay=vc4-kms-v3d,cma-128` and maps tty to the SPI panel with `fbcon=map:0`. On a standard v5 with a connected monitor, PipeWire played a two-channel 48 kHz test signal over HDMI. The ES8389 speaker and microphone remained available. The panel is a separate DRM device and receives pixel data over SPI. The Graphics session opens both DRM devices and places the HDMI monitor to the right of the panel. See the [desktop guide](desktop.md) for window placement and earlier VC4 test configurations. Lite retains its original boot profile.

## Variants and source locks

| Variant | Current support boundary |
| --- | --- |
| Standard Cardputer Zero v5 | Shipped profile `alcard-board-zero-v5`; full-model sensor overlay |
| Cardputer Zero v5 Lite | Shipped profile `alcard-board-zero-v5-lite`; camera and BMI270/BMM150 are absent in the documented Lite configuration |
| M5Stack v3 | Upstream has a different base DTS; Alcard has no shipping v3 APK/profile |

All physical Cardputer tests use standard v5. Lite has a separate board profile and image with software verification only. The project has no Lite board and does not plan to acquire one.

The two shipped profiles are mutually exclusive. Revision labels v3/v5 describe board/DT revisions, not Linux versions. Confirm the actual SKU, board marking and probe results before enabling optional nodes: public product descriptions and production batches may differ. There is no automatic board-revision detector.

The current external-module and board-reference input is [M5Stack overlays/modules at `a3fd3e8`](https://github.com/m5stack/m5stack-linux-dtoverlays/tree/a3fd3e83c0247e16e194e7e40f7fc1f5be933dd4). The current manufacturer image-build reference is [CardputerZero pi-gen at `3b0e6f6`](https://github.com/CardputerZero/pi-gen/tree/3b0e6f61520afb59598b188c803c1b9e8d63737f/stage2/05-cardputerzero); product wiring is described in [M5Stack's hardware documentation](https://docs.m5stack.com/en/CardputerZero). These sources guide integration; their Debian binaries/services are not copied into Alpine.

The 5 December upstream check found the same module revision in M5Stack main and in the Alpine 3.25 release build. The BMI270 firmware bytes also match. The two newer pi-gen commits concern release distribution. The proposed BQ27220 fix handles a gauge reporting 0% with invalid capacity registers and is still under upstream review. [pi-gen changes](https://github.com/CardputerZero/pi-gen/compare/3b0e6f61520afb59598b188c803c1b9e8d63737f...b484ab6674cee45c8dcf22473349cfd4850fccd7) · [M5Stack PR 22](https://github.com/m5stack/m5stack-linux-dtoverlays/pull/22)

## Tracked changes on the current M5Stack base

The source pin is supplemented by explicit local patches. The keyboard and power-switch changes below come from open upstream pull requests at the recorded commits; they are not implied to be part of the pinned M5Stack release.

| Input | Alcard integration | Remaining device check |
| --- | --- | --- |
| [Keyboard PR 19](https://github.com/m5stack/m5stack-linux-dtoverlays/pull/19), `afd3a786ca5514c1c4c6b3dadd1fe92836bd8158` | [Patch 0002](../../patches/m5stack/0002-tca8418-consume-fast-modifiers.patch) consumes fast modifier taps/chords. An additional guard prevents a held ordinary key from rearming one-shot at the 300 ms boundary. Hardware key maps are retained. | Sym/Fn/Aa tap, hold, double-tap and release ordering on the physical keyboard |
| [Power-switch PR 20](https://github.com/m5stack/m5stack-linux-dtoverlays/pull/20), `3b6d2738d8606581cddf3f34e213e7682ad9d23d` | [Patch 0003](../../patches/m5stack/0003-powerfail-orderly-shutdown.patch) requests orderly `/sbin/poweroff` through BusyBox/OpenRC and configures a 20-second M5IOE1 hold. The fallback syncs/remounts read-only four seconds before power cut; final shutdown reduces the hold to 200 ms. Local cleanup stops IRQ/delayed work before I²C teardown. | Slider debounce, actual expander timing, service shutdown and filesystem integrity |
| Microphone routing | [Patch 0004](../../patches/m5stack/0004-audio-microphone-route.patch) selects the ES8389 input after codec registration. The v5 overlay requests 42 dB analog gain for the internal MEMS mic and 24 dB for a plugged headset. | Standard v5 boot readback confirmed the internal route and both gains. Headset switching on standard v5 remains open. |
| Wi-Fi country mapping | The integrated `wifi@1` DT node enables `brcm,ccode-map-trivial`; no country is hardcoded into the image. | Inspect `iw reg get` and verify connectivity with the actual operating country configured |

On Cardputer Zero the low-battery timer requests an orderly Linux shutdown through `/sbin/poweroff`. Once shutdown finishes, move the slider left to **OFF** to disconnect power. The M5IOE1 hold timer starts when the slider moves to OFF. USB-C2 can charge the device in either switch position. [M5Stack power and charging guide](https://docs.m5stack.com/en/CardputerZero#power-and-charging)

The power-switch node does not use the optional LCD-reset GPIO as a power latch. The LCD remains on the upstream DRM driver and the existing verified initialization bytes. Battery profile changes are described with the module policy below.

## Connecting storage to Cardputer Zero

Select **Host** (right/down) and use USB-C1 or USB-A with a data cable. Unlock the Android phone, choose **File transfer / MTP** in its USB notification and allow access. In Files open Places and refresh with **7**. If no device appears, check the port, cable and role, then compare `lsusb` with `gio mount -li` in the same graphical session. A phone in MTP mode does not create a block partition. USB-C2 in Slave mode is a separate direction. Alcard does not currently export a USB disk. [M5Stack USB routing](https://docs.m5stack.com/en/compute/cardputerzero/usage) · [Android USB transfer](https://support.google.com/android/answer/9064445)

## Complete device/provider matrix

| Device or function | Selected implementation | Device acceptance |
| --- | --- | --- |
| CM0 CPU, clocks, interrupts, ARM64/SMP | Alpine Raspberry Pi kernel and matching base DTB | Correct model, architecture, kernel release and four CPUs |
| microSD/MMC and ext4 ROOT | Standard MMC/SDHCI and ext4 | Cold boot, writable persistent root and reboot |
| Raspberry Pi boot chain | Alpine boot firmware, kernel and mkinitfs | Exact CM0 firmware/file search and partition behaviour |
| ST7789v3 320×170 SPI LCD | Upstream `panel-mipi-dbi`, Alcard DT and adapted MIPI DBI firmware | Visible VT/login, correct orientation/offset/colour and blank/unblank |
| LCD PWM/backlight | M5Stack `pwm_bl_m5stack` and M5IOE1 | Backlight class device, stable brightness and safe power state |
| HDMI image/audio | VC4 DRM/KMS and standard ALSA support | HDMI attachment does not unexpectedly steal the internal console |
| H.264/media acceleration | Raspberry Pi media/codec interfaces where enabled | Actual kernel/firmware API; not a basic BSP blocker |
| TCA8418 46-key matrix | M5Stack `tca8418_keypad_m5stack` with Fn/Sym state machine | Built-in text input, modifiers, Meta and repeat |
| Keyboard LEDs | Keyboard state plus M5IOE1 GPIO | LED state follows the actual key state |
| M5IOE1 GPIO/PWM | M5Stack `m5ioe1` | GPIO/PWM enumeration, shared reset and safe power defaults |
| Extra SPI chip select | M5Stack `gpio-forwarder` | External SPI does not conflict with LCD CS0 |
| BQ27220 battery gauge | M5Stack BQ27xxx additions under one coordinated provider | Voltage, capacity and charging state through power_supply |
| Physical power-switch signal | M5Stack `powerfail_suo` with the tracked shutdown backport, OpenRC integration and an active DT node | Orderly shutdown, contact bounce and the hold-power interval on the actual board |
| RX8130CE RTC | Standard `rtc-ds1307` family | RTC device and valid clock read/write |
| IR RX/TX | Standard gpio-ir/rc-core | Receive events and verified transmit waveform/interface |
| ES8389 codec, `everest,es8390` compatible | M5Stack `es8389_m5stack` | ALSA sound card, clocks, playback and capture |
| Cardputer audio routing/headphone detect | M5Stack `cardputerzero-audio` | Speaker/headphone transitions and microphone route |
| AW8737A speaker amplifier | Standard `snd-soc-simple-amplifier` when enabled; conditional vendor fallback | GPIO/DAPM power and clean speaker output |
| MEMS mic and CTIA/OMTP switching | Codec/ASoC and board routing | Capture plus correct headset microphone selection |
| BMI270 IMU | Stock core/I²C if compatible and enabled, otherwise coherent M5Stack family; separate firmware | IIO acceleration/gyro/temperature without bus errors |
| BMM150 through BMI270 AUX | M5Stack `bmc150_magn_bmi270` bridge with compatible BMC150 core | Magnetometer IIO axes; not assumed to be an independent SoC I²C child |
| IMX219 CSI camera | Standard IMX219/Raspberry Pi CSI/media support | Correct sensor power, media graph and capture on equipped boards |
| CYW43439 Wi-Fi | `brcmfmac`, platform firmware/NVRAM/regulatory data | Enumeration, scans, stable traffic and recovery |
| CYW43439 Bluetooth | `hci_uart`, `btbcm`, firmware and BlueZ | UART attachment, controller and real pairing |
| SR9900A USB Ethernet, `0fe6:9900` | Raspberry Pi `r8152` route identified in source | Confirm ID and config in the exact Alpine kernel; test ZeroCD/modeswitch if needed |
| GL852G USB hub | Standard USB hub stack with M5IOE1 reset/power | Stable topology and reset behaviour |
| USB-A/C/HAT and OTG | USB core, DWC2 and optional gadget configuration | Physical Host/Slave routing; no assumed simultaneous host/gadget |
| Grove I²C/UART and 5V | Standard buses, GPIO mux and M5IOE1 | Mode selected before use, correct power/current limit |
| EXT 2×7 SPI/I²C/UART/GPIO/USB | Standard buses plus board mux/forwarder | Pin ownership and concurrent use without panel conflict |
| LoRa/NFC/CC1101 and other external modules | Optional device-specific integration over standard buses | Separate module acceptance, not a base-image promise |

Wi-Fi/Ethernet ownership in userland is now NetworkManager; BlueZ manages Bluetooth. This does not replace the kernel, firmware and wiring checks above. See [Settings](settings.md).

## Pins, addresses and shared resources

Physical M5IOE1 `PYG*` labels are not automatically Linux gpiochip indexes. Verify the driver's mapping and DTS rather than substituting a physical suffix as a GPIO number.

| Resource | Wiring / address | Constraint |
| --- | --- | --- |
| LCD SPI0 | G10 MOSI, G11 SCLK, G8 CS0, G25 D/C; G5 TE | One active device on SPI0 CS0; TE remains optional |
| LCD reset/backlight | M5IOE1 `PYG12_LCD_RST` / `PYG10_BL_PWM` | Reset polarity/mapping must be confirmed; no invented reset binding |
| Keyboard | I²C1 `0x34`, G27 IRQ | Reset shares the expander's hub/keyboard line |
| M5IOE1 | I²C1 `0x4f`, G16 reset | Controls several independent peripherals |
| BQ27220 | I²C1 `0x55` | Capacity/NTC parameters, including nominal 1750 mAh, need physical confirmation |
| RX8130 RTC | I²C1 `0x32` | Exactly one active node |
| Audio codec | I²C1 `0x10`; I²S G18 BCLK, G19 LRCK, G20/G21 data | Verify data direction and 12.288 MHz clock/routing against the board |
| Speaker/headphone detect | G24 enable / G17 detect | AW8737A is not an AW882xx device |
| BMI270/BMM150 | SoC I²C1 `0x68` / AUX address `0x10` behind BMI270 | The magnetometer address does not conflict with the codec on another bus |
| IR | G12 TX, G13 RX | Avoid competing alternate functions on the same pins |
| Power detect | G6 | No unreviewed force-off on boot or contact bounce |
| Grove mux | G4: LOW UART, HIGH I²C1 | Initial UART selection; coordinate shared I²C/UART resources |
| Grove 5V | M5IOE1 `PYG4_GROVE_EN` | Enable deliberately; documented limit below 500 mA |
| HAT P0/P1 mux | M5IOE1 `PYG1_HAT_SW` | GPIO G26/G23 by default; USB shares the hub path |
| HAT 5V | M5IOE1 `PYG13_HAT_EN` | Off by default; verify safe polarity |
| CTIA/OMTP | M5IOE1 `PYG6_MIC_SW` | LOW CTIA, HIGH OMTP according to the hardware reference |
| Keyboard/hub reset | M5IOE1 `PYG3_KB_HUB_RST` | Resetting USB can also affect input |
| Keyboard LEDs | M5IOE1 `PYG8/9/11` | Shift/Fn/Sym indicators tied to driver state |
| External SPI | G11 CLK, G10 MOSI, G9 MISO, G7 CS1, G22 extra CS | LCD already owns CS0 |
| External I²C/UART | G2/G3 SDA/SCL, G14/G15 UART | Shared with board/Grove configuration |
| HAT USB | GL852G through P0/P1 | Requires Host mode and matching mux state |

Slave mode changes physical USB routing to USB-A, USB-C1, Ethernet and HAT. A future UI must describe unavailable ports rather than assuming a software toggle can overcome the switch. Do not enable every optional camera/mic/speaker GPIO overlay simultaneously: an active DTS may already own those resources.

## External module selection and ABI

[The kmods recipe](../../packaging/apk/alcard-kmods-rpi/APKBUILD) and [its builder](../../scripts/build-kmods-rpi.sh) evaluate the **actual** matching `linux-rpi-dev` configuration and `Module.symvers`:

| Function | Selection rule |
| --- | --- |
| M5IOE1, GPIO-forwarder, TCA8418, PWM backlight, ES8389, audio machine, power-fail handler | Compile the pinned M5Stack implementations |
| Simple amplifier | Prefer stock `CONFIG_SND_SOC_SIMPLE_AMPLIFIER=y/m`; compile vendor fallback only when absent |
| BQ27220 | Compile vendor BQ27xxx core/I²C only when the stock family is disabled; stop if stock is enabled, pending a coordinated backport/replacement |
| BMI270 | Use stock core and I²C when both are present; compile the vendor pair when both are absent; reject an inconsistent partial configuration |
| BMM150 AUX | Compile the M5Stack bridge. If `CONFIG_BMC150_MAGN=y/m`, use the stock core and stop if any required symbol is not exported. Compile the vendor core only when that stock option is disabled |

The common Kbuild/MODPOST pass resolves cross-module symbols. Do not suppress undefined symbols or install duplicate stock/vendor modules. The BMM150 bridge patch reads `bosch,aux-i2c-addr`, matching the Alcard platform-node DTS; the original vendor `reg` lookup was unsuitable for that root-level platform device. See [the tracked patch](../../patches/m5stack/0001-bmi270-aux-address-property.patch).

The BQ27220 input now uses M5Stack's 19 November profile changes: a 1350 mAh initial full-charge-capacity value, clamped to design capacity, while the v5 design capacity remains 1750 mAh. The local battery overlay no longer requests `ti,use-external-ntc`. The removed raw `bq27xxx_fcc` attribute is not a userspace contract; use the standard `power_supply` attributes. These values describe the driver profile, not a measured battery capacity. Review the driver's actual configuration-write paths before changing capacity/NTC or forcing initialization; gauge initialization, temperature readings and charging still need physical acceptance. The gauge interface does not establish that a separate Linux-controlled charger chip exists.

The current kernel/package contract selects 13 external `.ko`, including `powerfail_suo`. The image verifier expects that set; a provider/Kconfig change requires updating and revalidating the package/image contract, not just changing a table. Lite still installs the common module bundle; it omits absent-device **active DT nodes**, rather than having a separate stripped module APK.

Do not add unrelated vendor `aw882xx`, `tpa6130`, `lsm6ds3tr` or CM4 modules merely because they exist upstream. The standard RTC, IR, USB/Ethernet, Wi-Fi/Bluetooth and DRM drivers remain Alpine-owned. Alternate ST7789 drivers and the vendor `panel-mipi-dbi-m` implementation are not additional default providers.

To check application acceleration on a running board, inspect `/dev/dri/renderD*` and the GLES `GL_RENDERER` on the application’s Wayland display. A renderer of `llvmpipe` means Mesa is rendering on the CPU. The SPI panel has its own DRM device and can display those frames.

The separate BMI270 initialization blob is 8,192 bytes, SHA-256 `2d75e68e343a13ff99be98261dfbd99d9e8c6f267da9e3c5aeb883276ad178db`. Its M5Stack source remains `modules/imu-1.0/bmi270-init-data.fw` at `4f7aeee9fc103ebb03d22cac476bb191ecfb321e`; provenance review matched it to Bosch's `bmi270_config_file[]`. The firmware APK installs it at `/usr/lib/firmware/bmi270-init-data.fw` with the Bosch BSD-3-Clause notice. This exact-byte provenance does not establish permission or compatibility for arbitrary other vendor blobs; see [licensing](licensing.md).

## Internal LCD: the selected DRM/KMS path

Linux VT reaches the panel through fbcon → DRM fbdev emulation → the upstream `panel-mipi-dbi` DRM driver. labwc uses the DRM/KMS device directly. There is no custom framebuffer terminal daemon and no new Alcard DRM driver.

Required kernel capabilities include `CONFIG_DRM`, `CONFIG_DRM_KMS_HELPER`, `CONFIG_DRM_PANEL_MIPI_DBI`, `CONFIG_DRM_MIPI_DBI`, `CONFIG_SPI`, `CONFIG_SPI_BCM2835`, backlight/PWM support, `CONFIG_VT`, `CONFIG_VT_CONSOLE`, `CONFIG_DRM_FBDEV_EMULATION`, `CONFIG_FRAMEBUFFER_CONSOLE` and firmware loading. Verify whether panel MIPI DBI is built in or a module, and that DRM fbdev/fbcon are enabled; include any required modules and firmware in the initramfs. Check the exact new `.config` again for each kernel release; upstream defconfig does not establish Alpine binary settings.

The integrated [v5 DTS](../../board/cardputer-zero/device-tree/alcard-zero-v5.dts) replaces the legacy display node in source. It defines one upstream `panel-mipi-dbi-spi` device on SPI0 CS0, 40 MHz SPI, G25 D/C, M5IOE1-backed backlight and a 35-pixel back porch. The first compatible is `cardputerzero,st7789v`; adding that compatible to the schema is still needed for strict `dtbs_check`.

Panel reset is intentionally not added to the DTS before its expander mapping and polarity are verified. TE is also not enabled speculatively. DT references and deferred probe must establish expander/backlight dependencies; arbitrary service sleeps do not solve the dependency graph. Verify the merged DT contains neither a second active CS0 display nor a conflicting spidev node.

The panel initialization is **adapted from the pinned M5Stack implementation**, recorded in [st7789v3.toml](../../board/cardputer-zero/firmware/st7789v3.toml), and converted by [mipi-dbi-firmware.py](../../tools/mipi-dbi-firmware.py) to the Linux MIPI DBI v1 format. The installed name is `/usr/lib/firmware/cardputerzero,st7789v.bin`.

This file is a command stream, not executable device code: 15 magic bytes, one version byte, then command records. A delay uses the NOP record `(00,01,ms)`. The source reference is M5Stack's `st7789v_m5stack.c`, `HSD20_IPS=1`, `init_display()`, `set_var(90°)` and `HSD20_IPS_GAMMA`. Firmware byte changes require a package revision/version change, regenerated hashes, and validation against the Linux parser.

The current specification produces 93 bytes and 16 steps, SHA-256 `cb8a403f7f7648622b386f312a5dd3e42d706c3419e1fd5216a36289d399fbe2`. It retains the source sleep-out delay (120 ms), RGB565 pixel format (`0x55`), landscape `MADCTL=0xA0`, porch/voltage settings, both gamma curves, inversion and display-on sequence. This verifies structure and reproducibility, not the real glass: orientation, RGB/BGR, 35-pixel offset, row wrap, timings and blank/unblank must still be tested.

For the Linux console the panel driver needs its firmware when it probes. Include the matching modules and firmware in initramfs for early Linux output. The standard v5 U-Boot menu initializes SPI0 and the backlight before Linux and embeds the panel commands in its own payload. See [boot and recovery](boot-updates.md).

Do not hardcode `/dev/dri/card0` or `/dev/fb0`: SPI LCD and VC4/HDMI can be separate DRM devices. Confirm fbcon selection and HDMI hotplug on hardware. Keep `console=tty1`; disabling DRM fbdev emulation would remove the intended console path. The single tty1 dispatcher selects Hello and then getty or greetd according to the installed mode.

## Current board configurations

[Standard v5](../../board/cardputer-zero/boot/alcard.cfg) enables the integrated board, battery and BMI270/BMM150 overlays, IR RX/TX and DWC2. It also enables the IMX219 camera. [Lite](../../board/cardputer-zero/boot/alcard-lite.cfg) omits the absent sensor/camera configuration. A separate BMI270-only DTBO exists for an explicitly verified sensor variant, but does not implement automatic SKU detection.

The standard v5 mounting uses `dtoverlay=imx219,rotation=0` in the boot configuration. The default overlay rotation of 180° inverts the preview and captured frames.

A standard v5 captured a 3280×2464 JPEG using libcamera and the VC4 ISP with the internal Unicam buffer limits set to one. Minute-long hardware H.264 recordings used the V4L2 encoder. On the tested device a 30/1 GStreamer capture request produced 40 ms sensor timestamps. A 36/1 request produced approximately 33.3 ms timestamps. Check packet timestamps when qualifying a mode. For simultaneous recording and preview, request a separate 256×144 YUV420 stream from the ISP and limit presentation to 15 fps. Scaling the full 1080p recording in the preview branch caused frame gaps. H.264 Baseline level 4 with a 6 Mbit/s target and a queue before the MP4 muxer worked with the separate ISP stream. The camera uses two internal Unicam buffers for video. The standard v5 reserves 128 MiB of contiguous DMA memory for graphics, camera and codec buffers. On the test board, a wrapped first sensor timestamp could make the MP4 muxer accept only audio until recording stopped. The camera timestamps raw video and preview buffers on the pipeline clock before the encoder and uses the same clock for PipeWire capture.

Only the chosen board-profile owns `/boot/alcard.cfg`. It contains device settings; root PARTUUID and `console=tty1` belong in `cmdline.txt`. Packages and boot staging are described in [packaging](packaging.md) and [boot and updates](boot-updates.md).

## Cap LoRa-1262 and MeshTerm

The optional Cap shares SPI0 with the LCD. On the standard v5 the LCD uses CS0 and the radio uses `/dev/spidev0.1`. The upstream Cardputer Zero profile sets `ext_usb_gpio_fun=0` and `ext_5v_out=1`, uses BCM26 for reset, BCM22 for BUSY and BCM23 for DIO1, and enables the antenna path through the expander on I²C1 at `0x43`. The presence of a spidev node alone does not detect the Cap. On one physical v5 the expander returned ID `0xa2` and SX126x register `0x0320` returned `SX1261 V2D 2D02`.

The graphical image includes `alcard-meshterm` (MeshTerm 1.0.2). With the Cardputer powered off, fit the LoRa-1262 Cap and its antenna. After login, choose **MeshTerm** in the application menu or run `alcard-meshterm` in Graphics. The launcher selects fullscreen Foot and bitmap Terminus at 6×12, giving 53 columns and 14 rows on the built-in display. On an existing Graphics installation with the Alcard signing key and current Cap permissions, install the signed local package with `doas apk add ./alcard-meshterm-1.0.2-r0.apk`. The equivalent terminal command is `meshterm --platform cardputer-zero --spi`. Set the same region, radio preset and channel as the peer. If the new node has an empty channel list, configure the same channel on both devices before testing reception. Radio identity, channels and preferences live in each user's home. An earlier per-user `~/.local/share/applications/meshterm.desktop` takes precedence over the packaged launcher; move that old shortcut aside to use the system entry.

Two MeshTerm devices exchanged test messages in both directions on the standard Public channel using the USA/Canada preset (910.525 MHz, 62.5 kHz bandwidth, SF7, CR 4/5). Select the preset used by the other device.

After a reboot on a v5 with the LoRa-1262 Cap, MeshTerm started from the Shell menu under the primary account and initialized its receiver without a manual permissions script. From `alcard-hello-0.1.0-r12`, OpenRC loads `i2c-dev` at boot. On Cardputer Zero the `alcard-cap` group can open SPI0 CS1, I²C1 and the SoC GPIO controller and write the EXT power and GPIO/USB mux controls. With `alcard-hello-0.1.0-r13`, the same group can control Grove power and its UART/I²C switch, open the shared external UART, and access USB devices and USB serial adapters on the three external host ports. On a standard v5, the primary user opened the UART and toggled both Grove controls after reboot. Data transfer over Grove/UART and access to an external USB peripheral still need an attached accessory. This grants raw access to the shared bus and GPIO controller. Hello enrols its primary account on setup or upgrade. For an additional trusted account run `doas addgroup USER alcard-cap` once. A new login picks up group membership. The application controls header power while in use. [Upstream Cardputer Zero guide](https://github.com/jpmartineau/MeshTerm/blob/1877906c3e27a78b5760f21640f93d1791687850/docs/devices/cardputer-zero.md)

## Collect a device report

From a root shell on the booted device:

```sh
alcard-diag > /root/alcard-diag.txt
```

`alcard-diag` is installed by `alcard-boot-zero`. It reads image identity and package versions, kernel/DT, partition and growroot state, OpenRC services, modules, input/display/backlight/battery/IIO, radio status, audio enumeration and recent kernel messages. It does not change radio or power state. Failed command probes are reported; this is a diagnostic snapshot, not an automated pass of the acceptance checklist. Attach it to the observations for the exact image/card.

## Physical acceptance checklist

For a hardware change, record the source and package versions on standard v5 and select the affected checks below.

1. Cold boot, selected CM0 base DTB, kernel ABI, partition 2/ext4 expansion on a larger card, preserved BOOT partition/identifiers/data, persistent root and normal reboot. Repeated boot must not redo completed work.
2. Internal DRM/fbcon output, readable Hello/login, panel geometry/colour, backlight cycle and HDMI coexistence.
3. Built-in keyboard, Fn/Sym/Shift/Meta, fast chords and the 300 ms boundary, LEDs and shared hub-reset effects.
4. Battery readings/charging, RTC, power-off and the physical switch without filesystem corruption.
5. Audio playback/capture, headphone routing, amplifier and headset microphone mode.
6. Sensor and camera detection with the expected IIO and media topology on standard v5.
7. Wi-Fi/Bluetooth/Ethernet, USB Host/Slave and hub recovery.
8. IR and external ports with correct mux, power limits and conflict-free ownership.

For each Alpine-owned driver, inspect the exact target Kconfig and, when built as a module, its `.ko`, `modinfo` and `modules.alias`. Match DT `compatible` values to `MODULE_DEVICE_TABLE`/module aliases; a source driver name alone does not prove automatic binding. For SR9900A, check `USB_DEVICE(0x0fe6,0x9900)` and `CONFIG_USB_RTL8152` in the exact Alpine sources/configuration before accepting the Ethernet route.

Review `dmesg` for firmware requests, unresolved dependencies, I²C/SPI errors, repeated deferred probes and driver conflicts. This checklist is not marked passed by a source audit, QEMU session or isolated package installation. Verification boundaries are in [current status](status.md); remaining work is in [roadmap](roadmap.md).
