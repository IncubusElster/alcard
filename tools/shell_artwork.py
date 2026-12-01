"""PNG paths shared by the Shell APK builder and installed-package verifier."""

APP_ICONS = (
    "terminal", "files", "settings", "web", "network", "music", "games",
    "calendar", "notes", "image", "generic", "info", "warning", "error", "notifications",
)
STATUS_ICONS = (
    "bell", "ethernet", "network-offline", "wifi-1", "wifi-2", "wifi-3", "wifi-4",
    "battery-frame", "battery-charging",
)


def icon_paths():
    for style in ("solid", "outline"):
        for size in (16, 24):
            for name in APP_ICONS:
                yield f"{style}/{size}x{size}/{name}.png"
    for name in STATUS_ICONS:
        yield f"status/{name}.png"
