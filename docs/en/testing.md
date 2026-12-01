# Testing and acceptance

**Language:** English · [Русский](../ru/testing.md)

> Scope: current source tree · Updated: 2026-12-01

Alcard records what a check actually exercised. Source tests, installed packages, a real login in a VM and a physical device are separate levels of evidence. A green result at one level does not imply success at the next.

Read [current status](status.md) for readiness boundaries and the current CI run for the exact source, artifacts and result. This guide describes the available verification routes; a documented check is not an assertion that it has run.

## Choose the smallest relevant check

| Level | What it verifies | Environment and effects | What it does not establish |
| --- | --- | --- | --- |
| Static source | Script syntax, package relationships, declared assets, localization keys and configuration structure | Local Bash/sh/Python; no package installation, cargo build, privilege escalation or network in `audit-build.sh` | Compilation or actual APK dependency resolution |
| Rust source | Formatting, unit tests, Clippy, compilation and dependency boundaries | Native toolchain; writes build/cache files and may fetch dependencies unless offline | Installed package content, real login or device behavior |
| Process fixtures | Supervisor, dispatcher, worker and failure behavior with controlled child processes | Temporary files/processes and isolated test paths | A production login or real system service policy |
| Private D-Bus integration | Production NetworkManager/BlueZ client requests, ownership, replies and cancellation | A private `dbus-daemon` and explicitly simulated service peers; no system bus or radio | Real daemon policy, Wi-Fi authentication or physical Bluetooth interoperability |
| Native installed session | Fresh signed APKs, installed binaries/assets, actual compositor/PAM or isolated audio as defined by each scenario | Disposable native container and dedicated test users/services | Physical GPIO, radio, battery, kernel sleep or an entire booted system |
| Login VM | First-run provisioning, PAM/elogind session, policy and recovery across three installation modes | One isolated aarch64 QEMU base, sequential modes and disposable credentials | CM0 boot firmware, board drivers, physical input or energy use |
| Physical Cardputer | The actual board, display, keyboard, interfaces, power and update path | Recorded board/SKU, kernel, packages and manual observations | Other hardware revisions or untested kernel versions |

## Static preflight

From the repository root:

```sh
bash build.sh audit
python3 tools/check-docs.py
```

This dispatches to [audit-build.sh](../../scripts/audit-build.sh). It checks Bash and selected POSIX scripts, all APKBUILD syntax, Python parsing, the full-image package contract, required assets, keyboard layouts and EN/RU/ES catalog consistency. It does not install dependencies or build packages.

[package_metadata.py](../../tools/package_metadata.py) reads current recipe versions and kernel identity without executing APKBUILD. The audit checks exact own-package/kernel dependency pins for consistency. The recipes remain the source of version choices; a stale dependency pin fails rather than being silently accepted.

For a documentation-only change, check both language copies, local links/anchors, commands, identifiers and validation boundaries. The documentation checker compares all topic pairs and the root entry points. Generated CI results remain run artifacts.

## ROOT expansion, image identity and keyboard regressions

The focused image/boot helper checks are:

```sh
python3 tools/test-growroot.py
python3 tools/test-image-identity.py
```

The growroot suite checks layout admission, identity preservation and failure/retry behavior. Its real integration cases need `sfdisk`, `growpart`, `mkfs.ext4`, `mkfs.vfat`, `resize2fs`, `dumpe2fs`, `debugfs`, `blkid` and `e2fsck`. Without them, those cases are explicitly skipped. Require the real sparse-file cases in an environment with those tools:

```sh
python3 tools/test-growroot.py --require-tools
python3 tools/test-image-identity.py --require-tools
```

These cases use real partition/ext4 tools on temporary regular files and check the BOOT partition, ROOT UUID and existing ext4 data. They replace mounted-root discovery and the kernel partition-size boundary; they neither mount loop devices nor write a real card. They cannot establish the running Raspberry Pi kernel’s response when enlarging its mounted root partition. The image identity suite covers normal/developer credentials, public-key validation, source identity, a small real FAT/ext4 image and rejection of changed BOOT content. Its integration also requires `mcopy`, `mdir` and `mtype` from mtools; missing tools are explicit skips unless `--require-tools` is set. It does not build or accept the full production image.

The keyboard regression harness compiles the patched M5Stack modifier state machine with a host C compiler and stub input/LED callbacks. Point it at the extracted upstream tree **after** the tracked patches have been applied:

```sh
ALCARD_PATCHED_M5=/absolute/path/to/patched-m5stack-source
python3 tools/test-bsp-keyboard.py "$ALCARD_PATCHED_M5"
```

This checks tap/chord/hold/double-tap ordering, the 300 ms boundary and independent modifier state. It does not load a kernel module or exercise TCA8418 IRQs and physical LEDs. The module builder does not run this harness automatically.

Use `bash build.sh all-v5` or `all-v5-lite` to rebuild the complete current package/image inputs and run deep offline image verification. Retain the resulting image, checksum and manifest. Historical acceptance of the nine user/session APKs does not accept a changed kernel, BSP, ROOT expansion helper or full Cardputer image.

## Rust source checks

There are five independent manifests/lockfiles to check:

| Manifest | Scope |
| --- | --- |
| [`rust/Cargo.toml`](../../rust/Cargo.toml) | Console Settings/Hello, setup backend and shared non-GUI crates |
| [`rust/crates/alcard-ui/Cargo.toml`](../../rust/crates/alcard-ui/Cargo.toml) | Shared graphical presentation |
| [`rust/apps/alcard-shell/Cargo.toml`](../../rust/apps/alcard-shell/Cargo.toml) | Shell and radio helper |
| [`rust/apps/alcard-polkit-agent/Cargo.toml`](../../rust/apps/alcard-polkit-agent/Cargo.toml) | Graphical polkit agent |
| [`rust/apps/alcard-lock/Cargo.toml`](../../rust/apps/alcard-lock/Cargo.toml) | Independent session locker |

Use the native dependencies from [building](building.md). The native source preflight requires Alpine Rust **1.96.1 or newer** and a musl host matching `apk --print-arch`.

A full source pass in an already prepared native environment is:

```sh
for project in rust rust/crates/alcard-ui rust/apps/alcard-shell rust/apps/alcard-polkit-agent rust/apps/alcard-lock; do
  cargo fmt --manifest-path "$project/Cargo.toml" --all --check
  cargo test --manifest-path "$project/Cargo.toml" --locked --all-targets
  cargo clippy --manifest-path "$project/Cargo.toml" --locked --all-targets -- -D warnings
  cargo build --manifest-path "$project/Cargo.toml" --locked
done
python3 tools/audit-shell.py
```

`audit-shell.py` calls `cargo metadata --locked` to inspect resolved dependency graphs. It therefore requires Cargo and available dependencies; it is not a Python-only offline syntax check. It verifies, among other boundaries, that Console remains GUI-free and that Shell does not absorb authentication dependencies.

The existing host-side shortcuts use the prepared Alpine aarch64 Distrobox:

```sh
bash build.sh polkit-check
bash build.sh shell-check
bash build.sh lock-check
```

These commands select distribution `/usr/bin` Rust tools and isolated Cargo directories to avoid shared-home host shims. They do not replace the separate console workspace check. They also do not prove that the graphical agent or locker has authenticated a real login.

### Offline native Alpine source pass

[check-alpine-source.sh](../../scripts/check-alpine-source.sh) supports Alpine 3.24 **x86_64 or aarch64** and does not create the environment itself:

```sh
bash scripts/check-alpine-source.sh preflight
bash scripts/check-alpine-source.sh source
```

Populate its native Cargo cache first, or point `ALCARD_CARGO_HOME` at an existing compatible cache with all five projects' dependencies. Source mode uses `--offline --locked`; it does not silently install missing prerequisites. Preflight checks tools, native libraries, PAM development files, the cache and AF_UNIX socket availability. Exit status 2 means blocked prerequisites, not a failed application test. Source mode creates a new evidence directory and fingerprints inputs before/after the run.

An aarch64 success does not establish x86_64 acceptance. Record each actually executed architecture separately.

## Process fixtures and production package checks

The following source tests exercise session supervision with controlled subprocesses rather than touching an existing desktop session:

```sh
python3 tools/test-session-client.py --shell /bin/sh
python3 tools/test-audio-session.py --shell /bin/sh
python3 tools/test-tty1-dispatch.py --shell /bin/sh
```

Use `/bin/ash` in Alpine to validate its actual POSIX shell. Temporary fixture directories and child processes are part of these tests. Their success is not evidence that a device's audio codec, PAM configuration or radio works.

Production package builders use `--release --locked --bins`. [verify-production-build.py](../../tools/verify-production-build.py) rejects test, example and benchmark compiler artifacts, checks expected release executables, and compares installed ELF hashes and exact package file lists against those builds. Tests remain in separate source files under `#[cfg(test)]`; removing them from the repository is not a release requirement.

After building the required signed session APKs, the supported local package installation check is:

```sh
bash build.sh shell-install-verify
```

It uses a disposable rootfs under `.alcard-local/`. Read [packaging](packaging.md) for the exact package set and install behavior. A package-content success is still distinct from login/VM acceptance.

## One workflow and one runner

[Alcard CI](../../.github/workflows/ci.yml) is the only workflow. Each run has one `ubuntu-24.04-arm` job. A repository-wide concurrency group prevents overlapping runs; stages inside the job are sequential. There is no architecture or login-mode job matrix.

| Trigger/mode | Work performed |
| --- | --- |
| Documentation/license-only push or pull request | Static source audit, documentation/link checks and inexpensive CI/metadata fixtures |
| Code, build input or workflow change | The same preflight plus native Alpine source checks |
| Manual `source` (default) | Preflight and all five native Alpine workspace checks |
| Manual `acceptance` | Preflight, source checks once, private D-Bus cases, fresh current APKs, installed runtime, three login modes, interactive Hello and installed Settings |
| Manual `hello` with `baseline_run` | Verify an earlier run's APK/runtime/login evidence and unchanged production inputs, then run a fresh persistent Hello/Settings guest with those exact signed APKs |

Path selection includes board inputs, patches, package recipes, scripts, tools, keyboard/font data, Rust and the workflow itself. Unknown or incompletely compared paths select the source gate conservatively. Choosing a manual mode is an explicit cost decision; ordinary documentation work does not build APKs or boot a VM.

The host orchestrator [run.sh](../../scripts/ci/run.sh) requires one disposable non-root Actions runner; it deliberately refuses an ordinary workstation invocation. [container.sh](../../scripts/ci/container.sh) installs dependencies and isolated test services only inside its disposable Alpine container, with source/package builds under a normal build user. Do not run fixture root-setup portions on a workstation or installed Cardputer.

Source mode has a 25-minute internal budget and a 35-minute workflow limit. Acceptance has a 55-minute internal budget and a 65-minute workflow limit. Hello continuation has a 20-minute internal budget and a 25-minute workflow limit. The additional workflow allowance covers setup, cache and artifact handling. A timeout is a failed or cancelled check, not partial acceptance.

### Source mode

The source gate runs static preflight, formatting, tests, Clippy and compilation across all five workspaces, then the dependency architecture audit and session/audio/tty dispatcher fixtures. The native source helper uses the prepared Alpine toolchain and locked dependencies. Report the actual architecture; ARM64 success does not imply an x86_64 run.

The inexpensive orchestration fixtures can also run locally:

```sh
python3 scripts/ci/test-select.py
python3 scripts/ci/test-hello-baseline.py
python3 scripts/ci/hello/test-platform.py
python3 tools/test-package-metadata.py
python3 scripts/ci/settings/test-observer.py
```

They test path/mode selection, CI script names against Python standard-library collisions, safe startup of the Settings protocol runner, metadata parsing/drift and the private terminal observer's framing and redaction. The startup check stops at the runner's environment guard; it does not start a private bus or execute an integration case. These fixtures do not replace the application source or runtime gates.

The baseline fixtures reject untrusted or incomplete receipts, modified production inputs and invalid archives. The QMP fixtures use small pipe peers to check startup diagnostics, reply handling, deadlines and cleanup without QEMU or guest code. For either VM mode, the Actions runner also initializes the actual Hello QEMU platform with stopped VCPUs and no disk, kernel or credentials before the expensive gates. The shared virtual NIC arguments explicitly disable the unused PXE option ROM. A successful platform check establishes QEMU startup, not a guest boot or a Settings result.

### Manual acceptance mode

Select the desired ref in GitHub Actions and choose `acceptance`. All stages use the current checkout and run sequentially on the same runner:

1. Perform the native Alpine source gate once, then explicitly run the NetworkManager/BlueZ private-bus integration cases as the ordinary build user.
2. Build a fresh signed set of all eleven user/session APKs and verify production binaries and payloads. The clean-root MeshTerm check opens the installed CLI, imports its SPI/Bluetooth modules and verifies the 12-pixel Terminus face. RF exchange requires hardware.
3. Install that exact set into the disposable native environment and exercise [session runtime](../../scripts/check-session-runtime.sh).
4. Stage the same signed APKs for one login guest base; do not rebuild a different set between levels.
5. Exercise Graphics, Graphics Minimal and Console sequentially.
6. Run interactive Hello, installed Settings, reboot/persistence checks and the bounded idle-measurement scenario with those same APKs through the [Hello harness](../../scripts/ci/hello). The [Settings harness](../../scripts/ci/settings) reuses this persistent guest and its provisioned ordinary account.

Native cases include real compositor/PAM and isolated PipeWire where specified; battery/backlight and mutating login1 operations use controlled fixtures. Virtual output hotplug does not establish SPI display hotplug or physical power savings. The VM uses Alpine userland on its virtual kernel, not the Cardputer firmware/BSP. See [power and audio](power-audio.md) and [security](security.md) for feature boundaries.

The workflow caches dependencies and compiler output under `.alcard-local/ci-cache/`; full acceptance always builds fresh APKs. Packages use ephemeral CI signing keys, not a public release key. Private guest credentials, full guest disks and signing private keys are excluded from uploaded evidence and cleaned by the harness.

### Hello continuation from accepted APK/runtime/login stages

Use manual mode `hello` and provide `baseline_run` when a trusted full acceptance run completed its source, protocol, APK, native runtime and all three login-mode stages, and only Hello/Settings needs another pass. The run must be a completed manual `Alcard CI` run on `main` in the same repository, with an available artifact from its exact attempt. Its commit must be an ancestor of the current checkout. An overall failed run is eligible only when the preceding six stages passed and its final failure was the Hello/Settings stage.

[hello-baseline.py](../../scripts/ci/hello-baseline.py) retrieves the artifact with the workflow's read-only Actions token through `gh api`. It checks the archive digest and paths, the original clean source fingerprint against Git, successful component receipts, eleven APK hashes and the public signing key. Production inputs must match the current clean checkout. The only permitted differences are the documented CI orchestration/continuation files, the Hello/Settings harness and Markdown files under `docs/`; changes to production code, recipes, lockfiles, native acceptance gates or other build inputs require full `acceptance`.

The continuation imports those exact signed APKs, creates a fresh private Hello guest and runs the ordinary interactive Hello, Settings, reboot/persistence and idle-sampling scenarios. It skips Cargo caches, package compilation, native runtime and the already accepted three-mode login pass. Imported evidence and `verification.json` live under `.alcard-local/ci/hello/baseline/`; the current continuation result is `.alcard-local/ci/hello/result.json`. Inspect both source identities and their shared APK hashes. A successful continuation is a composite receipt with explicitly reused scopes; the original failed run remains failed. Expired, incomplete or incompatible baseline artifacts require a new full acceptance run.

### Results and artifacts

Public output is collected under `.alcard-local/ci/`, `.alcard-local/ci-packages/` and `.alcard-local/ci-login/evidence/`. Native stage receipts are under `.alcard-local/ci/source/` or `.alcard-local/ci/acceptance/`. The workflow uploads `alcard-CI-ARM64-${run_id}-${run_attempt}` with three-day retention. Inspect both the stage result and the tested source/package identity.

CI output belongs to the run, not to a growing collection of committed checkpoint files. A distributed release must retain its own durable source SHA, toolchain/container identity, package inventory, binary/image hashes, notices and required source. Short-lived CI artifact retention is not a release archive.

## NetworkManager and Settings acceptance boundaries

The source suite retains parser, IPv4 argument and TUI rendering checks. The acceptance mode adds two separate integration boundaries; inspect their individual receipts before claiming a pass.

The persistent Hello guest uses an isolated virtual Ethernet interface and the actual installed NetworkManager service. Settings runs as the provisioned ordinary user on a controlling terminal. The harness prepares conditions and reads back state; the production TUI performs the requested mutations. Scenarios cover a newly created profile, activation, static IPv4/DHCP transitions, service unavailability, doas and root-password/su, refusal/Ctrl+C and terminal restoration, the shared system language, and reboot persistence. The normal three-mode login pass separately checks Console after removal of graphical packages.

The [private-bus runner](../../scripts/ci/settings-services.py) executes the production client/agent code against simulated NetworkManager and BlueZ peers. The cases check operation ownership, delayed replies, service/device disappearance and Bluetooth prompt/cancel lifecycles without depending on radio hardware. Their result must name the simulated participant. Passing these cases does not prove that real NetworkManager accepts a Wi-Fi password or that a physical Bluetooth device pairs.

Open/protected Wi-Fi, wrong credentials, the actual adapter's saved-profile reconnect behavior, RF conditions and physical Bluetooth interoperability remain separate acceptance work. An Ethernet DHCP result is evidence for Ethernet and the exercised Settings path. It is not Wi-Fi authentication evidence. Physical adapters and platform behavior require the intended device or a separately identified radio-capable test platform.

## Physical acceptance and release evidence

For each board test, record SKU/revision, source SHA, image/package hashes, kernel release/ABI and relevant firmware. Start with cold boot, persistent ROOT, built-in DRM/TTY and keyboard; then verify the hardware matrix, login/UI, network/audio/power behavior and recovery. The [hardware guide](hardware.md) and [boot/update guide](boot-updates.md) contain the acceptance details.

For first-card acceptance, collect `alcard-diag` from a root shell as described in [hardware](hardware.md). Use a card larger than the image, compare the BOOT partition and stable root identifiers before/after expansion, check `df -h /` and `/var/log/alcard-growroot.log`, then reboot normally and confirm persistent data and idempotent behavior. Separately test the pending-reboot path and interruption recovery on a disposable test card. Those are physical acceptance tasks; sparse-file results do not mark them passed.

A release receipt should distinguish PASS, FAIL, BLOCKED, NOT RUN and CANCELLED, identify the tested SHA and package set, and retain failures instead of editing them away. An ignored integration test is not a pass. A composite result must name the successful subsets and prove the package/source relationship; it must not change the overall result of an earlier failed run.

Resource measurements must state VM/device, RAM/vCPU configuration, settling/sample interval, PSS versus RSS, CPU denominator and instrumentation overhead. Use summed PSS for process groups, not summed RSS. Two memory endpoints are not a peak or leak test. A VM measurement does not establish Cardputer resource use or a controlled comparison between two revisions.
