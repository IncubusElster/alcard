# Сопоставление возможностей apk-ostree

**Язык:** Русский · [English](../en/apk-ostree.md)

> Область: текущее дерево исходников · Обновлено: 2026-12-20

Эталон — rpm-ostree v2026.3. Номера соответствуют пяти программным этапам [дорожной карты](roadmap.md). В строках команд перечислены длинные имена параметров upstream. Короткие формы относятся к той же операции. Покрытие в исходниках означает наличие соответствующей операции Alcard. Отдельные свидетельства дают [загрузочные тесты](testing.md) и [тест сборки](../../tools/fixtures/ostree-compose.sh). Открытые позиции требуют реализации, аналога для Alpine или приёмки.

CLI передаёт выбранный stateroot через D-Bus. Изменять можно только работающую систему. Для автономного управления диском с несколькими системами задайте `--sysroot` и `--stateroot`. В JSON поле `boot_default` показывает глобальный выбор BLS. Поля `default` и `rollback` относятся к выбранной системе. CLI отклоняет `--peer` и неподдерживаемые параметры репозиториев при поиске. Текст и JSON используют один запрос APK.

В `status --json` поле `live` содержит активный коммит, источник, состояние монтирования и необходимость сброса. Вложенное монтирование в /usr препятствует live-установке. После неё `cleanup --pending` оставляет отдельное дерево доступным до `apply-live --reset` или перезагрузки. При сбое live после публикации постоянное развёртывание сохраняется. При загрузке клиент создаёт недостающие обычные файлы и каталоги в /var из локальных пакетов. Удаление и откат сохраняют пользовательские данные.

Сравнение APK учитывает версию, архитектуру и контрольную сумму C:. Новые файлы фиксации compose содержат также SHA-256 изменённых архивов. Пересоздайте старые файлы из доверенных источников. Запросы установки, удаления и замены одного пакета взаимоисключающие. Сброс override отменяет удаление и замену. Разрешение перезаписи файлов действует в пределах операции. Смена серии Alpine сохраняет отключённые репозитории выключенными.

Только обновление текущего канала меняет `available.json`. Повреждённые результаты игнорируются с диагностикой. После проверок и расчёта зависимостей `--download-only` фиксирует развёртывание, ключ, дайджест и пакетный план. Для `--cache-only` нужны те же входные данные. Очистка может удалить сжатые слои, сохранив проверенную ссылку OSTree и отдельный кеш APK. При ошибке `automatic.json` автоматические действия прекращаются. Служба сохраняет последнюю корректную настройку простоя.

## Команды и параметры

Общие параметры включают `--help` `--quiet` `--stateroot` `--sysroot` `--version`. Клиент работает непосредственно на загруженном stateroot Alcard. Отдельно доступен D-Bus. Доступны тихий режим и справка по командам. Для отключённого sysroot доступны состояние, состав пакетов, параметры загрузки, история и откат. Установка подписанного выпуска выполняется через deploy-from-self. При изменениях клиент блокирует целевой sysroot и запускает APK с его развёртыванием и общим состоянием в отдельном пространстве монтирования.

| Этап | Команда upstream | Параметры с реализацией в исходниках | Открытые параметры |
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

Поиск upstream распознаёт общие параметры установки и удаления, но передаёт службе только поисковые выражения. В Alcard доступен поиск по автономным индексам. При сборке контейнера install и uninstall принимают адреса репозиториев Alpine через --enablerepo, выбор по метке, имени или адресу через --disablerepo и ветку Alpine major.minor через --releasever. Для override replace доступны --from repo=TAG и --freeze с сохранением подписанного APK по хэшу содержимого.

Псевдонимы `update`, `pkg-add`, `pkg-remove`, `remove`, `makecache`, `rpm`, `unlock`, `ex livefs`, `ex apply-live` и `ex initramfs-etc` соответствуют основным командам. `ex rebuild` читает `/etc/apk-ostree/packages.json`. `ex deploy-from-self TARGET REMOTE:BRANCH --repo EMBEDDED` устанавливает выпуск в инициализированный автономный sysroot с проверкой доверенного ключа и подписанной привязки к ветке. В роли внутренних механизмов upstream `start-daemon`, `scriptlet-intercept`, `shlib-backend` и `testutils` Alcard использует OpenRC, скрипты пакетов APK и тесты исходников.

В образах Cardputer Atomic обёртка APK находится в обычном PATH пользователя и администратора. В загруженной системе она отклоняет `apk add`, `del`, `upgrade`, `fix` и `convdb`. Для подготовки изменений используйте `apk-ostree install`, `uninstall` или `upgrade`. Запросы пакетов и обновление индексов выполняет штатный APK. Явно выбранный отдельный корень пакетов и обычные контейнеры Alpine сохраняют штатное поведение APK. Для разрешения зависимостей используется `/sbin/apk`. Параметр deploy `--ex-cliwrap=false` отключает обёртку в следующем развёртывании, а `--ex-cliwrap=true` включает её. При смене ветки `--skip-purge` сохраняет ссылку на предыдущий источник после удаления использовавших его развёртываний. При явной финализации передайте контрольную сумму подготовленного развёртывания, чтобы обнаружить его замену. В Alcard вызов `finalize-deployment` без аргументов завершает заблокированную подготовку без передачи контрольной суммы. Для запроса перезагрузки добавьте `--reboot`.

На старых Atomic-картах v5 команда `apk-ostree rebase alcard-shell --preview` показывает подписанную цель Shell на выбранном remote. Переход и восстановление описаны в [руководстве по установке](installation.md).

В начале статуса указаны состояние транзакции и список развёртываний. Точка отмечает загруженное дерево. Подписанный источник помечается после проверки подписи базового коммита и привязки к ветке ключом выпуска. `Digest` — SHA-256 развёрнутого коммита OSTree. При наличии локальных изменений `BaseCommit` показывает отдельную базу. Для каждого пункта видны номер в меню, версия и признак закрепления.

`apk-ostree status` выводит `LayeredPackages` у каждого развёртывания. В списке — явно запрошенные пакеты, которые отличаются от подписанной базы, включая локальные APK по имени. В `InactiveRequests` видны сохранённые запросы, уже удовлетворённые базой. В JSON и D-Bus для каждого развёртывания доступны `packages`, `requested-packages` и `inactive-requests`. Команда `apk-ostree db diff BASE DEPLOYMENT` показывает также зависимости.

Для `boot-config [INDEX] --json` и `kargs --deploy-index=INDEX` используйте текущий индекс libostree. Без индекса выбирается опубликованное развёртывание по умолчанию. Метка `FAT recovery` указывает на закреплённую копию Cardputer с учётом serial. Команда `status --verbose` показывает локальные запросы APK, удаления, замены и результат проверки подписи базы.

## Выпуски в registry

На управляемом канале OCI команда `system-update --releases` выводит JSON с версией, коммитом OSTree и дайджестом SHA-256 текущего и доступных предыдущих образов. История хранится в подписанном манифесте. Старые предки без дайджеста registry служат только для проверки преемственности. Локальная команда `history` по-прежнему перечисляет загрузки. Обе команды проверки сверяют подпись Cosign, устройство, архитектуру, ветку, версию и преемственность без скачивания слоёв ОС и обращения к серверу OSTree. Клиент также проверяет запросы локальных пакетов на установленной базе. При изменении базы OCI доступны только метаданные. Перед `db diff available` выполните `upgrade --preview` для расчёта плана на новой базе. При установке клиент заново разрешает тег, копирует образ по проверенному дайджесту, сверяет встроенную подпись Ed25519, привязку к ветке, идентификаторы и родителя импортированного коммита. Локальные запросы APK применяются до публикации загрузочной записи. Для пересборки могут потребоваться настроенные репозитории APK. Для установки без сети нужны загруженная база, неизменные ключи и кеш исходных пакетов.

```sh
apk-ostree system-update --releases
apk-ostree system-update --check
apk-ostree upgrade --download-only
apk-ostree upgrade --cache-only
```

На стандартной v5 команда `apk-ostree rebase alcard-rc:releases/v5/channels/dev/alcard-shell` закрепляет транспорт OSTree с Ed25519. Команда `apk-ostree system-update --channel=dev` выбирает настроенный registry. Для Lite подставьте ветку своей платы. При отказе registry автоматического переключения нет. Явная команда `deploy VERSION` позволяет выбрать более ранний подписанный выпуск. Для отката достаточно сохранённой локальной копии.

Для локального источника OSTree (`file://`) клиент проверяет контрольные суммы объектов при импорте и подписи коммитов. Замените повреждённый носитель и повторите транзакцию. Для локального источника события прогресса требуют поддержки `verified-pull-progress`. Со старым помощником клиент вызывает `ostree pull --untrusted` без счётчиков объектов.

В канале OSTree при наличии пользовательского слоя `upgrade --check` обновляет индексы APK и записывает доступные изменения, даже если коммит подписанной базы остался прежним. Команда `upgrade --preview` показывает изменения версий пакетов, включая зависимости. Обе операции записывают метаданные и кэш индексов. Флаг `--download-only` также помещает в кэш файлы пакетов. Сборка развёртывания и запись меню происходят при применении. После успешной загрузки `upgrade --cache-only` применяет обновление без сети при тех же репозиториях и запросах. Во время транзакции службы `status --json` показывает команду, этап и число переданных байтов, если транспорт передаёт этот счётчик.

На загруженном развёртывании Atomic клиент apk-ostree r9 передаёт административные команды службе по системной шине. Служба получает UID отправителя и при каждом запросе проверяет точное правило Hello для пользователя в принадлежащем root файле `/etc/doas.d/alcard.conf`. Пользователь с административным доступом в Hello может напрямую выполнить `apk-ostree install ПАКЕТ`, `apk-ostree rebase alcard-shell` или `apk-ostree rollback`. Удаление правила Hello отзывает этот доступ. Остальным пользователям доступны запросы, например `status`. Для автономного sysroot и команд сборщика действуют отдельные требования. Заводской клиент rc2 (r8) для изменений ещё требует `doas`.

## Системная шина

В API Alcard используются JSON и массивы аргументов. Таблица указывает группы операций для методов, свойств и сигналов upstream. Changed и Finished передают состояние и завершение транзакции. ProgressFor возвращает инициатора и вывод процесса. При загрузке OSTree доступны количество объектов, части дельты, объём и скорость передачи. Событие проверки подписи содержит коммит.

| Группа операций Alcard | Элементы API upstream |
| --- | --- |
| `Status / status --json` | `Booted` `BootedDeployment` `CachedUpdate` `DefaultDeployment` `Deployments` `GetOS` `HasCachedUpdateRpmDiff` `Name` `Path` `RollbackDeployment` |
| `Query / db / repos / search` | `GetCachedDeployRpmDiff` `GetCachedRebaseRpmDiff` `GetCachedUpdateRpmDiff` `GetDeploymentsRpmDiff` `GetPackages` `ListRepos` `Search` `WhatProvides` |
| `Start / deploy / upgrade / rebase / rollback / cleanup / finalize-deployment` | `Cleanup` `ClearRollbackTarget` `Deploy` `DownloadDeployRpmDiff` `DownloadRebaseRpmDiff` `DownloadUpdateRpmDiff` `FinalizeDeployment` `Rebase` `Rollback` `UpdateDeployment` `Upgrade` |
| `Start / install / override / kargs / initramfs / apply-live` | `InitramfsEtc` `KernelArgs` `LiveFs` `PkgChange` `SetInitramfsState` |
| `Start / automatic / reload / repos / refresh-md` | `AutomaticUpdatePolicy` `AutomaticUpdateTrigger` `ModifyYumRepo` `RefreshMd` `Reload` `ReloadConfig` |
| `RegisterClient / UnregisterClient / DownloadPackages / Moo / boot-config` | `DownloadPackages` `GetDeploymentBootConfig` `Moo` `RegisterClient` `UnregisterClient` |
| `Start / Progress / Cancel` | `ActiveTransaction` `ActiveTransactionPath` `Cancel` `DownloadProgress` `Finished` `InitiatingClientDescription` `Message` `PercentProgress` `ProgressEnd` `SignatureProgress` `Start` `TaskBegin` `TaskEnd` `Title` |
| Открыто | — |

## Конфигурация и интеграция с дистрибутивом

В `/etc/apk-ostree/automatic.json` поля `policy` и `lock_layering` соответствуют `AutomaticUpdatePolicy` и `LockLayering`. OpenRC активирует сервис системной шины. `idle_exit_seconds` задаёт время выхода при отсутствии активной транзакции и зарегистрированных клиентов. С `recommends: false` решатель APK пропускает новые пакеты install_if, если все обязательные зависимости разрешаются без них. Параметр `countme_url` включает еженедельную отправку возрастной группы установки на заданный адрес HTTPS. Учёт по умолчанию выключен. Чтобы использовать оболочку APK, поместите `/usr/libexec/apk-ostree/wrappers` в начало PATH.

В treefile формата JSON или YAML указывают базу, целевую ветку и файл репозиториев APK. Для подписанной базы OCI также нужен доверенный открытый ключ. Списки пакетов можно подключать из поддерживаемого подмножества Kickstart.

| Входные данные и поведение | Параметры treefile |
| --- | --- |
| Включения, переменные и архитектура | `arch-include` `basearch` `conditional-include` `edition` `include` `ref` `releasever` `variables` |
| Подписанная база, выбор коммита, подключение к обновлениям и отображение источника | `base-refspec` `container-image-reference` `custom` `override-commit` `unconfigured-state` |
| Разрешение зависимостей APK, метки репозиториев, фиксация версий и локальные замены | `bootstrap-packages` `exclude-packages` `lockfile-repos` `override-remove` `override-replace` `override-replace-local` `packages` `packages-local` `packages-local-fileoverride` `platform-module` `recommends` `repo-packages` `repos` `repovars` |
| Файлы по владельцу-пакету, копирование, скрипты и файловые системы | `add-files` `documentation` `ignore-devices` `install-langs` `opt-usrlocal` `ostree-layers` `ostree-override-layers` `postprocess` `postprocess-script` `remove-files` `remove-from-packages` `tmp-is-dir` |
| Идентификаторы учётных записей Alpine, уровни OpenRC, sysusers и оболочка APK | `check-groups` `check-passwd` `cliwrap` `cliwrap-binaries` `default-target` `etc-group-members` `ignore-removed-groups` `ignore-removed-users` `machineid-compat` `preserve-passwd` `sysusers` `units` |
| Размещение ядра, mkinitfs и отслеживаемая конфигурация | `boot-location` `container` `initramfs` `initramfs-args` `no-initramfs` |
| Идентификатор выпуска, подписи, база пакетов, метки и данные об уязвимостях | `add-commit-metadata` `advisories-metadata` `automatic-version-prefix` `automatic-version-suffix` `gpg-key` `ima` `metadata` `mutate-os-release` `readonly-executables` `repo-metadata` `rpmdb` `rpmdb-normalize` `selinux` `selinux-label-version` |
| Конфигурация образа OCI и метки выпуска | `container-cmd` `rojig` |

Для автоматической нумерации используйте версию Alpine и префикс вида 3.25.0-rc или 3.25.0-r. Роли меню U-Boot независимы от версии. Для YAML в сборщике нужен yq-go. Файл репозиториев задаёт подписанные индексы APK. В полях repo-packages и lockfile-repos указывают метки APK. Параметр platform-module проверяет ветку Alpine, а rpmdb выбирает исполняемый файл APK для проверки базы.

Alpine хранит членство в группах в заводском /etc/group. При установке APK выполняются штатные скрипты создания учётных записей. Для принудительного sysusers нужен соответствующий пакет внутри дерева, а для разметки SELinux — политика целевой системы. IMA сохраняет имеющиеся во входных файлах подписи. Необязательный advisories-file содержит обе базы Alpine secdb для выбранной ветки. Режимы inline и detached требуют доступных баз. Для вывода сообщений коммитов через db diff --changelogs установите git и поместите локальный Git-репозиторий aports в /var/lib/apk-ostree/aports.

Источники для сопоставления — [руководство по командам](https://github.com/coreos/rpm-ostree/blob/v2026.3/man/rpm-ostree.xml), [контракт демона](https://github.com/coreos/rpm-ostree/blob/v2026.3/src/daemon/org.projectatomic.rpmostree1.xml) и [схема treefile](https://github.com/coreos/rpm-ostree/blob/v2026.3/rust/src/treefile.rs).

В полных OCI-образах Standard и Lite между служебными слоями OSTree находятся девять групп содержимого: base, kernel, firmware, libraries, programs, share, initramfs, atomic-tools и release-state. В последнюю входят база APK и версия ОС. Объект, доступный по нескольким путям, хранится один раз. Первую сборку с новой раскладкой экспортируют без предыдущего манифеста, затем передают манифест предшествующего кандидата для сохранения распределения. При одинаковых входных данных оба профиля Cardputer собирают заводской initramfs с сортировкой путей, фиксированными метками времени и независимыми от файловой системы метаданными CPIO.

Параметр сборки bootc проверяет размещение ядра, initramfs и модулей Alcard и записывает метку загрузочного образа Alcard. Загрузку выполняют U-Boot и OpenRC. При лимите менее четырёх слоёв используемая версия экспортёра создаёт один слой. Расширения для разработки скачивают подписанные APK без установки. Параметр match-base-evr выбирает версию указанного базового пакета. Для обычного системного расширения решатель проверяет, что все установленные пакеты сохраняют свои версии. Перед подписью команда publish сверяет метаданные коммита, /usr/lib/os-release и версию базовой Alpine.

## Программная приёмка

Стенды проверяют реализацию Alcard через команды клиента и установленные службы.

| Этап | Стенд | Что проверяет |
| --- | --- | --- |
| 1 | [Подписанный канал](../../tools/fixtures/ostree-transactions.sh) и [последовательность загрузок](../../tools/fixtures/ostree-layers.sh) | Отказ при неподписанном выпуске и записи без привилегий. Предпросмотр, скачивание, выбор версии из кэша, смена ветки, отмена, повтор операции, финализация и откат к записанной контрольной сумме. |
| 2 | [Установка APK](../../tools/fixtures/ostree-layers.sh) и [операции с пакетами в гостевой системе](../../tools/fixtures/ostree-automation.sh) | Разрешение jq и oniguruma, установка локального подписанного pv, смена базы, сброс запросов, отказ при конфликте и повторная установка запрошенного пакета после его исключения из базы. |
| 3 | [OpenRC и D-Bus](../../tools/fixtures/ostree-automation.sh) | Запросы состояния и базы APK, проверка уведомлений об уязвимостях, блокировка и отмена транзакций, счётчики передачи, получение дескрипторов проверенных APK и запуск обновлений по расписанию. |
| 4 | [KVM с двумя ядрами](../../tools/test-apk-ostree-kvm.py) | Выбор пункта загрузки, записанного гостевой ОС. Проверка ABI, аргументов ядра, пересобранного initramfs и отслеживаемой конфигурации. Применение и сброс изменений на работающей системе, временная запись в /usr и постоянный hotfix с чистым запасным развёртыванием. |
| 5 | [Сборщик](../../tools/fixtures/ostree-compose.sh) и [обновление через реестр](../../tools/fixtures/ostree-automation.sh) | Сборка из объявления пакетов, отказ при смене UID, проверка фиксации версий, публикация подписанной ветки, импорт обоих форматов OCI и образа с добавленным APK. Смена источника на локальный HTTPS-реестр, обновление из кэша и откат. |

Стенды используют одноразовые ключи подписи. На подключённой стандартной v5 клиент r11 обновил подписанную базу Shell с rc5 до rc6 через публичный канал и сохранил запрошенный слой fastfetch. Приёмка свежей карты и восстановления описана в [дорожной карте](roadmap.md).

## Подготовка, восстановление и API состояния

`system-update --stage` готовит развёртывание для завершения при выключении. Для обязательного ручного подтверждения используйте `system-update --lock-finalization`. Прочитайте `prepared.commit` в `status --json` перед вызовом `finalize-deployment CHECKSUM --allow-unlocked` или `cancel CHECKSUM`. Последняя команда не отменит другую активную операцию. Upgrade, deploy, rebase и автоматическое завершение используют общую транзакцию подготовки платформы и публикации BLS. Совпадающий загрузочный комплект сохраняется без перезаписи. Проверка native получает подписанные файлы устройства, ОС и архитектуры. Проверка OCI сверяет метаданные registry без системных слоёв. Установка проверяет встроенное подписанное дерево и итоговую идентичность APK.

При `recovery_required` сохраните `recovery_diagnostics`, идентификаторы развёртываний, ссылки подготовки и файлы в `/var/lib/apk-ostree`. Сохраните все развёртывания до сверки загрузочного порядка и пробного запуска firmware. При ошибке восстановления команда `rollback` без параметров позволяет выбрать резерв. Перед перезагрузкой проверьте пробный запуск платформы. Избегайте автоматической перезагрузки и очистки в аварийном режиме. Не удаляйте повреждённый журнал для снятия предупреждения.

Прежний формат JSON команд `db list` и `db diff` доступен с `--json`. Для `schema_version=2` и структурированных записей в `packages` используйте `--json-v2`. Запись разделяет `version`, `architecture`, `checksum` и `repository` (null при отсутствии сведений об источнике в установленной базе). Status сохраняет прежние поля и добавляет `package_schema_version`, `available.package_details` и `available.layer_error`. При ошибке репозитория виден результат проверки подписанной базы. Перед повторной композицией обновите индексы APK. Настройки показывают подготовленную версию, запрашивают подтверждение выбора выпуска из истории и позволяют сменить транспорт внутри канала. Перед скачиванием выпуска из истории требуется сетевая проверка подписи.

Проверенная загрузка привязана к предыдущему развёртыванию, политике доверия, конфигурации репозиториев, выбранным пакетам и загруженным артефактам. До активации храните квитанцию вместе с кэшем пакетов. `cleanup --base` убирает устаревшие квитанции и временные сжатые данные. Перед созданием жёсткой ссылки проверяется дайджест повторно используемого объекта. Оценка места учитывает резерв и предполагаемый объём распаковки. Сильно сжатый образ или большой установочный скрипт всё ещё могут исчерпать место. У вспомогательных процессов registry есть тайм-ауты. До публикации отмена останавливает группу процессов. Критическая фаза публикации должна завершиться или пройти восстановление.
