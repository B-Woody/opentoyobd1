//! Diagnostics — decoded DTC/CEL log + live ECU switch indicator LEDs.

use crate::app::App;
use crate::dtc;
use crate::proto::gauges;
use crate::proto::opcodes::GaugeCode;
use crate::ui::{UiState, panel};
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Wrap};

pub fn draw(f: &mut Frame, area: Rect, app: &App, ui: &UiState) {
    let cols = Layout::horizontal([Constraint::Min(44), Constraint::Length(46)]).split(area);

    draw_cel_log(f, cols[0], app, ui);
    draw_leds(f, cols[1], app);
}

fn draw_cel_log(f: &mut Frame, area: Rect, app: &App, ui: &UiState) {
    let mut lines: Vec<Line> = Vec::new();
    if app.no_cel_events {
        lines.push(Line::from(Span::styled(
            "No CEL events reported — all quiet. ",
            Style::new().fg(Color::Green),
        )));
    }
    if app.cel_log.is_empty() {
        lines.push(Line::from(Span::styled(
            "No fault codes received yet.",
            Style::new().fg(Color::DarkGray),
        )));
    } else {
        lines.push(Line::from(Span::styled(
            format!(
                "{:<6} {:<44} {:<7} {:>6}",
                "code", "description", "type", "age"
            ),
            Style::new().fg(Color::DarkGray).bold(),
        )));
        for ev in app.cel_log.iter().rev() {
            let desc = dtc::describe(ev.stored, ev.code).unwrap_or("(unknown code)");
            let (kind, colour) = if ev.stored {
                ("stored", Color::Red)
            } else {
                ("live", Color::Yellow)
            };
            let age = app.t - ev.t;
            lines.push(Line::from(vec![
                Span::styled(format!("{:<6}", ev.code), Style::new().fg(colour).bold()),
                Span::raw(format!("{desc:<44}")),
                Span::styled(format!("{kind:<7}"), Style::new().fg(colour)),
                Span::styled(format!("{age:>5.0}s"), Style::new().fg(Color::DarkGray)),
            ]));
        }
    }
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "Note: reader firmware streams codes — the app never decodes blink timing itself. ",
        Style::new().fg(Color::DarkGray),
    )));
    lines.push(Line::from(Span::styled(
        "Adapter needs >10 V and engine running for a reliable CEL pull.",
        Style::new().fg(Color::DarkGray),
    )));

    let para = Paragraph::new(lines)
        .block(panel().title(" fault codes (CEL) "))
        .wrap(Wrap { trim: true })
        .scroll((ui.diag_scroll, 0));
    f.render_widget(para, area);
}

fn draw_leds(f: &mut Frame, area: Rect, app: &App) {
    let raw = |code: GaugeCode| -> u8 {
        app.telemetry
            .channels
            .get(&code)
            .map(|c| c.raw as u8)
            .unwrap_or(0)
    };
    let b1 = raw(GaugeCode::Bs1);
    let b2 = raw(GaugeCode::Bs2);

    let mut lines: Vec<Line> = Vec::new();
    lines.push(Line::from(Span::styled(
        " — switches (BS2) — ",
        Style::new().fg(Color::Cyan).bold(),
    )));
    lines.push(led("STA  starter", gauges::bs2::starter(b2)));
    lines.push(led("IDL  idle switch", gauges::bs2::idle_switch(b2)));
    lines.push(led("A/C  request", gauges::bs2::ac_on(b2)));
    lines.push(led(
        "NSW  neutral start",
        gauges::bs2::neutral_start_switch(b2),
    ));
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        " — mixture flags (BS2) — ",
        Style::new().fg(Color::Cyan).bold(),
    )));
    lines.push(flag(
        "O2 #1",
        gauges::bs2::o2_sensor1_flag(b2),
        "RICH",
        "LEAN",
    ));
    lines.push(flag(
        "O2 #2",
        gauges::bs2::o2_sensor2_flag(b2),
        "RICH",
        "LEAN",
    ));
    lines.push(led("TE+E1 diagnostic terminal", gauges::bs2::te_e1(b2)));
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        " — engine state (BS1) — ",
        Style::new().fg(Color::Cyan).bold(),
    )));
    lines.push(led(
        "ASE  after-start enrichment",
        gauges::bs1::after_start_enrichment(b1),
    ));
    lines.push(led(
        "WU   warm-up enrichment",
        gauges::bs1::warm_up_enrichment(b1),
    ));
    lines.push(led("KNK  knock detected", gauges::bs1::knocking_now(b1)));
    lines.push(flag("LOOP", gauges::bs1::open_loop(b1), "OPEN", "CLOSED"));
    lines.push(led(
        "ACC  acceleration enrichment",
        gauges::bs1::acceleration_enrichment(b1),
    ));
    lines.push(led(
        "O2FB O2 bank-2 feedback",
        gauges::bs1::o2_bank2_feedback(b1),
    ));
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        format!(" BS1={b1:#010b}  BS2={b2:#010b}"),
        Style::new().fg(Color::DarkGray),
    )));
    lines.push(Line::from(Span::styled(
        format!(" {}", dtc::FUEL_PUMP_NOTE),
        Style::new().fg(Color::DarkGray),
    )));

    f.render_widget(
        Paragraph::new(lines)
            .block(panel().title(" indicator LEDs "))
            .wrap(Wrap { trim: true }),
        area,
    );
}

fn led(label: &str, active: bool) -> Line<'static> {
    let (dot, dot_style) = if active {
        ("●", Style::new().fg(Color::Green).bold())
    } else {
        ("○", Style::new().fg(Color::DarkGray))
    };
    Line::from(vec![
        Span::styled(format!(" {dot} "), dot_style),
        Span::styled(
            format!("{label:<34}"),
            if active {
                Style::new().fg(Color::White)
            } else {
                Style::new().fg(Color::DarkGray)
            },
        ),
        Span::styled(
            if active { "ON" } else { "off" },
            if active {
                Style::new().fg(Color::Green)
            } else {
                Style::new().fg(Color::DarkGray)
            },
        ),
    ])
}

fn flag(label: &str, bit: bool, on_text: &'static str, off_text: &'static str) -> Line<'static> {
    let text = if bit { on_text } else { off_text };
    let style = if bit {
        Style::new().fg(Color::Yellow).bold()
    } else {
        Style::new().fg(Color::Cyan)
    };
    Line::from(vec![
        Span::styled(" ◆ ", Style::new().fg(Color::DarkGray)),
        Span::styled(format!("{label:<34}"), Style::new().fg(Color::White)),
        Span::styled(text, style),
    ])
}
