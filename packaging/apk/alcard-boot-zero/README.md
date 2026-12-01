# alcard-boot-zero

## English

Installs the compiled Cardputer Zero Device Tree overlays, the guarded `/usr/libexec/alcard/growroot` helper and its OpenRC service, and `/usr/sbin/alcard-diag`. The package also provides the alcard-swap OpenRC service for a 4 GiB swap file on ROOT. The image enables ROOT expansion before normal login; it grows only partition 2/ext4 after checking the expected Alcard layout. The package does not own `/boot/alcard.cfg`; that file belongs to the selected board-profile package. Source DTS retains the pinned M5Stack origin and GPL-2.0-only notices; the separate original Alcard helpers use GPL-3.0-or-later. Building the package does not prove a physical probe, card resize or shutdown.

- [Current component guide](../../../docs/en/hardware.md).
- [Related contract](../../../docs/en/boot-updates.md).
- [Authoritative recipe](APKBUILD) and [current package matrix](../../../docs/en/packaging.md).
- [Current readiness and verification scope](../../../docs/en/status.md).

## Русский

Устанавливает скомпилированные Device Tree overlays Cardputer Zero, утилиту `/usr/libexec/alcard/growroot` с проверкой допустимости операции, её службу OpenRC и `/usr/sbin/alcard-diag`. В пакет входит и служба OpenRC alcard-swap для файла подкачки на 4 ГиБ в ROOT. Образ включает расширение ROOT до обычного входа; увеличиваются только раздел 2/ext4 после проверки ожидаемой разметки Alcard. Пакет не владеет `/boot/alcard.cfg`: файл принадлежит выбранному board-profile пакету. Исходные DTS сохраняют зафиксированное происхождение M5Stack и GPL-2.0-only; отдельные оригинальные утилиты Alcard используют GPL-3.0-or-later. Сборка пакета не подтверждает физический probe, расширение карты или выключение.

- [Действующее руководство компонента](../../../docs/ru/hardware.md).
- [Связанный контракт](../../../docs/ru/boot-updates.md).
- [Исходный рецепт](APKBUILD) и [текущая матрица пакетов](../../../docs/ru/packaging.md).
- [Текущая готовность и область проверок](../../../docs/ru/status.md).

Package versions come from APKBUILD; verify the actual built and installed artifacts. / Версии пакетов берутся из APKBUILD; проверяйте фактически собранные и установленные артефакты.
