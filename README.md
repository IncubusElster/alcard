# Alcard

**English** · [Русский](README.ru.md) · [Documentation](docs/README.md)

Alcard is a compact **Alpine Linux distribution for M5Stack Cardputer Zero**, built around OpenRC, APK, a keyboard-operated interface and a Wayland desktop with VC4 acceleration on standard v5.

**Development status: experimental, hardware bring-up.** The historical software baseline on commit `164878f` passed full Alpine aarch64 acceptance of source, signed APKs, installed services, login modes, Hello and Settings ([CI evidence](https://github.com/IncubusElster/alcard/actions/runs/45096681285)). On a standard v5, boot, automatic ROOT expansion, tty login, the Graphics desktop and PNG icons have been observed on the built-in screen. Full peripheral acceptance and a fresh-card test of each new image remain open. Standard v5 images target Alpine 3.25. The signed Atomic channels are `stable`, `dev` and the series-pinned `3.25`. [Release channels](docs/en/packaging.md#hosting-apk-and-atomic-releases)

Standard v5 has two card editions. Build classic Alcard with `bash build.sh image-v5` and Alcard Atomic with `bash build.sh image-atomic-v5`. Atomic ships three signed profiles for offline selection and later switching. [Image build guide](docs/en/building.md)

## What is implemented

- A shared image with **Graphics**, **Graphics Minimal** and **Console** first-run choices.
- **Hello / Settings** in Rust and Ratatui. `alcard-settings --hello` is the first-run wizard; ordinary `alcard-settings` opens eight standard sections plus Flatpak apps when installed.
- **NetworkManager** for network ownership and saved connection profiles, including the Hello path.
- **Alcard Shell** on SCTK, tiny-skia and Wayland shared-memory buffers, with an application menu, recent windows, notifications, themes and quick settings.
- Separate **graphical polkit agent** and **PAM-backed session locker**.
- **PipeWire / WirePlumber** audio in the main Graphics session, brightness and volume controls, idle/display handling, suspend coordination and battery policy.
- **Camera and MeshTerm** in the graphical image. Camera takes 4:3 or 16:9 photos up to 3280×2464 and records video with sound. MeshTerm opens in Foot with a dedicated Terminus profile for the LoRa-1262 Cap.
- Cardputer Zero board profiles, keyboard data, Alcard Pixel fonts and signed APK/image build tooling.
- Automatic growth of the persistent ROOT partition/filesystem to the card size, a 4 GiB swap file after expansion, separate developer-image identity and an installed hardware diagnostics command.

The user interface currently supports English, Russian and Spanish. MeshTerm 1.0.2 uses English. This documentation has an English primary edition and a maintained Russian translation. The standalone graphical Settings application remains planned; the desktop Settings entry currently opens the same TUI in a terminal.

## Installation modes

| Hello choice | Session | Classic Alcard | Alcard Atomic branch |
| --- | --- | --- | --- |
| Graphics | labwc with Alcard Shell and its agents | Keeps Shell and Foot | `alcard-shell` |
| Graphics Minimal | labwc with Foot | Keeps both graphical package sets | `alcard-console` |
| Console | Console login, TUI Settings and networking | Removes the graphical package set | `alcard-base` |

Details: [installation and first boot](docs/en/installation.md), [desktop controls](docs/en/desktop.md), [settings](docs/en/settings.md), [authentication and recovery](docs/en/security.md).

## Start here

| Goal | Guide |
| --- | --- |
| Understand the design and current boundaries | [Overview](docs/en/overview.md) |
| Prepare a clean build environment and build packages/images | [Building Alcard](docs/en/building.md) |
| Use Hello and ordinary system settings | [Installation](docs/en/installation.md) and [Settings](docs/en/settings.md) |
| Check or stage an Atomic update, inspect package layers and rollback | [apk-ostree](docs/en/apk-ostree.md) and [release channels](docs/en/packaging.md#hosting-apk-and-atomic-releases) |
| Work on the Cardputer Zero BSP | [Hardware](docs/en/hardware.md) and [boot/update design](docs/en/boot-updates.md) |
| Change code or documentation | [Contributing](CONTRIBUTING.md) and [testing](docs/en/testing.md) |
| Find unfinished work | [Roadmap](docs/en/roadmap.md) |
| Understand what was actually verified | [Current status](docs/en/status.md) |

The complete build route is in one [build guide](docs/en/building.md). Run this cheap source preflight from the repository root before preparing a build environment:

```sh
bash build.sh audit
python3 tools/check-docs.py
```

These checks do not build APKs or boot a VM. Builds use a prepared Alpine aarch64 environment; the normal workers do not install their prerequisites or generate signing keys automatically. Generated files, caches and local signing inputs belong in ignored `.alcard-local/` storage.

## Current readiness

[Alcard CI](https://github.com/IncubusElster/alcard/actions/workflows/ci.yml) is the single verification entry point. It uses one runner, runs static/documentation preflight on changes, and adds Alpine source checks when code or build inputs change. Full package, VM and Hello acceptance is an explicit manual mode with sequential stages.

**Historical software acceptance:** [full Alpine aarch64 acceptance on `164878f`](https://github.com/IncubusElster/alcard/actions/runs/45096681285) passed with nine freshly signed APKs, Graphics/Graphics Minimal/Console login, interactive Hello, installed Settings/NetworkManager and reboot persistence. Real daemon and virtual Ethernet behavior are distinguished from simulated BlueZ peers and device-specific fixtures in the CI receipts. The current kernel/BSP, ROOT expansion and image-tooling changes are newer than that baseline. Fresh package/image checks must identify the new source and artifacts; the old nine APKs do not validate them. Standard v5 device checks cover the desktop, camera, Wi-Fi, HDMI audio/video and Cap LoRa-1262. Physical suspend/resume, battery discharge, Bluetooth pairing and a fresh installation of the current image remain open.

The [source preview notes](RELEASE_NOTES.md) describe the first source-only publication. The [current status](docs/en/status.md) separates implemented features, automated checks and release limitations. Follow the [roadmap](docs/en/roadmap.md) for remaining work and [packaging](docs/en/packaging.md) for current package inputs.

## License

Original Alcard work is licensed under **GPL-3.0-or-later**. See [LICENSE](LICENSE) and [NOTICE](NOTICE). M5Stack-derived hardware material, Bosch firmware and UNSCII font data retain their separately identified licenses; see [third-party notices](THIRD_PARTY_NOTICES.md) and the [licensing guide](docs/en/licensing.md).
