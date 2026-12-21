# apk-ostree compatibility reference

**Language:** English · [Русский](../ru/apk-ostree.md)

> Scope: current source tree · Updated: 2026-12-20

The reference is rpm-ostree v2026.3. Numbers refer to the five software stages in the [roadmap](roadmap.md). Each command row lists upstream long option names. Short forms share the same operation. Source coverage means a corresponding Alcard operation exists. Independent verification comes from the [boot fixtures](testing.md) and [compose fixture](../../tools/fixtures/ostree-compose.sh). Open entries still require implementation, a distribution-specific equivalent or acceptance.

The CLI passes the selected stateroot through D-Bus. Mutations must match the running system. Use `--sysroot` with an explicit `--stateroot` for offline administration of multi-system disks. In JSON, `boot_default` is the global BLS choice while `default` and `rollback` describe the selected system. The CLI rejects `--peer` and unsupported repository switches for search. Text and JSON use the same APK query.

`status --json` reports the live commit, source, mount and reset state under `live`. A nested mount below /usr prevents live installation. After a live update, `cleanup --pending` leaves its private checkout usable until `apply-live --reset` or reboot. A live failure after publication leaves the persistent deployment available. At boot the client seeds missing regular files and directories in /var from local packages. Removal and rollback preserve user state.

APK comparisons include version, architecture and C: checksum. New compose locks also pin SHA-256 of changed archives. Regenerate legacy locks from trusted inputs. A single package cannot be requested, removed and replaced at once. Override reset clears both removal and replacement. File overwrite permission expires with the operation. Disabled repositories stay disabled when the Alpine series changes.

Only a current-channel upgrade refreshes `available.json`. Malformed cached results are ignored with a diagnostic. `--download-only` seals an offline transaction after verification and resolution. The receipt binds the selected deployment, key, digest and package plan. Use the same inputs for `--cache-only`. Cleanup can discard compressed layers while retaining the verified OSTree ref and private APK cache. A malformed `automatic.json` stops automatic actions. The daemon retains the last valid idle policy.

## Command surface

Common options include `--help` `--quiet` `--stateroot` `--sysroot` `--version`. The client runs directly on the booted Alcard stateroot. D-Bus is available separately. The CLI supports quiet output and command help. With an offline physical sysroot, status, package inventory, boot configuration, history and rollback address that disk. Offline signed provisioning is available through deploy-from-self. Offline changes lock the target and run APK against its checkout and shared state in a separate mount namespace.

| Stage | Upstream command | Options with a source implementation | Open options |
| --- | --- | --- | --- |
| 1 | `deploy` | `--bypass-driver` `--cache-only` `--disallow-downgrade` `--download-only` `--install` `--lock-finalization` `--preview` `--reboot` `--register-driver` `--skip-branch-check` `--unchanged-exit-77` `--uninstall` | — |
| 1 | `upgrade` | `--allow-downgrade` `--bypass-driver` `--cache-only` `--check` `--download-only` `--install` `--lock-finalization` `--preview` `--reboot` `--unchanged-exit-77` `--uninstall` | — |
| 1 | `rebase` | `--branch` `--bypass-driver` `--cache-only` `--custom-origin-description` `--custom-origin-url` `--disallow-downgrade` `--download-only` `--experimental` `--install` `--lock-finalization` `--reboot` `--remote` `--skip-purge` `--uninstall` | — |
| 1 | `rollback` | `--reboot` | — |
| 1 | `cancel` | — | — |
| 1 | `cleanup` | `--base` `--pending` `--repomd` `--rollback` | — |
| 1 | `finalize-deployment` | `--allow-missing-checksum` `--allow-unlocked` | — |
| 2 | `install` | `--allow-inactive` `--apply-live` `--assumeyes` `--cache-only` `--disablerepo` `--download-only` `--dry-run` `--enablerepo` `--force-replacefiles` `--idempotent` `--lock-finalization` `--reboot` `--releasever` `--unchanged-exit-77` `--uninstall` | — |
| 2 | `uninstall` | `--all` `--allow-inactive` `--assumeyes` `--disablerepo` `--dry-run` `--enablerepo` `--idempotent` `--install` `--lock-finalization` `--reboot` `--releasever` `--unchanged-exit-77` | — |
| 2 | `override remove` | `--cache-only` `--dry-run` `--install` `--lock-finalization` `--reboot` `--replace` `--uninstall` | — |
| 2 | `override replace` | `--cache-only` `--dry-run` `--install` `--lock-finalization` `--reboot` `--remove` `--uninstall` | — |
| 2 | `override reset` | `--all` `--cache-only` `--dry-run` `--install` `--lock-finalization` `--reboot` `--uninstall` | — |
| 2 | `reset` | `--initramfs` `--install` `--overlays` `--overrides` `--reboot` `--uninstall` | — |
| 3 | `db list` | `--advisories` `--repo` | — |
| 3 | `db diff` | `--advisories` `--base` `--changelogs` `--format` `--repo` | — |
| 3 | `db version` | `--repo` | — |
| 3 | `search` | `--all` `--cache-only` `--json` | `--disablerepo` `--enablerepo` `--releasever` |
| 3 | `refresh-md` | `--force` | — |
| 3 | `status` | `--advisories` `--booted` `--json` `--jsonpath` `--pending-exit-77` `--verbose` | — |
| 3 | `ex history` | `--all` `--json` `--limit` `--verbose` | — |
| 3 | `reload` | — | — |
| 4 | `kargs` | `--append` `--append-if-missing` `--delete` `--delete-if-present` `--deploy-index` `--editor` `--import-proc-cmdline` `--lock-finalization` `--reboot` `--replace` `--unchanged-exit-77` | — |
| 4 | `initramfs` | `--arg` `--disable` `--enable` `--lock-finalization` `--reboot` | — |
| 4 | `initramfs-etc` | `--force-sync` `--lock-finalization` `--reboot` `--track` `--unchanged-exit-77` `--untrack` `--untrack-all` | — |
| 4 | `apply-live` | `--allow-replacement` `--reset` `--target` | — |
| 4 | `usroverlay` | `--hotfix` `--transient` `--verbose` | — |
| 5 | `compose install` | `--cache-only` `--cachedir` `--disable-selinux` `--download-only` `--download-only-rpms` `--dry-run` `--ex-lockfile` `--ex-lockfile-strict` `--ex-write-lockfile-to` `--force-nocache` `--layer-repo` `--postprocess` `--previous-commit` `--previous-inputhash` `--previous-version` `--print-only` `--proxy` `--repo` `--source-root` `--touch-if-changed` `--unified-core` `--workdir` | — |
| 5 | `compose postprocess` | `--unified-core` | — |
| 5 | `compose tree` | `--add-metadata-from-json` `--add-metadata-string` `--cache-only` `--cachedir` `--disable-selinux` `--download-only` `--download-only-rpms` `--dry-run` `--ex-lockfile` `--ex-lockfile-strict` `--ex-write-lockfile-to` `--force-nocache` `--layer-repo` `--no-parent` `--parent` `--postprocess` `--previous-commit` `--previous-inputhash` `--previous-version` `--print-only` `--proxy` `--repo` `--source-root` `--touch-if-changed` `--unified-core` `--workdir` `--write-commitid-to` `--write-composejson-to` | — |
| 5 | `compose commit` | `--add-metadata-from-json` `--add-metadata-string` `--layer-repo` `--no-parent` `--parent` `--repo` `--unified-core` `--write-commitid-to` `--write-composejson-to` | — |
| 5 | `compose extensions` | `--base-rev` `--cachedir` `--layer-repo` `--output-dir` `--repo` `--rootfs` `--touch-if-changed` `--unified-core` | — |
| 5 | `compose image` | `--authfile` `--cachedir` `--copy-retry-times` `--force-nocache` `--format` `--image-config` `--initialize` `--initialize-mode` `--label` `--layer-repo` `--lockfile` `--lockfile-strict` `--max-layers` `--offline` `--source-root` `--touch-if-changed` `--write-lockfile-to` | — |
| 5 | `compose rootfs` | `--cachedir` `--lockfile` `--source-root` `--source-root-rw` | — |
| 5 | `compose container-encapsulate` | `--arch` `--cmd` `--compare-with-build` `--copymeta` `--copymeta-opt` `--format-version` `--image-config` `--label` `--max-layers` `--previous-build-manifest` `--repo` `--write-contentmeta-json` | — |
| 5 | `compose build-chunked-oci` | `--bootc` `--format-version` `--from` `--label` `--max-layers` `--output` `--previous-build` `--reference` `--rootfs` `--sign-commit` | — |
| 5 | `ex rebuild` | — | — |
| 5 | `ex deploy-from-self` | `--reboot` | — |

Upstream search parses shared install/uninstall flags but only forwards package search terms. The Alcard search supports offline index queries. For image builds, install and uninstall accept Alpine repository URLs with --enablerepo, repository selection by tag, component or URL with --disablerepo, and an Alpine major.minor --releasever. Override replace accepts --from repo=TAG and --freeze to retain the signed APK by content digest.

The aliases `update`, `pkg-add`, `pkg-remove`, `remove`, `makecache`, `rpm`, `unlock`, `ex livefs`, `ex apply-live` and `ex initramfs-etc` map to their primary command. `ex rebuild` reads `/etc/apk-ostree/packages.json`. `ex deploy-from-self TARGET REMOTE:BRANCH --repo EMBEDDED` provisions an initialized offline target after checking its trusted key and the signed branch binding. Alcard uses OpenRC, APK package scripts and native source tests for upstream internal `start-daemon`, `scriptlet-intercept`, `shlib-backend` and `testutils`.

Cardputer Atomic images put an APK wrapper on the normal user and administrator PATH. On the booted system it refuses `apk add`, `del`, `upgrade`, `fix` and `convdb`. Use `apk-ostree install`, `uninstall` or `upgrade` to prepare system changes. Package queries and repository index refreshes use native APK. An explicit separate package root and ordinary Alpine containers retain native APK behaviour. The solver invokes `/sbin/apk` directly. The deploy option `--ex-cliwrap=false` disables the wrapper in the next deployment and `--ex-cliwrap=true` enables it. During rebase, `--skip-purge` retains the previous source reference after its deployments retire. For explicit finalization, provide the prepared deployment checksum to detect replacement. A bare `finalize-deployment` is Alcard shorthand for a locked preparation with no caller-supplied checksum. Add `--reboot` to request a reboot.

Use `apk-ostree rebase alcard-shell --preview` on older v5 Atomic cards to inspect the signed Shell target on the selected remote. See [installation](installation.md) for migration and recovery.

Status starts with the transaction state and the deployment list. The dot marks the booted checkout. The signed origin label means the client verified the base commit and its branch binding with the release key. `Digest` is the deployed OSTree commit SHA-256. `BaseCommit` identifies a distinct signed base when the checkout contains local changes. The menu role, version and pin are reported per entry.

`apk-ostree status` shows `LayeredPackages` under each deployment. It lists directly requested packages that differ from the signed base, including local APKs by name. `InactiveRequests` lists retained requests already satisfied by the base. The JSON and D-Bus deployment objects expose `packages`, `requested-packages` and `inactive-requests`. Use `apk-ostree db diff BASE DEPLOYMENT` to include dependencies.

Use `boot-config [INDEX] --json` and `kargs --deploy-index=INDEX` with the current libostree index. Omitting the index selects the published default. The `FAT recovery` marker follows the pinned Cardputer checkout including its serial. `status --verbose` shows local APK requests, removals, replacements and embedded base signature status.

## Registry releases

On a managed OCI channel, `system-update --releases` prints JSON with version, OSTree commit and SHA-256 digest for the head and available older images. The signed manifest provides the history. Legacy ancestors without a registry digest establish continuity only. Local `history` still lists boots. Both check commands verify the Cosign signature, target, architecture, branch, version and fast-forward history without fetching OS layers or contacting the OSTree remote. Checks also resolve local package requests against the installed base. A changed OCI base gives a metadata-only result. Use `upgrade --preview` to resolve against the new inventory before `db diff available`. Installation resolves the tag again, copies by the verified digest, verifies the embedded Ed25519 signature and branch binding, and checks the imported identity and parent. Local APK requests are reapplied before the boot entry is published. Recomposition may need configured APK repositories. Offline apply requires the downloaded base, unchanged keys and cached package inputs.

```sh
apk-ostree system-update --releases
apk-ostree system-update --check
apk-ostree upgrade --download-only
apk-ostree upgrade --cache-only
```

On standard v5 use `apk-ostree rebase alcard-rc:releases/v5/channels/dev/alcard-shell` to persist the native Ed25519 transport. Use `apk-ostree system-update --channel=dev` to select the configured registry. Substitute the board branch for Lite. A registry failure never triggers fallback. A deliberate `deploy VERSION` can select an older signed release. Rollback only needs the retained local checkout.

For a local OSTree remote (`file://`), the client checks object digests during import as well as verifying signed commits. Replace damaged media and retry the transaction. For local transfers, progress events require a helper advertising `verified-pull-progress`. With an older helper the client uses `ostree pull --untrusted` and omits object counters.

On a native OSTree channel with layered requests, `upgrade --check` refreshes the APK indexes and records available changes even if the signed base commit stays the same. `upgrade --preview` shows the package version changes, including dependencies. These operations write metadata and cache indexes. `--download-only` also fills the cache with package payloads. Composition and boot menu updates happen on apply. After a successful download, use `upgrade --cache-only` with the same repositories and requests to apply offline. During a daemon transaction, `status --json` reports its command, phase and transferred bytes when the transport supplies them.

On a running Atomic deployment, apk-ostree r9 submits administrative CLI transactions to the system bus. The daemon resolves the sender UID and checks the exact root-owned Hello account grant in `/etc/doas.d/alcard.conf` on each request. A user selected for administrative access in Hello can run `apk-ostree install PACKAGE`, `apk-ostree rebase alcard-shell` or `apk-ostree rollback` directly. Removing the Hello grant revokes this access. Public queries such as `status` are available to other users. Offline sysroots and builder operations have separate privilege requirements. The rc2 factory client (r8) still uses `doas` for mutations.

## System bus

The Alcard API uses JSON and argument arrays. The table identifies the operation family for each upstream method, property and signal. Changed and Finished signal transaction snapshots and completion. ProgressFor includes the initiating client and captured output. Native pulls report object counts, delta parts, transferred bytes and rates. Signature events identify the verified commit.

| Alcard operation family | Members of the upstream API |
| --- | --- |
| `Status / status --json` | `Booted` `BootedDeployment` `CachedUpdate` `DefaultDeployment` `Deployments` `GetOS` `HasCachedUpdateRpmDiff` `Name` `Path` `RollbackDeployment` |
| `Query / db / repos / search` | `GetCachedDeployRpmDiff` `GetCachedRebaseRpmDiff` `GetCachedUpdateRpmDiff` `GetDeploymentsRpmDiff` `GetPackages` `ListRepos` `Search` `WhatProvides` |
| `Start / deploy / upgrade / rebase / rollback / cleanup / finalize-deployment` | `Cleanup` `ClearRollbackTarget` `Deploy` `DownloadDeployRpmDiff` `DownloadRebaseRpmDiff` `DownloadUpdateRpmDiff` `FinalizeDeployment` `Rebase` `Rollback` `UpdateDeployment` `Upgrade` |
| `Start / install / override / kargs / initramfs / apply-live` | `InitramfsEtc` `KernelArgs` `LiveFs` `PkgChange` `SetInitramfsState` |
| `Start / automatic / reload / repos / refresh-md` | `AutomaticUpdatePolicy` `AutomaticUpdateTrigger` `ModifyYumRepo` `RefreshMd` `Reload` `ReloadConfig` |
| `RegisterClient / UnregisterClient / DownloadPackages / Moo / boot-config` | `DownloadPackages` `GetDeploymentBootConfig` `Moo` `RegisterClient` `UnregisterClient` |
| `Start / Progress / Cancel` | `ActiveTransaction` `ActiveTransactionPath` `Cancel` `DownloadProgress` `Finished` `InitiatingClientDescription` `Message` `PercentProgress` `ProgressEnd` `SignatureProgress` `Start` `TaskBegin` `TaskEnd` `Title` |
| Open | — |

## Configuration and distribution integrations

In `/etc/apk-ostree/automatic.json`, `policy` and `lock_layering` provide the equivalents of `AutomaticUpdatePolicy` and `LockLayering`. OpenRC activates the system bus service. `idle_exit_seconds` controls idle exit with no active transaction or registered client. With `recommends: false` the APK solver omits newly selected install_if packages when all mandatory dependencies can still be satisfied. `countme_url` enables weekly age-bucket reporting to a configured HTTPS endpoint. Counting defaults to disabled. To opt into the shell wrapper, put `/usr/libexec/apk-ostree/wrappers` first in PATH.

A JSON or YAML treefile names its base, destination branch and APK repositories file. A signed OCI base additionally needs its trusted public key. Package lists may be included from the supported Kickstart subset.

| Inputs and behavior | Treefile controls |
| --- | --- |
| Includes, variables and target architecture | `arch-include` `basearch` `conditional-include` `edition` `include` `ref` `releasever` `variables` |
| Signed base, commit selection, update enrollment and origin display | `base-refspec` `container-image-reference` `custom` `override-commit` `unconfigured-state` |
| APK resolution, tagged repositories, locks and local replacements | `bootstrap-packages` `exclude-packages` `lockfile-repos` `override-remove` `override-replace` `override-replace-local` `packages` `packages-local` `packages-local-fileoverride` `platform-module` `recommends` `repo-packages` `repos` `repovars` |
| Package-owned paths, copies, scripts and filesystem layout | `add-files` `documentation` `ignore-devices` `install-langs` `opt-usrlocal` `ostree-layers` `ostree-override-layers` `postprocess` `postprocess-script` `remove-files` `remove-from-packages` `tmp-is-dir` |
| Alpine account IDs, OpenRC runlevels, sysusers and the APK shell wrapper | `check-groups` `check-passwd` `cliwrap` `cliwrap-binaries` `default-target` `etc-group-members` `ignore-removed-groups` `ignore-removed-users` `machineid-compat` `preserve-passwd` `sysusers` `units` |
| Kernel layouts, mkinitfs and tracked configuration | `boot-location` `container` `initramfs` `initramfs-args` `no-initramfs` |
| Release identity, signatures, package database, labels and advisories | `add-commit-metadata` `advisories-metadata` `automatic-version-prefix` `automatic-version-suffix` `gpg-key` `ima` `metadata` `mutate-os-release` `readonly-executables` `repo-metadata` `rpmdb` `rpmdb-normalize` `selinux` `selinux-label-version` |
| OCI image configuration and release labels | `container-cmd` `rojig` |

For automatic Alcard releases, use the Alpine version and a prefix such as 3.25.0-rc or 3.25.0-r. U-Boot roles are independent. YAML requires yq-go in the builder. The repositories file identifies signed APK indices. The repo-packages and lockfile-repos fields select APK tags. The platform-module field checks the target Alpine branch. The rpmdb field selects which APK tool verifies the database.

Alpine stores group membership in its vendor /etc/group. APK runs native account scripts. Forced sysusers needs a provider in the composed tree. SELinux labeling needs a target policy. IMA preserves signatures present in the inputs. The optional advisories-file contains both branch-specific Alpine secdb feeds. Selecting inline or detached advisories requires readable feeds. With git installed, put a local aports checkout at /var/lib/apk-ostree/aports to include commit messages in db diff --changelogs.

References are the [command manual](https://github.com/coreos/rpm-ostree/blob/v2026.3/man/rpm-ostree.xml), [daemon contract](https://github.com/coreos/rpm-ostree/blob/v2026.3/src/daemon/org.projectatomic.rpmostree1.xml) and [treefile schema](https://github.com/coreos/rpm-ostree/blob/v2026.3/rust/src/treefile.rs).

Full Standard and Lite chunked images use nine content groups between the OSTree metadata layers: base, kernel, firmware, libraries, programs, share, initramfs, atomic-tools and release-state. The last group includes the APK database and OS version. Shared objects are stored once. Start a new layout without a previous manifest, then pass the preceding candidate's manifest to preserve layer assignments. For identical inputs both Cardputer profiles generate the factory initramfs with sorted paths, fixed timestamps and filesystem-independent CPIO metadata.

The bootc build option validates the Alcard kernel, initramfs and module layout and emits the Alcard bootable-image label. The boot consumer is U-Boot and OpenRC. With a limit below four layers the pinned native exporter produces one layer. Development extensions fetch signed APKs without installing them. A match-base-evr pin selects the version of the named base package. A normal OS extension must resolve against the base without replacing any installed package. The publish operation verifies that commit metadata, /usr/lib/os-release and the underlying Alpine version agree before signing.

## Software acceptance

The checks below exercise the Alcard implementation through its installed commands and services.

| Stage | Fixture | Assertions |
| --- | --- | --- |
| 1 | [Signed channel](../../tools/fixtures/ostree-transactions.sh) and [boot sequence](../../tools/fixtures/ostree-layers.sh) | Reject unsigned releases and unprivileged writes. Preview, download, select a cached version, rebase, cancel, retry, finalize and roll back to the recorded checksum. |
| 2 | [APK layering](../../tools/fixtures/ostree-layers.sh) and [guest package scenarios](../../tools/fixtures/ostree-automation.sh) | Resolve jq and oniguruma, install a signed local pv, change bases, revert requests, reject a conflict and resolve an inactive request after it leaves the base. |
| 3 | [OpenRC and D-Bus](../../tools/fixtures/ostree-automation.sh) | Query status and the APK database, compare advisories, exercise exclusive and cancelled transactions, observe transfer counters, obtain verified APK descriptors and run scheduled updates. |
| 4 | [Two-kernel KVM guest](../../tools/test-apk-ostree-kvm.py) | Select the guest-written boot entry. Compare the running ABI, boot arguments, regenerated initramfs and tracked configuration. Exercise live apply/reset, temporary overlays and a persistent hotfix with a clean reserve. |
| 5 | [Builder](../../tools/fixtures/ostree-compose.sh) and [registry consumer](../../tools/fixtures/ostree-automation.sh) | Compose from declared packages, reject a changed account ID, verify a lock, publish a signed branch, import both OCI layouts and an image with an added APK. Rebase via a local HTTPS registry, upgrade from cache and roll back. |

The fixtures use disposable signing keys. On an enrolled standard v5, the r11 client upgraded the signed Shell base from rc5 to rc6 through the public channel and retained the requested fastfetch layer. Fresh-card and recovery acceptance are tracked in the [roadmap](roadmap.md).

## Staging, recovery and the status API

`system-update --stage` prepares a deployment for shutdown. Use `system-update --lock-finalization` to require an explicit decision. Read `prepared.commit` in `status --json` before running `finalize-deployment CHECKSUM --allow-unlocked` or `cancel CHECKSUM`. The latter never cancels a different worker. Upgrade, deploy, rebase and automatic finalization share the platform preparation and BLS publication transaction. A matching boot bundle needs no rewrite. A native check fetches signed target, OS and architecture files. An OCI check verifies registry metadata without system layers. Installation checks the embedded signed tree and the final installed APK identities.

If `recovery_required` is true, save `recovery_diagnostics`, deployment identities, prepared refs and the files in `/var/lib/apk-ostree`. Keep every deployment until the boot order and firmware trial are reconciled. Plain `rollback` can select a reserve when recovery fails. Check the platform trial before rebooting. Automatic reboot and destructive cleanup are inappropriate during emergency recovery. Never discard a damaged journal just to clear the warning.

The original `db list` and `db diff` JSON format remains available with `--json`. Use `--json-v2` for `schema_version=2` and structured identities under `packages`. Each entry separates `version`, `architecture`, `checksum` and `repository` (null if the installed database lacks provenance). Status keeps its existing fields and adds `package_schema_version`, `available.package_details` and `available.layer_error`. A repository error leaves the signed base result visible. Refresh APK indexes before trying to compose again. Settings shows the pending version, asks for confirmation of a selected history entry and permits switching transport within a channel. A history entry still requires online signature checks before downloading.

Verified downloads bind the previous deployment, trust policy, repository configuration, resolved package identities and cached artifacts. Keep the receipt and package cache together until activation. `cleanup --base` retires obsolete receipts and disposable compressed blobs. Reusable blobs are checked by digest before hard linking. The disk preflight includes a reserve and an expansion estimate. A highly compressible image or large install script can still exhaust space. Registry helpers have timeouts. Cancellation stops the helper group before publication. A critical boot publication must finish or undergo recovery.
