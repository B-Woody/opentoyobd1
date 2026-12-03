//! TUI layer — tabs, layout, key handling, popups, shared formatting.

pub mod art;
pub mod dashboard;
pub mod diag;
pub mod graphs;
pub mod help;
pub mod trip;
pub mod van;

pub use art::panel;

use crate::app::{App, ConnState, STALE_AFTER_S};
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
        Span::styled(" OpenTOYOBD1 ", Style::new().fg(Color::Yellow).bold()),
        Span::raw(" "),
        conn,
        Span::raw(format!(" {device} ")),
        Span::styled(
            format!("t={:.0}s frames={} ", app.t, app.telemetry.frames_seen),
            Style::new().fg(Color::DarkGray),
        ),
    ]);
    let warn_line = if warnings.is_empty() {
        if app
            .telemetry
            .channels
            .values()
            .any(|ch| ch.fresh(app.t, STALE_AFTER_S) && ch.value.is_finite())
        {
            Line::styled("no active warnings ", Style::new().fg(Color::Green))
        } else {
            Line::styled("no current telemetry ", Style::new().fg(Color::DarkGray))
        }
    } else {
        Line::from(Span::styled(
            format!("⚠ {} ", warnings.join(" · ")),
            Style::new()
                .fg(if flash_on { Color::White } else { Color::Red })
                .bold(),
        ))
    };
    let cols = Layout::horizontal([
        Constraint::Min(40),
        Constraint::Length(warn_line.width() as u16),
    ])
    .split(area);
    f.render_widget(Paragraph::new(left).style(base), cols[0]);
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
    let hints = [
        ("1-4/Tab", "tabs"),
        ("Enter", "inspect"),
        ("?", "help"),
        ("R", "record"),
        ("T", "trip reset"),
        ("s", "scan"),
        ("M", "mock"),
        ("q", "quit"),
    ];
    let mut room = usize::from(area.width).saturating_sub(spans.iter().map(Span::width).sum());
    let roomy_width: usize = hints.iter().map(|(k, v)| k.len() + v.len() + 3).sum();
    let pad = if roomy_width <= room { " " } else { "" };
    for (k, v) in hints {
        let width = k.len() + v.len() + 2 + pad.len();
        let reserve = if k == "q" {
            0
        } else {
            " q quit".len() + pad.len()
        };
        if width + reserve <= room {
            spans.push(Span::styled(format!(" {k}"), Style::new().fg(Color::Cyan)));
            spans.push(Span::raw(format!(" {v}{pad}")));
            room -= width;
        }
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
    use ratatui::{Terminal, backend::TestBackend, buffer::Buffer};

    fn render<'a>(terminal: &'a mut Terminal<TestBackend>, app: &App, ui: &UiState) -> &'a Buffer {
        terminal.draw(|f| draw(f, app, ui)).unwrap();
        terminal.backend().buffer()
    }

    fn cells(buf: &Buffer, x: u16, y: u16, width: u16) -> String {
        (x..x + width).map(|col| buf[(col, y)].symbol()).collect()
    }

    fn screen_rows(buf: &Buffer) -> Vec<String> {
        (0..buf.area.height)
            .map(|y| cells(buf, 0, y, buf.area.width))
            .collect()
    }

    fn assert_banner(buf: &Buffer, x: u16, y: u16, expected: &[&str]) {
        let rows: Vec<_> = expected
            .iter()
            .enumerate()
            .map(|(i, row)| cells(buf, x, y + i as u16, Line::raw(*row).width() as u16))
            .collect();
        assert_eq!(rows, expected, "banner at ({x},{y}) on {:?}", buf.area);
    }

    #[test]
    fn help_banner_preserves_every_rendered_row_on_resize() {
        let app = App::new(Config::default(), true);
        let ui = UiState {
            help_open: true,
            ..UiState::default()
        };
        let mut terminal = Terminal::new(TestBackend::new(118, 40)).unwrap();
        for (width, height, banner) in [
            (118, 40, art::FIGLET_TOYOBD1.as_slice()),
            (103, 32, art::FIGLET_TOYOBD1.as_slice()), // 91 inner columns
            (102, 32, art::FIGLET_SMALL.as_slice()),
            (80, 24, art::FIGLET_SMALL.as_slice()),
            (60, 24, art::FIGLET_SMALL.as_slice()), // 52 inner columns
            (59, 24, &["OpenTOYOBD1"]),
            (48, 24, &["OpenTOYOBD1"]),
            (118, 40, art::FIGLET_TOYOBD1.as_slice()),
        ] {
            terminal.backend_mut().resize(width, height);
            let buf = render(&mut terminal, &app, &ui);
            let inner = panel().inner(centered(buf.area, 90, 85));
            assert_banner(buf, inner.x, inner.y + 2, banner);
        }
    }

    #[test]
    fn dashboard_banner_fits_beside_the_van_on_resize() {
        let app = App::new(Config::default(), true);
        let ui = UiState::default();
        let mut terminal = Terminal::new(TestBackend::new(118, 40)).unwrap();
        for (width, height, banner) in [
            (118, 40, art::FIGLET_SMALL.as_slice()),
            (80, 24, &["OpenTOYOBD1"]),
            (62, 24, &["         "]), // less than a full name beside the van
            (105, 40, art::FIGLET_SMALL.as_slice()), // exact fit inside both borders
            (104, 40, &["OpenTOYOBD1"]),
            (118, 40, art::FIGLET_SMALL.as_slice()),
        ] {
            terminal.backend_mut().resize(width, height);
            let buf = render(&mut terminal, &app, &ui);

            // First window row, after the border, 48-cell canvas and three-cell gutter.
            assert_banner(buf, 52, 4, banner);
            for (y, row) in banner.iter().enumerate() {
                if let Some(x) = row.chars().position(|c| c != ' ') {
                    assert!(
                        matches!(buf[(52 + x as u16, 4 + y as u16)].fg, Color::Rgb(..)),
                        "dashboard wordmark lost its tint on row {y}"
                    );
                }
            }
        }
    }

    #[test]
    fn dashboard_keeps_live_gauges_and_whole_van_at_common_heights() {
        let mut app = App::new(Config::default(), true);
        for (i, code) in dashboard::CELLS.iter().enumerate() {
            let ch = app.telemetry.channels.get_mut(code).unwrap();
            ch.value = 50.0 + i as f32;
            ch.last_seen = app.t;
            ch.history.push_back(ch.value);
        }
        app.van_phase = 1.0; // moving, suspension up one row
        let ui = UiState::default();
        let mut terminal = Terminal::new(TestBackend::new(118, 40)).unwrap();
        for (width, height) in [(118, 40), (80, 24), (118, 40)] {
            terminal.backend_mut().resize(width, height);
            let buf = render(&mut terminal, &app, &ui);
            let rows = screen_rows(buf);
            let grid = rows.iter().position(|r| r.contains("▶ RPM")).unwrap();
            let gauges = rows[grid..].join("\n");
            let missing: Vec<_> = dashboard::CELLS
                .iter()
                .filter_map(|code| {
                    let ch = &app.telemetry.channels[code];
                    let value = fmt_value(*code, &app.cfg, ch.value);
                    (!gauges.contains(&value)).then_some((ch.name, value))
                })
                .collect();
            assert!(
                missing.is_empty(),
                "hidden readings on {width}×{height}: {missing:?}"
            );
            let van = rows[..grid].join("\n");
            assert!(
                van.contains("▀▀▀▀") && van.contains("ECT"),
                "clipped van or vitals"
            );
            let sparks = rows
                .iter()
                .position(|r| r.contains("RPM") && r.contains("VF1"))
                .unwrap();
            assert!(rows[sparks + 1].contains('█'), "empty sparkline panel");
        }
    }

    #[test]
    fn diagnostics_labels_the_code_table_and_time_since_receipt() {
        use crate::app::CelEvent;
        let mut app = App::new(Config::default(), true);
        app.t = 40.0;
        app.cel_log.extend([
            CelEvent {
                t: 30.0,
                early: true,
                code: 12,
            },
            CelEvent {
                t: 38.0,
                early: false,
                code: 12,
            },
        ]);
        let ui = UiState {
            tab: Tab::Diag,
            ..UiState::default()
        };
        for (width, height) in [(80, 24), (118, 40)] {
            let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
            let buf = render(&mut terminal, &app, &ui);
            let rows = screen_rows(buf);
            for (label, time) in [
                ("table", "received"),
                ("early", "10s ago"),
                ("standard", "2s ago"),
            ] {
                assert!(
                    rows.iter()
                        .any(|row| row.contains(label) && row.contains(time)),
                    "missing {label} / {time} on {width}×{height}:\n{}",
                    rows.join("\n")
                );
            }
        }
    }

    #[test]
    fn diagnostics_decodes_only_sampled_status_bytes() {
        let mut app = App::new(Config::default(), true);
        let ui = UiState {
            tab: Tab::Diag,
            ..UiState::default()
        };
        let mut terminal = Terminal::new(TestBackend::new(118, 40)).unwrap();
        let screen =
            |app: &App, t: &mut Terminal<TestBackend>| screen_rows(render(t, app, &ui)).join("\n");
        let cold = screen(&app, &mut terminal);
        assert!(
            cold.contains("BS1=—  BS2=—"),
            "unseen status bytes must not be zero"
        );
        assert!(!cold.contains("LEAN") && !cold.contains("CLOSED"));

        let ch = app.telemetry.channels.get_mut(&GaugeCode::Bs2).unwrap();
        ch.raw = 0; // a real zero is a valid sample, including its active-low A/C bit
        ch.value = 0.0;
        ch.last_seen = app.t;
        let partial = screen(&app, &mut terminal);
        assert!(partial.contains("BS1=—  BS2=0b00000000"));
        assert!(
            partial
                .lines()
                .any(|l| l.contains("A/C  request") && l.contains("ON"))
        );
        assert!(!partial.contains("CLOSED"));
        app.t += 4.0;
        assert!(screen(&app, &mut terminal).contains("BS1=—  BS2=—"));
    }

    #[test]
    fn ecd_diesel_diagnostics_use_the_1kz_te_tables() {
        use crate::app::CelEvent;
        use crate::config::EcuFamily;
        let mut cfg = Config::default();
        cfg.vehicle.ecu = EcuFamily::EcdDiesel;
        let mut app = App::new(cfg, true);
        app.t = 10.0;
        app.cel_log.push_back(CelEvent {
            t: 9.0,
            early: false,
            code: 32,
        });
        // status bytes from the real HiAce 1KZ-TE idle capture (type1 VAN_FRAME)
        for (code, raw) in [(GaugeCode::Bs1, 0x00_u16), (GaugeCode::Bs2, 0x8a)] {
            let ch = app.telemetry.channels.get_mut(&code).unwrap();
            ch.raw = raw;
            ch.value = f32::from(raw);
            ch.last_seen = app.t;
        }
        let ui = UiState {
            tab: Tab::Diag,
            ..UiState::default()
        };
        let mut terminal = Terminal::new(TestBackend::new(118, 40)).unwrap();
        let screen = screen_rows(render(&mut terminal, &app, &ui)).join("\n");
        assert!(screen.contains("Correction resistor"), "{screen}");
        assert!(screen.contains("ECD"), "{screen}");
        assert!(!screen.contains("Airflow meter"), "{screen}");
        assert!(screen.contains("correction flags"), "{screen}");
        assert!(screen.contains("GLOW"), "{screen}");
        // petrol-only labels are gone for a diesel
        for petrol in ["CLOSED", "OPEN", "LEAN", "RICH", "knock"] {
            assert!(
                !screen.contains(petrol),
                "petrol label {petrol:?} shown:\n{screen}"
            );
        }
    }

    #[test]
    fn compact_header_preserves_counters_and_readable_alarm_text() {
        let mut app = App::new(Config::default(), true);
        let ui = UiState::default();
        let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
        let cold = cells(render(&mut terminal, &app, &ui), 0, 0, 80);
        assert!(
            cold.contains("frames=0") && cold.contains("no current telemetry"),
            "{cold:?}"
        );
        let ch = app.telemetry.channels.get_mut(&GaugeCode::Coolant).unwrap();
        ch.value = app.cfg.warnings.coolant_high_c;
        ch.last_seen = app.t;
        let buf = render(&mut terminal, &app, &ui);
        let x = (0..80).find(|x| buf[(*x, 0)].symbol() == "⚠").unwrap();
        let alarm = &buf[(x, 0)];
        assert_ne!(alarm.fg, alarm.bg, "invisible alarm during red flash");
    }

    #[test]
    fn compact_footer_keeps_the_quit_hint() {
        let app = App::new(Config::default(), true);
        let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
        let buf = render(&mut terminal, &app, &UiState::default());
        let hints = cells(buf, 0, 22, 80);
        assert!(
            hints.contains("? help") && hints.contains("q quit"),
            "{hints:?}"
        );
    }

    #[test]
    fn compact_help_shows_the_filtered_sensor_without_scrolling() {
        let app = App::new(Config::default(), true);
        let ui = UiState {
            help_open: true,
            help_query: "Injector Pulse Width".into(),
            ..UiState::default()
        };
        let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
        let rows = screen_rows(render(&mut terminal, &app, &ui));
        assert!(
            rows.iter().any(|r| r.contains("▌ Injector Pulse Width")),
            "search result hidden below the banner and keys"
        );
    }

    #[test]
    fn compact_diagnostics_keeps_both_status_banks_visible() {
        let mut app = App::new(Config::default(), true);
        for code in [GaugeCode::Bs1, GaugeCode::Bs2] {
            let ch = app.telemetry.channels.get_mut(&code).unwrap();
            ch.value = 0.0;
            ch.last_seen = app.t;
        }
        let ui = UiState {
            tab: Tab::Diag,
            ..UiState::default()
        };
        let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
        let rows = screen_rows(render(&mut terminal, &app, &ui));
        assert!(
            rows.iter()
                .any(|r| r.contains("A/C  request") && r.contains("ON"))
        );
        assert!(
            rows.iter()
                .any(|r| r.contains("O2FB O2 bank-2 feedback") && r.contains("off"))
        );
    }

    #[test]
    fn dashboard_duty_requires_both_live_samples() {
        use crate::proto::frame::encode_frame;
        let mut app = App::new(Config::default(), true);
        app.cfg.vehicle.injector_duty_display = true;
        let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
        let mut injector = |app: &App| {
            screen_rows(render(&mut terminal, app, &UiState::default()))
                .into_iter()
                .find(|r| r.contains("Injector"))
                .unwrap()
        };
        assert!(injector(&app).contains("Injector —"));
        app.feed(&encode_frame(&[66, 16])); // 2 ms pulse, no RPM yet
        assert!(injector(&app).contains("Injector —"));
        app.feed(&encode_frame(&[69, 80])); // 2,000 rpm
        assert!(injector(&app).contains("Injector 3.3% duty"));
        app.feed(&encode_frame(&[69, 3])); // measured engine-stopped sentinel
        assert!(injector(&app).contains("Injector 0.0% duty"));
    }

    #[test]
    fn inspect_and_graph_legend_only_label_current_readings_as_live() {
        use crate::proto::frame::encode_frame;
        let mut app = App::new(Config::default(), true);
        app.feed(&encode_frame(&[69, 80]));
        let mut terminal = Terminal::new(TestBackend::new(118, 40)).unwrap();
        for (time, expected) in [(0.0, "2000 rpm"), (STALE_AFTER_S + 1.0, "—")] {
            app.t = time;
            for (ui, marker) in [
                (
                    UiState {
                        popup: Some(Popup::Inspect(GaugeCode::Rpm)),
                        ..UiState::default()
                    },
                    "live: ",
                ),
                (
                    UiState {
                        tab: Tab::Graphs,
                        ..UiState::default()
                    },
                    "▶[x] RPM",
                ),
            ] {
                let row = screen_rows(render(&mut terminal, &app, &ui))
                    .into_iter()
                    .find(|r| r.contains(marker))
                    .unwrap();
                let reading = row.split_once(marker).unwrap().1.trim_start();
                assert!(
                    reading.starts_with(expected),
                    "{marker} at {time}s: {reading:?}"
                );
            }
        }
    }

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
