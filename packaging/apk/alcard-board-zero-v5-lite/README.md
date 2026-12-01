# alcard-board-zero-v5-lite

## English

v5 Lite board profile. It owns /boot/alcard.cfg and conflicts with the standard profile. It omits active optional-sensor overlays for the declared Lite population; the shared BSP/module APK is still installed. Do not infer a different pinout or remove common modules merely from the Lite name.

- [Current component guide](../../../docs/en/hardware.md).
- [Related contract](../../../docs/en/packaging.md).
- [Authoritative recipe](APKBUILD) and [current package matrix](../../../docs/en/packaging.md).
- [Current readiness and verification scope](../../../docs/en/status.md).

## Русский

Профиль v5 Lite. Владеет /boot/alcard.cfg и конфликтует со стандартным профилем. Не включает активные overlays отсутствующих в заявленной Lite-комплектации дополнительных датчиков; общий BSP/пакет модулей всё равно устанавливается. Название Lite само по себе не означает другую распиновку или удаление общих модулей.

- [Действующее руководство компонента](../../../docs/ru/hardware.md).
- [Связанный контракт](../../../docs/ru/packaging.md).
- [Исходный рецепт](APKBUILD) и [текущая матрица пакетов](../../../docs/ru/packaging.md).
- [Текущая готовность и область проверок](../../../docs/ru/status.md).

Package versions come from APKBUILD; verify the actual built and installed artifacts. / Версии пакетов берутся из APKBUILD; проверяйте фактически собранные и установленные артефакты.
