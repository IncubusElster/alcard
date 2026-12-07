//! Only public challenge text and the masked response length reach the display.
use crate::ui::{Form, Language, Phase};
use alcard_ui::{chrome, font, theme::Theme};
use tiny_skia::{Color, Pixmap};

pub const SIZE: (u32, u32) = (288, 134);

pub fn paint(image: &mut Pixmap, form: &Form, language: Language, theme: &Theme) {
    image.fill(Color::TRANSPARENT);
    let panel = (1, 1, SIZE.0 as i32 - 4, SIZE.1 as i32 - 4);
    chrome::shadow(image, panel);
    chrome::panel(image, panel, theme.surface, theme.border);
    // A small padlock in the same accent and panel colors as Shell.
    chrome::panel(image, (12, 7, 9, 10), theme.surface, theme.accent);
    chrome::rounded(image, (10, 12, 13, 10), 2, theme.accent);
    chrome::rounded(image, (16, 15, 1, 4), 0, theme.surface);
    font::text(
        image,
        30,
        10,
        language.text("Authorization", "Авторизация", "Autorización"),
        theme.text,
        21,
    );
    let group = format!(
        "{}{}",
        if form.caps_lock { "CAPS " } else { "" },
        form.layout + 1
    );
    font::text(image, 228, 10, &group, theme.muted, 6);
    chrome::rounded(image, (2, 24, panel.2 - 2, 1), 0, theme.border);

    if form.details {
        for (row, line) in form
            .detail_lines()
            .iter()
            .skip(form.scroll)
            .take(Form::DETAIL_ROWS)
            .enumerate()
        {
            font::text(
                image,
                10,
                28 + row as i32 * 10,
                line,
                theme.text,
                Form::COLUMNS,
            );
        }
    } else {
        font::text(image, 10, 29, &form.reason, theme.text, Form::COLUMNS);
        if form.phase == Phase::Choosing {
            font::text(
                image,
                10,
                44,
                language.text(
                    "Choose user  F/X",
                    "Выбор пользователя  F/X",
                    "Elegir usuario  F/X",
                ),
                theme.accent,
                Form::COLUMNS,
            );
            let selected = form.selected.unwrap_or(0);
            let first = selected.saturating_sub(2);
            for (row, user) in form.identities.iter().skip(first).take(3).enumerate() {
                let y = 58 + row as i32 * 16;
                if row + first == selected {
                    chrome::selection(image, (7, y - 2, 270, 15), theme);
                }
                font::text(image, 16, y + 1, &user.label, theme.text, 32);
            }
        } else {
            if let Some(user) = form.selected.and_then(|index| form.identities.get(index)) {
                font::text(image, 10, 44, &user.label, theme.accent, Form::COLUMNS);
            }
            font::text(image, 10, 58, &form.prompt, theme.text, Form::COLUMNS);
            chrome::panel(
                image,
                (8, 71, 268, 20),
                theme.background,
                if form.phase == Phase::Prompt {
                    theme.accent
                } else {
                    theme.border
                },
            );
            let value = match form.phase {
                Phase::Prompt => "*".repeat(form.masked_len().min(31)),
                Phase::Waiting => language.text("Waiting…", "Ожидание…", "Esperando…").into(),
                Phase::Retry => language
                    .text("Enter: retry", "Enter: повторить", "Enter: reintentar")
                    .into(),
                Phase::Finished => language.text("Finished", "Завершено", "Finalizado").into(),
                Phase::Choosing => unreachable!(),
            };
            font::text(image, 13, 77, &value, theme.text, 32);
            font::text(
                image,
                10,
                97,
                &form.notice,
                if form.error { theme.error } else { theme.muted },
                Form::COLUMNS,
            );
        }
    }
    chrome::rounded(image, (2, 110, panel.2 - 2, 1), 0, theme.border);
    let primary = if form.details {
        language.text("Back", "Назад", "Volver")
    } else {
        "OK"
    };
    for (x, label) in [
        (8, format!("Enter {primary}")),
        (110, language.text("F1 Info", "F1 Инфо", "F1 Info").into()),
        (
            184,
            language
                .text("Esc Cancel", "Esc Отмена", "Esc Salir")
                .into(),
        ),
    ] {
        font::text(image, x, 117, &label, theme.text, 12);
    }
}

#[cfg(test)]
#[path = "unit_tests/render.rs"]
mod tests;
