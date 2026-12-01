# alcard-board-zero-v5

## English

Standard v5 board profile. It depends on the common BSP, owns /boot/alcard.cfg and conflicts with the Lite profile. The standard profile enables the IMX219 overlay with `rotation=0`. The standard v5 uses VC4 with 128 MiB CMA and supports HDMI audio alongside ES8389. Camera capture and HDMI stereo playback were exercised on a physical v5.

- [Current component guide](../../../docs/en/hardware.md).
- [Related contract](../../../docs/en/packaging.md).
- [Authoritative recipe](APKBUILD) and [current package matrix](../../../docs/en/packaging.md).
- [Current readiness and verification scope](../../../docs/en/status.md).

## Русский

Стандартный профиль v5. Зависит от общего BSP, владеет /boot/alcard.cfg и конфликтует с Lite-профилем. Стандартный профиль включает оверлей IMX219 с параметром `rotation=0`. Для VC4 зарезервировано 128 МиБ CMA. На обычной v5 проверены съёмка камерой и воспроизведение стереозвука по HDMI при доступном ES8389.

- [Действующее руководство компонента](../../../docs/ru/hardware.md).
- [Связанный контракт](../../../docs/ru/packaging.md).
- [Исходный рецепт](APKBUILD) и [текущая матрица пакетов](../../../docs/ru/packaging.md).
- [Текущая готовность и область проверок](../../../docs/ru/status.md).

Package versions come from APKBUILD; verify the actual built and installed artifacts. / Версии пакетов берутся из APKBUILD; проверяйте фактически собранные и установленные артефакты.
