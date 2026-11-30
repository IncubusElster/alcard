# alcard-boot-zero

## English

Installs the compiled Cardputer Zero Device Tree overlays, the guarded `/usr/libexec/alcard/growroot` helper and its OpenRC service, and `/usr/sbin/alcard-diag`. The image enables ROOT expansion before normal login; it grows only partition 4/ext4 after checking the expected Alcard layout. The package does not own `/boot/alcard.cfg`; that file belongs to the selected board-profile package. Source DTS retains the pinned M5Stack origin and GPL-2.0-only notices; the separate original Alcard helpers use GPL-3.0-or-later. Building the package does not prove a physical probe, card resize or shutdown.

- [Current component guide](https://github.com/IncubusElster/alcard/blob/main/docs/en/hardware.md).
- [Related contract](https://github.com/IncubusElster/alcard/blob/main/docs/en/boot-updates.md).
- [Authoritative recipe](https://github.com/IncubusElster/alcard/blob/main/packaging/apk/alcard-boot-zero/APKBUILD) and [current package matrix](https://github.com/IncubusElster/alcard/blob/main/docs/en/packaging.md).
- [Current readiness and verification scope](https://github.com/IncubusElster/alcard/blob/main/docs/en/status.md).

## Русский

Устанавливает скомпилированные Device Tree overlays Cardputer Zero, утилиту `/usr/libexec/alcard/growroot` с проверкой допустимости операции, её службу OpenRC и `/usr/sbin/alcard-diag`. Образ включает расширение ROOT до обычного входа; увеличиваются только раздел 4/ext4 после проверки ожидаемой разметки Alcard. Пакет не владеет `/boot/alcard.cfg`: файл принадлежит выбранному board-profile пакету. Исходные DTS сохраняют зафиксированное происхождение M5Stack и GPL-2.0-only; отдельные оригинальные утилиты Alcard используют GPL-3.0-or-later. Сборка пакета не подтверждает физический probe, расширение карты или выключение.

- [Действующее руководство компонента](https://github.com/IncubusElster/alcard/blob/main/docs/ru/hardware.md).
- [Связанный контракт](https://github.com/IncubusElster/alcard/blob/main/docs/ru/boot-updates.md).
- [Исходный рецепт](https://github.com/IncubusElster/alcard/blob/main/packaging/apk/alcard-boot-zero/APKBUILD) и [текущая матрица пакетов](https://github.com/IncubusElster/alcard/blob/main/docs/ru/packaging.md).
- [Текущая готовность и область проверок](https://github.com/IncubusElster/alcard/blob/main/docs/ru/status.md).

Package versions come from APKBUILD; verify the actual built and installed artifacts. / Версии пакетов берутся из APKBUILD; проверяйте фактически собранные и установленные артефакты.
