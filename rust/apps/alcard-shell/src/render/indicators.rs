//! Status-bar battery, connectivity and unread-notification indicators.

use super::{
    chrome, font, line, rect, BatteryPreferences, BatteryState, ChargeState, LinkState,
    NetworkStatus, Pixmap, Screen, Shell, Theme, WIDTH,
};
use crate::{i18n::ShellLabels, icon_cache::status_mask};

pub(super) fn battery_icon(
    canvas: &mut Pixmap,
    state: BatteryState,
    t: &Theme,
    preferences: BatteryPreferences,
) {
    const X: i32 = 244;
    let charging = matches!(
        state,
        BatteryState::Present {
            charge: ChargeState::Charging | ChargeState::Full,
            ..
        }
    );
    let percent = match state {
        BatteryState::Present { percent, .. } => percent,
        _ => None,
    };
    let critical = !charging && percent.is_some_and(|value| value <= preferences.critical_percent);
    let low = !charging && percent.is_some_and(|value| value <= preferences.low_percent);
    let border = if charging {
        t.success
    } else if critical {
        t.error
    } else if low {
        t.warning
    } else {
        t.muted
    };
    // At 0–5% the proportional fill would round to zero pixels. Keep the
    // critical indication visible even at a real zero; unknown stays neutral.
    status_mask(canvas, "battery-frame", X, 1, border, &t.id);
    match state {
        BatteryState::Unknown => font::text(canvas, X + 7, 5, "?", t.text, 1),
        BatteryState::Absent => line(canvas, (X + 2, 12), (X + 19, 5), t.muted),
        BatteryState::Present { percent, charge } => {
            if let Some(percent) = percent {
                let mut width = i32::from(percent.min(100)) * 18 / 100;
                if low && percent > 0 {
                    width = width.max(1);
                }
                let color = if critical {
                    t.error
                } else if low {
                    t.warning
                } else {
                    t.success
                };
                if width > 0 {
                    chrome::gradient(
                        canvas,
                        (X + 2, 6, width, 6),
                        0,
                        chrome::mix(color, t.text, 22),
                        color,
                    );
                }
            } else {
                let offset = if charge == ChargeState::Charging {
                    1
                } else {
                    7
                };
                font::text(canvas, X + offset, 5, "?", t.text, 1);
            }
            if charge == ChargeState::Charging {
                status_mask(canvas, "battery-charging", X, 1, t.text, &t.id);
            }
        }
    }
}

pub(super) fn network_icon(
    canvas: &mut Pixmap,
    x: i32,
    state: NetworkStatus,
    wifi: bool,
    t: &Theme,
) {
    let linked = matches!(
        state.state,
        LinkState::LinkOnly | LinkState::Addressed | LinkState::Routed
    );
    let color = match state.state {
        LinkState::Routed | LinkState::Connecting => t.accent,
        LinkState::Addressed => t.text,
        _ => t.muted,
    };
    if wifi {
        status_mask(canvas, "wifi-4", x, 1, t.disabled, &t.id);
        if linked {
            let name = match state.strength.unwrap_or(1) {
                0 | 1 => "wifi-1",
                2 => "wifi-2",
                3 => "wifi-3",
                _ => "wifi-4",
            };
            status_mask(canvas, name, x, 1, color, &t.id);
        }
    } else {
        let name = if matches!(
            state.state,
            LinkState::Absent | LinkState::Disabled | LinkState::Disconnected
        ) {
            "network-offline"
        } else {
            "ethernet"
        };
        status_mask(canvas, name, x, 1, color, &t.id);
    }
    match state.state {
        LinkState::Unknown => font::text(canvas, x + 15, 5, "?", t.muted, 1),
        LinkState::Absent | LinkState::Disabled | LinkState::Disconnected => {}
        LinkState::LinkOnly => font::text(canvas, x + 15, 5, "!", t.warning, 1),
        LinkState::Connecting => {
            rect(canvas, x + 17, 6, 2, 2, t.accent);
            rect(canvas, x + 17, 11, 2, 2, t.accent);
        }
        LinkState::Addressed | LinkState::Routed => {
            if wifi && state.strength.is_none() {
                font::text(canvas, x + 15, 5, "?", t.muted, 1);
            }
        }
    }
}

pub(super) fn notification_icon(canvas: &mut Pixmap, x: i32, s: &Shell) {
    let t = &s.theme;
    let unread = s.unread_count();
    let color = if unread > 0 { t.accent } else { t.muted };
    status_mask(canvas, "bell", x - 2, 1, color, &t.id);
    if unread > 0 {
        font::text(canvas, x + 14, 5, &unread.min(99).to_string(), color, 2);
    } else if s.notifications_unavailable {
        font::text(canvas, x + 14, 5, "?", t.muted, 1);
    }
}

pub(super) fn status(canvas: &mut Pixmap, s: &Shell, now: &str) {
    let t = &s.theme;
    chrome::bar(canvas, (0, 0, WIDTH as i32, 18), t);
    rect(canvas, 0, 17, WIDTH as i32, 1, t.border);
    let used = |n: NetworkStatus| {
        matches!(
            n.state,
            LinkState::Connecting | LinkState::LinkOnly | LinkState::Addressed | LinkState::Routed
        )
    };
    let mut x = 244;
    if used(s.status.ethernet) || !used(s.status.wifi) {
        x -= 24;
        let mut wired = s.status.ethernet;
        if !used(wired) {
            wired.state = LinkState::Disconnected;
        }
        network_icon(canvas, x, wired, false, t);
    }
    if used(s.status.wifi) {
        x -= 24;
        network_icon(canvas, x, s.status.wifi, true, t);
    }
    let unread = s.unread_count();
    x -= if unread >= 10 {
        34
    } else if unread > 0 || s.notifications_unavailable {
        26
    } else {
        16
    };
    notification_icon(canvas, x, s);
    let title = if let Some(window) = s.live_windows.iter().find(|w| w.active) {
        s.resolve_app(&window.app_id)
            .map(|app| app.name.as_str())
            .unwrap_or_else(|| {
                if window.app_id.is_empty() {
                    &window.title
                } else {
                    &window.app_id
                }
            })
    } else if s.screen == Screen::Home {
        ""
    } else {
        s.locale.screen(s.screen)
    };
    font::text(canvas, 8, 5, title, t.accent, ((x - 12) / 8) as usize);
    battery_icon(canvas, s.status.battery, t, s.battery_preferences);
    font::text(canvas, 272, 5, now, t.text, 5);
}
