//! Shared Hello and Settings terminal styles, including the Linux VT palette.
use alcard_settings_core::{
    preferences::{ConfigSource, Overrides},
    theme::Theme,
    theme_watch::ThemeWatch,
};
use ratatui::{
    style::{Color, Style},
    text::Span,
};

pub const MARKER: &str = "▌ ";

pub struct Appearance {
    pub theme: Theme,
    vt: bool,
    source: ConfigSource,
    watch: Option<ThemeWatch>,
}

impl Appearance {
    pub fn new() -> Self {
        let source = ConfigSource::from_environment(Overrides::default());
        let watch = ThemeWatch::new(&source).ok();
        let theme = source.startup().0.theme;
        Self {
            theme,
            source,
            watch,
            vt: std::env::var("TERM").as_deref() == Ok("linux"),
        }
    }

    // While idle the terminal waits for input and only repaints on a palette
    // change. Active operations keep their existing service polling interval.
    pub fn wait_for_input(
        &mut self,
        job_interval: Option<std::time::Duration>,
    ) -> std::io::Result<bool> {
        let timeout = job_interval.unwrap_or(std::time::Duration::from_millis(500));
        loop {
            let input = crossterm::event::poll(timeout)?;
            let changed = self.refresh();
            if input || changed || job_interval.is_some() {
                return Ok(input);
            }
        }
    }

    fn refresh(&mut self) -> bool {
        if self.watch.as_mut().is_some_and(ThemeWatch::changed) {
            if let Ok(next) = self.source.load() {
                if next.theme != self.theme {
                    self.theme = next.theme;
                    return true;
                }
            }
        }
        false
    }

    pub fn color(&self, rgb: u32) -> Color {
        Color::Rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
    }

    pub fn base(&self) -> Style {
        Style::new()
            .fg(self.color(self.theme.text))
            .bg(self.color(self.theme.background))
    }

    pub fn focus(&self) -> Style {
        if self.vt {
            // fbcon quantizes the two dark RGB backgrounds to the same ANSI color.
            Style::new()
                .fg(Color::Black)
                .bg(self.color(self.theme.accent))
        } else {
            self.base().bg(self.color(self.theme.selected))
        }
    }

    pub fn marker(&self) -> Span<'static> {
        let color = if self.vt {
            Color::Black
        } else {
            self.color(self.theme.accent)
        };
        Span::styled(MARKER, self.focus().fg(color))
    }
}
