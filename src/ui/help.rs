//! Help overlay — searchable, scrollable field guide.

use crate::app::App;
use crate::guide;
use crate::ui::{UiState, art, centered, keybind_lines};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Clear, Paragraph, Wrap};

pub fn draw(f: &mut Frame, app: &App, ui: &UiState, full: Rect) {
    let _ = app;
    let area = centered(full, 90, 85);
    f.render_widget(Clear, area);

    let block = crate::ui::panel()
        .border_style(Style::new().fg(Color::Yellow))
        .title(Span::styled(
            " field guide — type to search, ↑↓ scroll, Esc closes ",
            Style::new().fg(Color::Yellow).bold(),
        ));

    let mut lines: Vec<Line<'static>> = Vec::new();

    // search box
    lines.push(Line::from(vec![
        Span::styled(" search: ", Style::new().fg(Color::Cyan)),
        Span::styled(
            if ui.help_query.is_empty() {
                "(all — type to filter)".into()
            } else {
                ui.help_query.clone()
            },
            if ui.help_query.is_empty() {
                Style::new().fg(Color::DarkGray)
            } else {
                Style::new().fg(Color::White).add_modifier(Modifier::BOLD)
            },
        ),
        Span::styled("█", Style::new().fg(Color::Green)),
    ]));
    lines.push(Line::from(""));

    let entries: Vec<&guide::SensorGuide> = if ui.help_query.is_empty() {
        // While searching, show matches directly below the input instead.
        lines.extend(art::figlet_lines(block.inner(area).width));
        lines.push(Line::from(""));
        lines.push(Line::styled(
            " — keys — ",
            Style::new().fg(Color::Yellow).bold(),
        ));
        lines.extend(keybind_lines());
        lines.push(Line::from(""));
        guide::GUIDE.iter().collect()
    } else {
        guide::search(&ui.help_query)
    };
    lines.push(Line::from(Span::styled(
        format!(" — sensors ({} shown) — ", entries.len()),
        Style::new().fg(Color::Yellow).bold(),
    )));
    for g in entries {
        lines.push(Line::from(Span::styled(
            format!("▌ {}", g.title),
            Style::new().fg(Color::Cyan).add_modifier(Modifier::BOLD),
        )));
        lines.push(Line::from(vec![
            Span::styled("   what: ", Style::new().fg(Color::DarkGray)),
            Span::raw(g.measures.to_string()),
        ]));
        lines.push(Line::from(vec![
            Span::styled("   normal: ", Style::new().fg(Color::DarkGray)),
            Span::raw(g.normal.to_string()),
        ]));
        lines.push(Line::from(vec![
            Span::styled("   if odd: ", Style::new().fg(Color::DarkGray)),
            Span::raw(g.abnormal.to_string()),
        ]));
        lines.push(Line::from(""));
    }

    let para = Paragraph::new(lines)
        .block(block)
        .wrap(Wrap { trim: false }) // leading spaces are part of the FIGlet glyphs
        .scroll((ui.help_scroll, 0));
    f.render_widget(para, area);
}
