//! 40x21 terminal layout; every visible UI label comes from alcard-l10n.
use crate::App;
use alcard_l10n::tr;
use ratatui::{
    layout::{Constraint, Layout, Rect},
    style::Style,
    text::{Line, Span},
    widgets::Paragraph,
    Frame,
};
use unicode_width::UnicodeWidthChar;

fn clipped(text: &str, max_columns: usize) -> String {
    let mut output = String::new();
    let mut columns = 0;
    for c in text.chars() {
        let width = UnicodeWidthChar::width(c).unwrap_or(0);
        if columns + width > max_columns {
            break;
        }
        output.push(c);
        columns += width;
    }
    output
}

pub(crate) fn render(frame: &mut Frame<'_>, app: &App) {
    let area = frame.area();
    let style = &app.appearance;
    let palette = &style.theme;
    frame.buffer_mut().set_style(area, style.base());
    let locale = app.wizard.locale;
    let t = |key| tr(locale, key);
    if area.width < 40 || area.height < 21 {
        frame.render_widget(
            Paragraph::new(vec![
                Line::from(t("app.too_small")),
                Line::from(t("app.resize")),
            ])
            .style(Style::default().fg(style.color(palette.warning))),
            area,
        );
        return;
    }

    let sections = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Min(1),
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(1),
    ])
    .split(area);

    let title = match &app.target {
        Some(name) => clipped(&format!("{} · {name}", t("app.hello")), 35),
        None => t("app.hello").to_owned(),
    };
    frame.render_widget(
        Paragraph::new(title).style(Style::default().fg(style.color(palette.text))),
        sections[0],
    );
    {
        let progress = format!(
            "{}/{}",
            app.wizard.step.index() + 1,
            alcard_setup_core::Step::ALL.len()
        );
        frame.render_widget(
            Paragraph::new(progress).style(Style::default().fg(style.color(palette.muted))),
            Rect::new(area.x + 36, sections[0].y, 4, 1),
        );
    }
    frame.render_widget(
        Paragraph::new("────────────────────────────────────────")
            .style(Style::default().fg(style.color(palette.border))),
        sections[1],
    );

    let rows = app.wizard.rows();
    let height = usize::from(sections[2].height.saturating_sub(2));
    let focus = rows.iter().position(|row| row.selected).unwrap_or(0);
    let offset = (focus + 1).saturating_sub(height);
    let lines = {
        let mut lines = vec![
            Line::styled(
                clipped(app.wizard.title(), 40),
                Style::default().fg(style.color(palette.text)),
            ),
            Line::from(""),
        ];
        for (index, row) in rows.into_iter().skip(offset).take(height).enumerate() {
            let mut spans = vec![
                if row.selected {
                    style.marker()
                } else {
                    Span::raw("  ")
                },
                Span::raw(clipped(&row.text, 38)),
            ];
            if let Some((secret, editing)) = app.wizard.revealed_secret(&row) {
                // Keep the revealed value borrowed for this frame only.
                spans.push(Span::raw(secret));
                if editing {
                    spans.push(Span::raw("_"));
                }
            }
            if row.selected {
                frame.buffer_mut().set_style(
                    Rect::new(
                        sections[2].x,
                        sections[2].y + index as u16 + 2,
                        sections[2].width,
                        1,
                    ),
                    style.focus(),
                );
            }
            lines.push(Line::from(spans));
        }
        lines
    };
    frame.render_widget(Paragraph::new(lines), sections[2]);

    let filter_text;
    let status = if let Some(zones) = app.wizard.timezone_picker() {
        if zones.editing() {
            filter_text = format!("{}: {}▏", t("s.filter"), zones.query());
            &filter_text
        } else if zones.name().is_none() {
            t("s.none")
        } else {
            zones.query()
        }
    } else if app.network_job.is_some() {
        t("s.wait")
    } else {
        app.wizard.status()
    };
    frame.render_widget(
        Paragraph::new(clipped(status, 40)).style(Style::default().fg(style.color(palette.muted))),
        sections[3],
    );
    frame.render_widget(
        Paragraph::new("────────────────────────────────────────")
            .style(Style::default().fg(style.color(palette.border))),
        sections[4],
    );

    if app
        .wizard
        .timezone_picker()
        .is_some_and(|zones| zones.editing())
    {
        frame.render_widget(Paragraph::new(t("s.edit_nav")), sections[5]);
        return;
    }
    for i in 0..5 {
        let (label, enabled) = {
            let soft = app.wizard.softkeys()[i];
            if soft.enabled {
                (format!("{} {}", soft.number, t(soft.label_key)), true)
            } else {
                (String::new(), false)
            }
        };
        frame.render_widget(
            Paragraph::new(clipped(&label, 8)).style(Style::default().fg(if enabled {
                style.color(palette.text)
            } else {
                style.color(palette.border)
            })),
            Rect::new(area.x + i as u16 * 8, sections[5].y, 8, 1),
        );
    }
}

#[cfg(test)]
#[path = "unit_tests/ui.rs"]
mod tests;
