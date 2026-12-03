//! TUI layer — tabs, layout, key handling, popups, shared formatting.

pub mod art;
pub mod dashboard;
pub mod diag;
pub mod graphs;
pub mod help;
pub mod trip;
pub mod van;

pub use art::panel;

use crate::app::{App, ConnState};
use crate::config::Config;
use crate::proto::gauges;
use crate::proto::opcodes::GaugeCode;
use crossterm::event::{KeyCode, KeyEvent};
use ratatui::Frame;
use ratatui::layout::{Alignment, Constraint, Layout, Rect};
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Clear, Paragraph, Tabs};

// ---------------------------------------------------------------------------
// State
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Dashboard,
    Graphs,
    Trip,
    Diag,
}

impl Tab {
    pub const ALL: [Tab; 4] = [Tab::Dashboard, Tab::Graphs, Tab::Trip, Tab::Diag];

    pub fn title(self) -> &'static str {
        match self {
            Tab::Dashboard => "1 Dashboard",
            Tab::Graphs => "2 Graphs",
            Tab::Trip => "3 Trip",
            Tab::Diag => "4 Diagnostics",
        }
    }

    fn index(self) -> usize {
        Tab::ALL.iter().position(|t| *t == self).unwrap_or(0)
    }

    fn next(self) -> Tab {
        Tab::ALL[(self.index() + 1) % Tab::ALL.len()]
    }

    fn prev(self) -> Tab {
        Tab::ALL[(self.index() + Tab::ALL.len() - 1) % Tab::ALL.len()]
    }
}

pub enum Popup {
    Inspect(GaugeCode),
    Scanner,
}

pub struct ScannerState {
    pub devices: Vec<(String, String)>,
    pub selected: usize,
}

pub struct UiState {
    pub tab: Tab,
    pub selected: usize,
    pub help_open: bool,
    pub help_query: String,
    pub help_scroll: u16,
    pub popup: Option<Popup>,
    pub graph_enabled: Vec<bool>,
    pub graph_index: usize,
    pub scanner: Option<ScannerState>,
    pub import_report: Option<String>,
    pub import_scroll: u16,
    pub diag_scroll: u16,
    pub inspect_scroll: u16,
    pub flash: u64,
    pub beep: bool,
}

impl Default for UiState {
    fn default() -> Self {
        Self::new()
    }
}

impl UiState {
    pub fn new() -> Self {
        Self {
            tab: Tab::Dashboard,
            selected: 0,
            help_open: false,
            help_query: String::new(),
            help_scroll: 0,
            popup: None,
            graph_enabled: vec![true; graphs::SERIES.len()],
            graph_index: 0,
            scanner: None,
            import_report: None,
            import_scroll: 0,
            diag_scroll: 0,
            inspect_scroll: 0,
            flash: 0,
            beep: false,
        }
    }
}

/// Actions the event loop must perform (things the UI can't do alone).
pub enum Action {
    None,
    Quit,
    ToggleRecording,
    ResetTrip,
    ImportReport,
    StartMock,
    Scan,
    Connect(String),
}

// ---------------------------------------------------------------------------
// Draw
// ---------------------------------------------------------------------------

pub fn draw(f: &mut Frame, app: &App, ui: &UiState) {
    let area = f.area();
    let rows = Layout::vertical([
        Constraint::Length(1), // header
        Constraint::Length(1), // tabs
        Constraint::Min(8),    // tab content
        Constraint::Length(2), // footer
    ])
    .split(area);

    draw_header(f, rows[0], app, ui);
    draw_tabs(f, rows[1], ui);
    match ui.tab {
        Tab::Dashboard => dashboard::draw(f, rows[2], app, ui),
        Tab::Graphs => graphs::draw(f, rows[2], app, ui),
        Tab::Trip => trip::draw(f, rows[2], app, ui),
        Tab::Diag => diag::draw(f, rows[2], app, ui),
    }
    draw_footer(f, rows[3], app);

    if ui.help_open {
        help::draw(f, app, ui, area);
    }
    match &ui.popup {
        Some(Popup::Inspect(code)) => draw_inspect(f, app, *code, ui, area),
        Some(Popup::Scanner) => draw_scanner(f, area, ui),
        None => {}
    }
}

fn draw_header(f: &mut Frame, area: Rect, app: &App, ui: &UiState) {
    let warnings = app.warnings();
    let crit = app
        .channel_value(GaugeCode::Coolant)
        .map(|c| c >= app.cfg.warnings.coolant_high_c)
        .unwrap_or(false)
        || app
            .channel_value(GaugeCode::Rpm)
            .map(|r| r >= app.cfg.warnings.rpm_high as f32)
            .unwrap_or(false);
    let flash_on = crit && (ui.flash / 8).is_multiple_of(2);
    let base = if flash_on {
        Style::new().bg(Color::Red).fg(Color::White)
    } else {
        Style::new().bg(Color::Rgb(24, 24, 48)).fg(Color::White)
    };

    let cols = Layout::horizontal([Constraint::Min(40), Constraint::Length(60)]).split(area);

    let conn = match &app.conn {
        ConnState::Connected => Span::styled("● connected", Style::new().fg(Color::Green)),
        ConnState::Connecting => Span::styled("◌ connecting", Style::new().fg(Color::Yellow)),
        ConnState::Disconnected => Span::styled("○ offline", Style::new().fg(Color::Red)),
        ConnState::Reconnecting(n) => Span::styled(
            format!("◌ reconnecting {n}"),
            Style::new().fg(Color::Yellow),
        ),
    };
    let device = if !app.device_name.is_empty() {
        app.device_name.clone()
    } else if app.mock {
        "MOCK".into()
    } else {
        "—".into()
    };
    let left = Line::from(vec![
        Span::styled(" TOYOBD1-TUI ", Style::new().fg(Color::Yellow).bold()),
        Span::raw(" "),
        conn,
        Span::raw(format!(" {device} ")),
        Span::styled(
            format!("t={:.0}s frames={} ", app.t, app.telemetry.frames_seen),
            Style::new().fg(Color::DarkGray),
        ),
    ]);
    f.render_widget(Paragraph::new(left).style(base), cols[0]);

    let warn_line = if warnings.is_empty() {
        Line::from(Span::styled(
            "all systems nominal ",
            Style::new().fg(Color::Green),
        ))
    } else {
        Line::from(Span::styled(
            format!("⚠ {} ", warnings.join(" · ")),
            Style::new().fg(Color::Red).bold(),
        ))
    };
    f.render_widget(
        Paragraph::new(warn_line)
            .style(base)
            .alignment(Alignment::Right),
        cols[1],
    );
}

fn draw_tabs(f: &mut Frame, area: Rect, ui: &UiState) {
    let titles = Tab::ALL
        .iter()
        .map(|t| Line::from(t.title()))
        .collect::<Vec<_>>();
    let tabs = Tabs::new(titles)
        .select(ui.tab.index())
        .highlight_style(Style::new().fg(Color::Yellow).bold())
        .divider(Span::styled(" │ ", Style::new().fg(Color::DarkGray)));
    f.render_widget(tabs, area);
}

fn draw_footer(f: &mut Frame, area: Rect, app: &App) {
    let mut spans: Vec<Span> = Vec::new();
    if app.logger.is_some() {
        spans.push(Span::styled(
            format!(" ● REC {} rows ", app.logging_rows()),
            Style::new().fg(Color::Red).bold(),
        ));
    }
    let key = |k: &'static str, v: &'static str| {
        vec![
            Span::styled(format!(" {k}"), Style::new().fg(Color::Cyan)),
            Span::raw(format!(" {v} ")),
        ]
    };
    for (k, v) in [
        ("1-4/Tab", "tabs"),
        ("Enter", "inspect"),
        ("?", "help"),
        ("R", "record"),
        ("T", "trip reset"),
        ("s", "scan"),
        ("M", "mock"),
        ("q", "quit"),
    ] {
        spans.extend(key(k, v));
    }
    let status = Line::from(Span::styled(
        format!(" {}", app.status),
        Style::new().fg(Color::DarkGray),
    ));
    f.render_widget(Paragraph::new(vec![Line::from(spans), status]), area);
}

fn draw_inspect(f: &mut Frame, app: &App, code: GaugeCode, ui: &UiState, area: Rect) {
    let rect = centered(area, 76, 60);
    f.render_widget(Clear, rect);
    let p = dashboard::inspect_paragraph(app, code)
        .block(
            panel()
                .border_style(Style::new().fg(Color::Yellow))
                .title(" inspect sensor — ↑↓ scroll, Esc closes "),
        )
        .scroll((ui.inspect_scroll, 0));
    f.render_widget(p, rect);
}

fn draw_scanner(f: &mut Frame, area: Rect, ui: &UiState) {
    let rect = centered(area, 70, 60);
    f.render_widget(Clear, rect);
    let mut lines: Vec<Line> = Vec::new();
    match &ui.scanner {
        Some(s) if !s.devices.is_empty() => {
            for (i, (mac, name)) in s.devices.iter().enumerate() {
                let sel = i == s.selected;
                lines.push(Line::from(vec![
                    Span::styled(
                        if sel { "▸ " } else { "  " },
                        Style::new().fg(Color::Yellow).bold(),
                    ),
                    Span::styled(format!("{mac}  "), Style::new().fg(Color::White)),
                    Span::raw(name.clone()),
                ]));
            }
            lines.push(Line::from(""));
            lines.push(Line::from(Span::styled(
                " Enter = connect · Esc = close · RFCOMM channel from config ",
                Style::new().fg(Color::DarkGray),
            )));
        }
        _ => {
            lines.push(Line::from(" No paired Bluetooth devices found."));
            lines.push(Line::from(""));
            lines.push(Line::from(" Pair the adapter first, e.g.:"));
            for cmd in [
                " bluetoothctl scan on",
                " bluetoothctl pair AA:BB:CC:DD:EE:FF",
                " bluetoothctl trust AA:BB:CC:DD:EE:FF",
            ] {
                lines.push(Line::from(Span::styled(cmd, Style::new().fg(Color::Cyan))));
            }
            lines.push(Line::from(""));
            lines.push(Line::from(Span::styled(
                " Esc = close · or press M for mock mode ",
                Style::new().fg(Color::DarkGray),
            )));
        }
    }
    f.render_widget(
        Paragraph::new(lines).block(
            panel()
                .border_style(Style::new().fg(Color::Yellow))
                .title(" connect to adapter "),
        ),
        rect,
    );
}

// ---------------------------------------------------------------------------
// Key handling
// ---------------------------------------------------------------------------

pub fn handle_key(ui: &mut UiState, key: KeyEvent) -> Action {
    // popups capture input
    if let Some(popup) = &ui.popup {
        match popup {
            Popup::Inspect(_) => match key.code {
                KeyCode::Esc | KeyCode::Enter | KeyCode::Char('q') => ui.popup = None,
                KeyCode::Up | KeyCode::Char('k') => {
                    ui.inspect_scroll = ui.inspect_scroll.saturating_sub(1)
                }
                KeyCode::Down | KeyCode::Char('j') => {
                    ui.inspect_scroll = ui.inspect_scroll.saturating_add(1)
                }
                _ => {}
            },
            Popup::Scanner => match key.code {
                KeyCode::Esc | KeyCode::Char('s') => ui.popup = None,
                KeyCode::Up | KeyCode::Char('k') => {
                    if let Some(s) = ui.scanner.as_mut() {
                        s.selected = s.selected.saturating_sub(1);
                    }
                }
                KeyCode::Down | KeyCode::Char('j') => {
                    if let Some(s) = ui.scanner.as_mut()
                        && !s.devices.is_empty()
                    {
                        s.selected = (s.selected + 1).min(s.devices.len() - 1);
                    }
                }
                KeyCode::Enter => {
                    let mac = ui
                        .scanner
                        .as_ref()
                        .and_then(|s| s.devices.get(s.selected))
                        .map(|(m, _)| m.clone());
                    if let Some(mac) = mac {
                        ui.popup = None;
                        return Action::Connect(mac);
                    }
                }
                _ => {}
            },
        }
        return Action::None;
    }

    if ui.help_open {
        match key.code {
            KeyCode::Esc | KeyCode::F(1) | KeyCode::Char('?') => ui.help_open = false,
            KeyCode::Up => ui.help_scroll = ui.help_scroll.saturating_sub(1),
            KeyCode::Down => ui.help_scroll = ui.help_scroll.saturating_add(1),
            KeyCode::PageUp => ui.help_scroll = ui.help_scroll.saturating_sub(12),
            KeyCode::PageDown => ui.help_scroll = ui.help_scroll.saturating_add(12),
            KeyCode::Backspace => {
                ui.help_query.pop();
                ui.help_scroll = 0;
            }
            KeyCode::Char(c) => {
                ui.help_query.push(c);
                ui.help_scroll = 0;
            }
            _ => {}
        }
        return Action::None;
    }

    match key.code {
        KeyCode::Char('q') | KeyCode::Esc => return Action::Quit,
        KeyCode::Char('?') | KeyCode::F(1) => {
            ui.help_open = true;
            return Action::None;
        }
        KeyCode::Tab => {
            ui.tab = ui.tab.next();
            return Action::None;
        }
        KeyCode::BackTab => {
            ui.tab = ui.tab.prev();
            return Action::None;
        }
        KeyCode::Char(c @ '1'..='4') => {
            ui.tab = match c {
                '1' => Tab::Dashboard,
                '2' => Tab::Graphs,
                '3' => Tab::Trip,
                _ => Tab::Diag,
            };
            return Action::None;
        }
        KeyCode::Char('R') => return Action::ToggleRecording,
        KeyCode::Char('T') => return Action::ResetTrip,
        KeyCode::Char('i') => return Action::ImportReport,
        KeyCode::Char('s') => return Action::Scan,
        KeyCode::Char('M') => return Action::StartMock,
        _ => {}
    }

    match ui.tab {
        Tab::Dashboard => match key.code {
            KeyCode::Left | KeyCode::Up | KeyCode::Char('h') | KeyCode::Char('k') => {
                ui.selected = ui.selected.saturating_sub(1);
            }
            KeyCode::Right | KeyCode::Down | KeyCode::Char('l') | KeyCode::Char('j') => {
                ui.selected = (ui.selected + 1) % dashboard::CELLS.len();
            }
            KeyCode::Enter => {
                if let Some(code) = dashboard::CELLS.get(ui.selected) {
                    ui.popup = Some(Popup::Inspect(*code));
                    ui.inspect_scroll = 0;
                }
            }
            _ => {}
        },
        Tab::Graphs => match key.code {
            KeyCode::Up | KeyCode::Char('k') => ui.graph_index = ui.graph_index.saturating_sub(1),
            KeyCode::Down | KeyCode::Char('j') => {
                ui.graph_index = (ui.graph_index + 1).min(graphs::SERIES.len() - 1)
            }
            KeyCode::Char(' ') => {
                if let Some(v) = ui.graph_enabled.get_mut(ui.graph_index) {
                    *v = !*v;
                }
            }
            KeyCode::Char('a') => ui.graph_enabled.iter_mut().for_each(|v| *v = true),
            KeyCode::Char('n') => ui.graph_enabled.iter_mut().for_each(|v| *v = false),
            _ => {}
        },
        Tab::Diag => match key.code {
            KeyCode::Up | KeyCode::Char('k') => ui.diag_scroll = ui.diag_scroll.saturating_sub(1),
            KeyCode::Down | KeyCode::Char('j') => ui.diag_scroll = ui.diag_scroll.saturating_add(1),
            _ => {}
        },
        Tab::Trip => match key.code {
            KeyCode::Up | KeyCode::Char('k') => {
                ui.import_scroll = ui.import_scroll.saturating_sub(1)
            }
            KeyCode::Down | KeyCode::Char('j') => {
                ui.import_scroll = ui.import_scroll.saturating_add(1)
            }
            _ => {}
        },
    }
    Action::None
}

// ---------------------------------------------------------------------------
// Shared helpers
// ---------------------------------------------------------------------------

/// Centre a percentage-sized rect within `area` (for popups).
pub fn centered(area: Rect, pct_x: u16, pct_y: u16) -> Rect {
    let vert = Layout::vertical([
        Constraint::Percentage((100 - pct_y) / 2),
        Constraint::Percentage(pct_y),
        Constraint::Percentage((100 - pct_y) / 2),
    ])
    .split(area);
    Layout::horizontal([
        Constraint::Percentage((100 - pct_x) / 2),
        Constraint::Percentage(pct_x),
        Constraint::Percentage((100 - pct_x) / 2),
    ])
    .split(vert[1])[1]
}

/// Value formatting with units (respects the units config).
pub fn fmt_value(code: GaugeCode, cfg: &Config, value: f32) -> String {
    if value.is_nan() {
        return "—".into();
    }
    let units = &cfg.units;
    match code {
        GaugeCode::Rpm => format!("{value:.0} rpm"),
        GaugeCode::Speed => {
            if units.speed_mph {
                format!("{:.0} mph", value * 0.621_371_2)
            } else {
                format!("{value:.0} km/h")
            }
        }
        GaugeCode::Coolant => {
            if units.fahrenheit {
                format!("{:.0}°F", gauges::c_to_f(value))
            } else {
                format!("{value:.0}°C")
            }
        }
        GaugeCode::Injector => format!("{value:.2} ms"),
        GaugeCode::Ignition => format!("{value:+.1}°"),
        GaugeCode::Iac | GaugeCode::Tps => format!("{value:.0}%"),
        GaugeCode::Vaf => format!("{value:.1} {}", gauges::metering_unit(cfg.vehicle.metering)),
        GaugeCode::O2Bank1 | GaugeCode::O2Bank2 => format!("{value:+.0}%"),
        GaugeCode::Battery
        | GaugeCode::Ts
        | GaugeCode::Vf2
        | GaugeCode::Ab
        | GaugeCode::Vf1
        | GaugeCode::Tc => format!("{value:.2} V"),
        GaugeCode::Tt => format!("{value:.0}"),
        _ => format!("{value:.0}"),
    }
}

/// Fixed display bounds per channel (bars, charts, sparklines).
pub fn value_bounds(code: GaugeCode) -> (f32, f32) {
    match code {
        GaugeCode::Rpm => (0.0, 7000.0),
        GaugeCode::Speed => (0.0, 180.0),
        GaugeCode::Coolant => (0.0, 120.0),
        GaugeCode::Injector => (0.0, 10.0),
        GaugeCode::Ignition => (-20.0, 50.0),
        GaugeCode::Iac | GaugeCode::Tps => (0.0, 100.0),
        GaugeCode::Vaf => (0.0, 200.0),
        GaugeCode::O2Bank1 | GaugeCode::O2Bank2 => (-20.0, 20.0),
        GaugeCode::Vf1 | GaugeCode::Vf2 | GaugeCode::Ts | GaugeCode::Ab | GaugeCode::Tc => {
            (0.0, 5.0)
        }
        GaugeCode::Battery => (8.0, 16.0),
        _ => (0.0, 100.0),
    }
}

/// Bar ratio 0-1 for a channel value (NaN-safe — fresh channels read NaN).
pub fn bar_ratio(code: GaugeCode, value: f32) -> f64 {
    if value.is_nan() {
        return 0.0;
    }
    let (min, max) = value_bounds(code);
    (((value - min) / (max - min)).clamp(0.0, 1.0)) as f64
}

/// Gauge colour by state: green normal / yellow warn / red critical / grey stale.
pub fn cell_style(app: &App, code: GaugeCode, stale: bool) -> Style {
    if stale {
        return Style::new().fg(Color::DarkGray);
    }
    let v = app.channel_value(code).unwrap_or(f32::NAN);
    let w = &app.cfg.warnings;
    let crit = match code {
        GaugeCode::Coolant => v >= w.coolant_high_c,
        GaugeCode::Rpm => v >= w.rpm_high as f32,
        GaugeCode::Battery => v > 1.0 && v <= w.battery_low_v,
        _ => false,
    };
    let warn = match code {
        GaugeCode::Coolant => v >= w.coolant_high_c - 12.0,
        GaugeCode::Rpm => v >= w.rpm_high as f32 * 0.85,
        _ => false,
    };
    if crit {
        Style::new().fg(Color::Red).bold()
    } else if warn {
        Style::new().fg(Color::Yellow)
    } else {
        Style::new().fg(Color::Green)
    }
}

pub const KEYBINDS: &[(&str, &str)] = &[
    ("1-4 / Tab", "switch tabs"),
    ("↑↓ ←→ / hjkl", "move selection"),
    ("Enter", "inspect selected sensor"),
    ("? / F1", "field guide + help"),
    ("R", "toggle CSV recording"),
    ("T", "reset trip computer"),
    ("i", "import newest log → fuel report"),
    ("s", "scan paired Bluetooth devices"),
    ("M", "(re)start transport in mock mode"),
    ("a / n / space", "graphs: all / none / toggle series"),
    ("q / Esc", "quit (closes popups first)"),
];

pub fn keybind_lines() -> Vec<Line<'static>> {
    KEYBINDS
        .iter()
        .map(|(k, v)| {
            Line::from(vec![
                Span::styled(format!("  {k:<14}"), Style::new().fg(Color::Cyan)),
                Span::raw(v.to_string()),
            ])
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::{KeyEvent, KeyModifiers};

    fn key(c: KeyCode) -> KeyEvent {
        KeyEvent::new(c, KeyModifiers::NONE)
    }

    #[test]
    fn tab_cycles() {
        assert_eq!(Tab::Dashboard.next(), Tab::Graphs);
        assert_eq!(Tab::Diag.next(), Tab::Dashboard);
        assert_eq!(Tab::Dashboard.prev(), Tab::Diag);
    }

    #[test]
    fn esc_quits_and_digits_switch_tabs() {
        let mut ui = UiState::new();
        assert!(matches!(
            handle_key(&mut ui, key(KeyCode::Char('2'))),
            Action::None
        ));
        assert_eq!(ui.tab, Tab::Graphs);
        assert!(matches!(
            handle_key(&mut ui, key(KeyCode::Esc)),
            Action::Quit
        ));
    }

    #[test]
    fn help_search_flow() {
        let mut ui = UiState::new();
        assert!(matches!(
            handle_key(&mut ui, key(KeyCode::Char('?'))),
            Action::None
        ));
        assert!(ui.help_open);
        handle_key(&mut ui, key(KeyCode::Char('o')));
        handle_key(&mut ui, key(KeyCode::Char('2')));
        assert_eq!(ui.help_query, "o2");
        handle_key(&mut ui, key(KeyCode::Backspace));
        assert_eq!(ui.help_query, "o");
        handle_key(&mut ui, key(KeyCode::Esc));
        assert!(!ui.help_open);
    }

    #[test]
    fn recording_key_maps() {
        let mut ui = UiState::new();
        assert!(matches!(
            handle_key(&mut ui, key(KeyCode::Char('R'))),
            Action::ToggleRecording
        ));
    }

    #[test]
    fn fmt_values_render_units() {
        let cfg = Config::default();
        assert_eq!(fmt_value(GaugeCode::Rpm, &cfg, 850.0), "850 rpm");
        assert_eq!(fmt_value(GaugeCode::Coolant, &cfg, 88.4), "88°C");
        assert!(fmt_value(GaugeCode::Vf1, &cfg, 2.5).contains("V"));
        assert_eq!(fmt_value(GaugeCode::Rpm, &cfg, f32::NAN), "—");
    }

    #[test]
    fn bounds_and_ratios() {
        assert_eq!(bar_ratio(GaugeCode::Coolant, 60.0), 0.5);
        assert_eq!(bar_ratio(GaugeCode::Rpm, 99999.0), 1.0);
        assert_eq!(bar_ratio(GaugeCode::O2Bank1, 0.0), 0.5);
    }
}
