//! Graphs & history — full-width multi-series time-series chart.
//!
//! Series are normalised to their own 0-100% range so unlike units can be
//! overlaid; the right-hand list shows the live value per series.

use crate::app::App;
use crate::proto::opcodes::GaugeCode;
use crate::ui::{UiState, fmt_value, value_bounds};
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Style};
use ratatui::symbols::Marker;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Axis, Block, Chart, Dataset, GraphType, Paragraph};

/// Selectable series: (gauge, label, colour).
pub const SERIES: &[(GaugeCode, &str, Color)] = &[
    (GaugeCode::Rpm, "RPM", Color::Red),
    (GaugeCode::Coolant, "Coolant", Color::Yellow),
    (GaugeCode::Ignition, "Timing", Color::Magenta),
    (GaugeCode::Tps, "Throttle", Color::Green),
    (GaugeCode::Speed, "Speed", Color::Cyan),
    (GaugeCode::Injector, "Injector", Color::Blue),
    (GaugeCode::O2Bank1, "O2 #1", Color::LightGreen),
    (GaugeCode::Vf1, "VF1", Color::LightMagenta),
    (GaugeCode::Battery, "Battery", Color::LightYellow),
    (GaugeCode::Vaf, "Air", Color::LightCyan),
];

pub fn draw(f: &mut Frame, area: Rect, app: &App, ui: &UiState) {
    let cols = Layout::horizontal([Constraint::Min(40), Constraint::Length(34)]).split(area);
    let chart_area = cols[0];
    let list_area = cols[1];

    // --- build datasets -----------------------------------------------------
    // Keep owned point vectors alive for the borrowed Datasets.
    let mut series_points: Vec<usize> = Vec::new();
    let mut all_points: Vec<Vec<(f64, f64)>> = Vec::new();
    for (i, (code, _, _)) in SERIES.iter().enumerate() {
        if !ui.graph_enabled.get(i).copied().unwrap_or(true) {
            continue;
        }
        let pts: Vec<(f64, f64)> = app
            .telemetry
            .channels
            .get(code)
            .map(|c| {
                let (min, max) = value_bounds(*code);
                c.history
                    .iter()
                    .enumerate()
                    .map(|(i, v)| {
                        let t = ((v - min) / (max - min)).clamp(0.0, 1.0) as f64;
                        (i as f64, t * 100.0)
                    })
                    .collect()
            })
            .unwrap_or_default();
        series_points.push(i);
        all_points.push(pts);
    }
    let datasets: Vec<Dataset> = series_points
        .iter()
        .zip(all_points.iter())
        .map(|(i, pts)| {
            let (_, label, colour) = &SERIES[*i];
            Dataset::default()
                .name(*label)
                .marker(Marker::Braille)
                .graph_type(GraphType::Line)
                .style(Style::new().fg(*colour))
                .data(pts)
        })
        .collect();

    let chart = Chart::new(datasets)
        .block(Block::bordered().title(" history — normalised 0-100% (space = toggle series) "))
        .x_axis(Axis::default().title("samples").bounds([0.0, 600.0]))
        .y_axis(
            Axis::default()
                .title("%")
                .bounds([0.0, 100.0])
                .labels(["0", "50", "100"]),
        );
    f.render_widget(chart, chart_area);

    // --- series list ----------------------------------------------------------
    let mut lines: Vec<Line> = Vec::new();
    lines.push(Line::from(Span::styled(
        " series (↑↓ pick, space toggle) ",
        Style::new().fg(Color::DarkGray),
    )));
    for (i, (code, label, colour)) in SERIES.iter().enumerate() {
        let enabled = ui.graph_enabled.get(i).copied().unwrap_or(true);
        let cursor = if ui.graph_index == i { "▸" } else { " " };
        let mark = if enabled { "[x]" } else { "[ ]" };
        let value = app
            .telemetry
            .channels
            .get(code)
            .map(|c| fmt_value(*code, &app.cfg, c.value))
            .unwrap_or_else(|| "—".into());
        lines.push(Line::from(vec![
            Span::styled(format!("{cursor}{mark} "), Style::new().fg(*colour).bold()),
            Span::styled(format!("{label:<9}"), Style::new().fg(*colour)),
            Span::styled(format!(" {value:>10}"), Style::new().fg(Color::White)),
        ]));
    }
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        " a = all · n = none · history window ≈ 600 samples ",
        Style::new().fg(Color::DarkGray),
    )));
    f.render_widget(
        Paragraph::new(lines).block(Block::bordered().title(" overlay ")),
        list_area,
    );
}
