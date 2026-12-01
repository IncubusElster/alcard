# Current project status

**Language:** English · [Русский](../ru/status.md)

> Scope: current source tree · Updated: 2026-12-01

**Alcard is an experimental project at the hardware bring-up stage.** The source contains the system components described below. A supported public device image and Alcard APK update channel are not available yet. Current verification results belong to the exact source and artifacts checked by [Alcard CI](https://github.com/IncubusElster/alcard/actions/workflows/ci.yml).

On a standard v5, boot, automatic ROOT expansion, tty login, the Graphics desktop and PNG icons have been observed on the built-in screen. Full peripheral acceptance and a fresh-card test of each new image remain open.

## Implemented capabilities

Installed-package and VM passes in the table refer to the historical baseline identified below. They do not automatically apply to the current kernel/BSP or rebuilt images.

| Area | Current implementation | Remaining acceptance or feature boundary |
| --- | --- | --- |
| Board and image tooling | v5/v5-lite profiles, Linux 6.18.64, BSP `a3fd3e8` with tracked backports, signed APK/image builds, source/package manifests and separate dev images | Complete physical Cardputer boot/device acceptance is open |
| Installation | Automatic p2/ext4 expansion, Hello, administrative account policy and Graphics, Graphics Minimal, Console choices | All three VM login modes and interactive Hello passed on the same signed APK set; repeat on a freshly written card for each published revision |
| Settings and networking | Eight Ratatui sections, shared settings core, NetworkManager profiles, BlueZ and one system-language setting | Installed doas/su, Ethernet NetworkManager profile changes, locale and reboot persistence passed in VM; Wi-Fi connectivity was observed on v5; Bluetooth pairing remains open |
| Desktop | Application menu, Recent, notifications, themes, search and quick settings | Installed runtime, login modes, live locale/theme settings and persistence passed in VM; a standard v5 displayed Shell on the 320×170 panel and a decorated Foot window on HDMI at 1360×768. Settings launched from Menu in a floating HDMI window. Home/Recent focus and window migration on unplug were exercised. Reconnecting this monitor during lock restored its preferred mode before unlock |
| Authentication and recovery | Separate graphical polkit agent, native PAM session lock, login/session supervision and recovery | Real PAM/compositor/VM checks and physical sleep/wake have different scopes |
| Display, audio and power | Idle/output-power policy, brightness, PipeWire/WirePlumber volume/mute, sleep coordination and battery policy | HDMI stereo playback at 48 kHz and built-in microphone capture were observed on v5. Battery discharge, suspend/resume and power measurements remain open. |
| Boot updates | Persistent ext4 ROOT and one FAT boot partition | Automatic BOOT updates and recovery are not implemented |
| MeshTerm | Signed graphical-image APK, terminal launcher and persistent Cap permissions | The signed APK was installed in a clean Alpine aarch64 root and its CLI, SPI imports and bitmap font were checked. Two-way Public channel traffic and launch after reboot were verified on standard v5 with the LoRa-1262. A fresh-card run of the packaged launcher remains open. |
| Camera | Standalone fullscreen application with a 4×3 preview gallery, JPEG and H.264/AAC MP4 capture | A standard v5 recorded 3280×2464 photos and one-minute clips averaging 30.0 fps at 720p and 29.2 fps at 1080p. A fresh-card run remains open |
| GUI Settings | Shared operations and a working terminal frontend | A separate graphical Settings application is planned |
| Documentation and licensing | Primary English guides, full Russian translations and GPL-3.0-or-later with identified upstream exceptions | Distributed binaries still need a complete dependency notice/source bundle |

The feature contracts are in [overview](overview.md), [settings](settings.md), [desktop](desktop.md), [security](security.md), [power and audio](power-audio.md) and [hardware](hardware.md). This page records readiness boundaries; it is not a second specification for those components.

## Historical accepted software baseline

The last full sequential software acceptance is [Alcard CI run 45096681285](https://github.com/IncubusElster/alcard/actions/runs/45096681285) for `164878f686511ed63d6471da30f2cd818e667829`. Its machine-readable `result.json` records all seven stages with exit code 0 and unchanged inputs. Nine signed APKs, five installed runtime groups, three login-mode VMs, Hello and 26 installed Settings scenarios passed. The VM checked ordinary-user doas/su, failed/cancelled authorization and terminal restoration, real NetworkManager virtual Ethernet DHCP/static IPv4, service recovery, EN/ES/RU locale, Shell theme and reboot persistence. This source remains a **historical accepted software baseline**. Kernel/BSP changes, automatic ROOT expansion, diagnostics and image identity are newer production inputs and require fresh build/image verification. The earlier nine APKs and VM result do not accept the current physical-device image. Keep the original run artifacts as evidence; Actions artifact retention is limited.

## How to read verification results

| Level | Evidence to inspect | Limit of a successful result |
| --- | --- | --- |
| Static preflight | `bash build.sh audit` and `python3 tools/check-docs.py` | Syntax, declared inputs, package relationships and documentation consistency; no compilation or package installation |
| Source checks | The source-check result for the selected commit in CI | Formatting, tests, lint and dependency boundaries on the architecture actually run |
| Private D-Bus | Named NetworkManager/BlueZ protocol receipts from the exact compiled client/agent | Ownership, prompts and cancellation against simulated service peers; no real daemon policy or radio |
| Installed packages | A fresh APK set, exact package versions/hashes and native scenarios from a manual acceptance run | Installed payload and the exercised real or simulated services; no physical device guarantee |
| Login VM | Sequential Graphics, Graphics Minimal and Console results using the same APK set | Alpine userland provisioning/login/recovery on the virtual platform |
| Physical device | Board revision, image/package hashes, kernel/firmware and observed hardware results | Only the tested device and operations |

Use the run summary and artifacts to distinguish PASS, FAIL, BLOCKED, NOT RUN and CANCELLED. A source-only success does not mark installed packages, VM login or the physical device accepted. An ignored test is not a passing integration scenario. The [testing guide](testing.md) describes how to obtain each level with one CI runner.

## Release limitations

- The [full Alpine aarch64 acceptance on source commit `164878f`](https://github.com/IncubusElster/alcard/actions/runs/45096681285) passed: nine signed APKs, five runtime groups, all three login modes, interactive Hello, 26 installed Settings scenarios and reboot persistence. This is a software acceptance, not a physical Cardputer certification. Private-bus BlueZ/NetworkManager tests use simulated service peers; installed Settings uses real NetworkManager on isolated virtual Ethernet. Physical Wi-Fi connectivity was observed on v5. Bluetooth pairing and real bluetoothd service policy still require verification.
- The current image verifier requires the intended normal/developer root state, and developer images use a distinct filename and manifest mode. This source-level contract still requires acceptance of each freshly built image; it does not certify the historical image retroactively.
- There is no configured public Alcard APK channel or implemented automatic BOOT update/recovery mechanism.
- Remaining physical checks include Bluetooth pairing, headset routing, Grove data exchange, USB peripherals, battery discharge, suspend/resume and energy measurements.

Opening the source repository as experimental work and publishing a supported device image are separate decisions. The [active roadmap](roadmap.md) states the remaining work and completion criteria.

## Keeping status current

Keep current contracts in these guides. CI logs and machine-readable outputs belong to the run artifacts; a distributed release must carry its own durable source/package/image provenance. Update this page when a readiness boundary changes, and link the applicable current workflow or release. Do not copy development checkpoint narratives, old run IDs or obsolete plans back into the maintained source tree.
