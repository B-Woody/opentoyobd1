//! Diagnostics — decoded DTC/CEL log + live ECU switch indicator LEDs.

use crate::app::{App, STALE_AFTER_S};
use crate::config::EcuFamily;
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
    // Keep LED names and states on the same line at 80 columns; CEL descriptions wrap.
    let cols = Layout::horizontal([Constraint::Min(36), Constraint::Length(46)]).split(area);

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
                "{:<5} {:<8} {:>9}  description",
                "code", "table", "received"
            ),
            Style::new().fg(Color::DarkGray).bold(),
        )));
        for ev in app.cel_log.iter().rev() {
            let ecu = app.cfg.vehicle.ecu;
            let desc = dtc::describe_for(ecu, ev.early, ev.code).unwrap_or("(unknown code)");
            let table = match (ecu, ev.early) {
                (EcuFamily::EcdDiesel, _) => "ECD",
                (EcuFamily::Petrol, true) => "early",
                (EcuFamily::Petrol, false) => "standard",
            };
            let received = format!("{:.0}s ago", app.t - ev.t);
            lines.push(Line::from(vec![
                Span::styled(
                    format!("{:<5} ", ev.code),
                    Style::new().fg(Color::Yellow).bold(),
                ),
                Span::raw(format!("{table:<8} ")),
                Span::styled(format!("{received:>9}  "), Style::new().fg(Color::DarkGray)),
                Span::raw(desc),
            ]));
        }
    }
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "Note: reader firmware streams codes — the app never decodes blink timing itself. ",
        Style::new().fg(Color::DarkGray),
    )));
    lines.push(Line::from(Span::styled(
        "Use the service procedure for your ECU. This view listens; it does not request or clear codes.",
        Style::new().fg(Color::DarkGray),
    )));

    let para = Paragraph::new(lines)
        .block(panel().title(" fault codes (CEL) "))
        .wrap(Wrap { trim: true })
        .scroll((ui.diag_scroll, 0));
    f.render_widget(para, area);
}

fn draw_leds(f: &mut Frame, area: Rect, app: &App) {
    let raw = |code: GaugeCode| {
        app.telemetry
            .channels
            .get(&code)
            .filter(|ch| ch.fresh(app.t, STALE_AFTER_S))
            .map(|c| c.raw as u8)
    };
    let b1 = raw(GaugeCode::Bs1);
    let b2 = raw(GaugeCode::Bs2);

    let diesel = app.cfg.vehicle.ecu == EcuFamily::EcdDiesel;
    let mut lines: Vec<Line> = Vec::new();
    let muted = Style::new().fg(Color::DarkGray);
    if let Some(byte) = b2 {
        switch_lines(&mut lines, byte, diesel);
    } else {
        lines.push(Line::styled("BS2: no recent switch or mixture data", muted));
    }
    lines.push(Line::from(""));
    if let Some(byte) = b1 {
        if diesel {
            ecd_correction_lines(&mut lines, byte);
        } else {
            engine_lines(&mut lines, byte);
        }
    } else {
        lines.push(Line::styled("BS1: no recent engine-state data", muted));
    }
    lines.push(Line::from(""));
    let bits = |v: Option<u8>| v.map_or_else(|| "—".into(), |byte| format!("{byte:#010b}"));
    lines.push(Line::styled(
        format!(" BS1={}  BS2={}", bits(b1), bits(b2)),
        muted,
    ));
    lines.push(Line::styled(format!(" {}", dtc::FUEL_PUMP_NOTE), muted));

    f.render_widget(
        Paragraph::new(lines)
            .block(panel().title(" indicator LEDs "))
            .wrap(Wrap { trim: true }),
        area,
    );
}

fn switch_lines(lines: &mut Vec<Line<'static>>, b2: u8, diesel: bool) {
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
    if diesel {
        // ECD diesel: bits 4-6 are unused (no O2 sensors); bit 7 is DIAG.
        lines.push(led(
            "DIAG TE+E1 diagnostic terminal",
            gauges::bs2::te_e1(b2),
        ));
        return;
    }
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
}

fn engine_lines(lines: &mut Vec<Line<'static>>, b1: u8) {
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
}

/// BS1 on Toyota ECD diesel ECUs: the repair manual's correction flags.
fn ecd_correction_lines(lines: &mut Vec<Line<'static>>, b1: u8) {
    lines.push(Line::from(Span::styled(
        " — correction flags (BS1, ECD diesel) — ",
        Style::new().fg(Color::Cyan).bold(),
    )));
    lines.push(led(
        "S/TH intake throttle",
        gauges::bs1_ecd::intake_throttle(b1),
    ));
    lines.push(led(
        "EGR  exhaust gas recirculation",
        gauges::bs1_ecd::egr(b1),
    ));
    lines.push(led("GLOW glow plug relay", gauges::bs1_ecd::glow_relay(b1)));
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
