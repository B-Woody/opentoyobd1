//! Main dashboard — animated van header, live telemetry grid, mini sparklines.

use crate::app::App;
use crate::proto::opcodes::GaugeCode;
use crate::ui::{UiState, bar_ratio, cell_style, fmt_value, panel, value_bounds};
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Borders, Gauge, Paragraph, Sparkline, Wrap};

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
    let per_col = CELLS.len().div_ceil(3);
    let min_grid = per_col as u16; // one readable line per gauge
    let van_height = if area.width >= crate::ui::van::PANEL_WIDTH && area.height >= 13 + min_grid {
        13
    } else {
        0 // don't show a sliced van or displace the live readings
    };
    let remaining = area.height - van_height;
    let spark_height = if remaining >= min_grid + 3 {
        remaining.saturating_sub(3 * min_grid).clamp(3, 7)
    } else {
        0 // a bordered sparkline needs at least one plotting row
    };
    let rows = Layout::vertical([
        Constraint::Length(van_height),
        Constraint::Min(min_grid),
        Constraint::Length(spark_height),
    ])
    .split(area);

    // --- van ---------------------------------------------------------------
    if !rows[0].is_empty() {
        let block = panel().title(" ◈ OpenTOYOBD1 · moon-buggy ");
        let van =
            Paragraph::new(crate::ui::van::van_lines(app, block.inner(rows[0]).width)).block(block);
        f.render_widget(van, rows[0]);
    }

    // --- telemetry grid: 3 columns of gauge cells ---------------------------
    let cols = Layout::horizontal([
        Constraint::Percentage(33),
        Constraint::Percentage(34),
        Constraint::Percentage(33),
    ])
    .split(rows[1]);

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
    if rows[2].is_empty() {
        return;
    }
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
        if selected { "▶" } else { " " },
        ch.map(|c| c.name).unwrap_or("?")
    );
    let reading = app.channel_value(code).and_then(|value| {
        if code == GaugeCode::Injector && app.cfg.vehicle.injector_duty_display {
            let rpm = app.channel_value(GaugeCode::Rpm)?;
            let duty = crate::proto::gauges::inj_duty_percent(ch?.raw as u8, rpm);
            Some((
                f64::from((duty / 100.0).clamp(0.0, 1.0)),
                format!("{duty:.1}% duty"),
            ))
        } else {
            Some((bar_ratio(code, value), fmt_value(code, &app.cfg, value)))
        }
    });
    let stale = reading.is_none();
    let (ratio, label) = reading.unwrap_or_else(|| (0.0, "—".into()));

    let gauge = Gauge::default()
        .gauge_style(cell_style(app, code, stale))
        .ratio(ratio);
    let label_style = Style::new().fg(if stale { Color::DarkGray } else { Color::White });
    let gauge = if area.height < 3 {
        gauge
            .block(panel().borders(Borders::LEFT | Borders::RIGHT))
            .label(Span::styled(
                format!("{title}{label}"),
                if selected { title_style } else { label_style },
            ))
    } else {
        gauge
            .block(panel().title(Span::styled(title, title_style)))
            .label(Span::styled(label, label_style))
    };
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
        .block(panel().title(format!(" {name} ")))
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
        lines.push(Line::from(vec![
            Span::styled("live: ", Style::new().fg(Color::DarkGray)),
            Span::styled(
                fmt_value(code, &app.cfg, app.channel_value(code).unwrap_or(f32::NAN)),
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
