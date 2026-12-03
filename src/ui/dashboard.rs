//! Main dashboard — animated van header, live telemetry grid, mini sparklines.

use crate::app::App;
use crate::proto::opcodes::GaugeCode;
use crate::ui::{UiState, bar_ratio, cell_style, fmt_value, value_bounds};
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Gauge, Paragraph, Sparkline, Wrap};

/// The dashboard cells, in focus order (↑/↓/←/→ or hjkl to move, Enter = inspect).
pub const CELLS: &[GaugeCode] = &[
    GaugeCode::Rpm,
    GaugeCode::Speed,
    GaugeCode::Coolant,
    GaugeCode::Injector,
    GaugeCode::Ignition,
    GaugeCode::Iac,
    GaugeCode::Tps,
    GaugeCode::Vaf,
    GaugeCode::O2Bank1,
    GaugeCode::O2Bank2,
    GaugeCode::Vf1,
    GaugeCode::Battery,
];

/// Sparkline channels (spec: RPM, Coolant, Timing, O2/VF1).
const SPARKS: &[GaugeCode] = &[
    GaugeCode::Rpm,
    GaugeCode::Coolant,
    GaugeCode::Ignition,
    GaugeCode::Vf1,
];

pub fn draw(f: &mut Frame, area: Rect, app: &App, ui: &UiState) {
    let rows = Layout::vertical([
        Constraint::Length(11), // van
        Constraint::Min(9),     // telemetry grid
        Constraint::Length(7),  // sparklines
    ])
    .split(area);

    // --- van ---------------------------------------------------------------
    let van = Paragraph::new(crate::ui::van::van_lines(app))
        .block(Block::bordered().title(" moon-buggy "));
    f.render_widget(van, rows[0]);

    // --- telemetry grid: 3 columns of gauge cells ---------------------------
    let cols = Layout::horizontal([
        Constraint::Percentage(33),
        Constraint::Percentage(34),
        Constraint::Percentage(33),
    ])
    .split(rows[1]);

    let per_col = CELLS.len().div_ceil(3);
    for (ci, col_area) in cols.iter().enumerate() {
        let slice = &CELLS[ci * per_col..(ci * per_col + per_col).min(CELLS.len())];
        let cell_rows = Layout::vertical(
            slice
                .iter()
                .map(|_| Constraint::Ratio(1, slice.len() as u32))
                .collect::<Vec<_>>(),
        )
        .split(*col_area);
        for (ri, code) in slice.iter().enumerate() {
            draw_cell(f, cell_rows[ri], app, ui, *code, ci * per_col + ri);
        }
    }

    // --- sparklines ---------------------------------------------------------
    let spark_cols = Layout::horizontal(
        SPARKS
            .iter()
            .map(|_| Constraint::Ratio(1, 4))
            .collect::<Vec<_>>(),
    )
    .split(rows[2]);
    for (i, code) in SPARKS.iter().enumerate() {
        draw_spark(f, spark_cols[i], app, *code);
    }
}

fn draw_cell(f: &mut Frame, area: Rect, app: &App, ui: &UiState, code: GaugeCode, idx: usize) {
    let ch = app.telemetry.channels.get(&code);
    let selected = ui.selected == idx;
    let title_style = if selected {
        Style::new().fg(Color::Yellow).bold()
    } else {
        Style::new().fg(Color::Gray)
    };
    let title = format!(
        "{} {} ",
        if selected { "▸" } else { " " },
        ch.map(|c| c.name).unwrap_or("?")
    );
    let ratio = ch.map(|c| bar_ratio(code, c.value)).unwrap_or(0.0);
    let label = ch
        .map(|c| {
            if code == GaugeCode::Injector && app.cfg.vehicle.injector_duty_display {
                let rpm = app.channel_value(GaugeCode::Rpm).unwrap_or(0.0);
                format!(
                    "{:.1}% duty",
                    crate::proto::gauges::inj_duty_percent(c.raw as u8, rpm)
                )
            } else {
                fmt_value(code, &app.cfg, c.value)
            }
        })
        .unwrap_or_else(|| "—".into());
    let stale = ch.map(|c| !c.fresh(app.t, 3.0)).unwrap_or(true);

    let gauge = Gauge::default()
        .block(Block::bordered().title(Span::styled(title, title_style)))
        .gauge_style(cell_style(app, code, stale))
        .ratio(ratio)
        .label(Span::styled(
            label,
            Style::new().fg(if stale { Color::DarkGray } else { Color::White }),
        ));
    f.render_widget(gauge, area);
}

fn draw_spark(f: &mut Frame, area: Rect, app: &App, code: GaugeCode) {
    let ch = app.telemetry.channels.get(&code);
    let name = ch.map(|c| c.name).unwrap_or("?");
    let (min, max) = value_bounds(code);
    let data: Vec<u64> = ch
        .map(|c| {
            c.history
                .iter()
                .map(|v| {
                    let t = ((v - min) / (max - min)).clamp(0.0, 1.0);
                    (t * 100.0) as u64
                })
                .collect()
        })
        .unwrap_or_default();

    let spark = Sparkline::default()
        .block(Block::bordered().title(format!(" {name} ")))
        .data(&data)
        .style(Style::new().fg(cell_style(app, code, false).fg.unwrap_or(Color::Green)));
    f.render_widget(spark, area);
}

/// The "Inspect Sensor" popup content for one channel.
pub fn inspect_lines(app: &App, code: GaugeCode) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    if let Some(g) = crate::guide::guide(code) {
        lines.push(Line::from(Span::styled(
            g.title,
            Style::new().fg(Color::Yellow).bold(),
        )));
        lines.push(Line::from(""));
        let ch = app.telemetry.channels.get(&code);
        lines.push(Line::from(vec![
            Span::styled("live: ", Style::new().fg(Color::DarkGray)),
            Span::styled(
                ch.map(|c| fmt_value(code, &app.cfg, c.value))
                    .unwrap_or_else(|| "—".into()),
                Style::new().fg(Color::White).bold(),
            ),
        ]));
        lines.push(Line::from(""));
        for (label, text) in [
            ("Measures: ", g.measures),
            ("Normal:   ", g.normal),
            ("If odd:   ", g.abnormal),
        ] {
            lines.push(Line::from(vec![
                Span::styled(label, Style::new().fg(Color::Cyan)),
                Span::raw(text.to_string()),
            ]));
            lines.push(Line::from(""));
        }
    } else {
        lines.push(Line::from("No guide entry for this channel yet."));
    }
    lines
}

/// Wrapped inspect paragraph (used inside the popup renderer).
pub fn inspect_paragraph(app: &App, code: GaugeCode) -> Paragraph<'static> {
    Paragraph::new(inspect_lines(app, code)).wrap(Wrap { trim: true })
}
