//! OpenTOYOBD1 — terminal diagnostics for Toyota OBD1 (ZF-ScanTools adapter).
//!
//! Run with `--mock` to play with the simulator (no car needed).

mod app;
mod config;
mod dtc;
mod guide;
mod log;
mod mock;
mod proto;
mod transport;
mod ui;

use clap::Parser;
use config::Config;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use app::{App, ConnState};
use transport::{MockTransport, RfcommTransport, Transport, TransportEvent};

#[derive(Parser)]
#[command(
    name = "opentoyobd1",
    version,
    about = "Toyota OBD1 diagnostics in your terminal (ZF-ScanTools adapter)",
    long_about = None
)]
struct Cli {
    /// Run against the built-in simulator — no adapter or car needed.
    #[arg(long)]
    mock: bool,
    /// Adapter Bluetooth MAC (AA:BB:CC:DD:EE:FF) — skips the interactive scanner.
    #[arg(long)]
    mac: Option<String>,
    /// RFCOMM channel override (SPP is usually 1).
    #[arg(long)]
    channel: Option<u8>,
    /// Config file (default: ~/.config/toyobd1-tui/config.toml).
    #[arg(long)]
    config: Option<std::path::PathBuf>,
    /// CSV log directory (default from config: ./logs).
    #[arg(long)]
    log_dir: Option<std::path::PathBuf>,
    /// Simulator random seed.
    #[arg(long, default_value_t = 42)]
    seed: u64,
}

fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();

    let mut cfg = match &cli.config {
        Some(p) => Config::load_from(p)?,
        None => Config::load().unwrap_or_default(),
    };
    if let Some(mac) = cli.mac.clone() {
        cfg.connection.device_mac = Some(mac);
    }
    if let Some(ch) = cli.channel {
        cfg.connection.rfcomm_channel = ch;
    }
    if let Some(d) = cli.log_dir.clone() {
        cfg.logging.directory = d;
    }

    let mut app = App::new(cfg, cli.mock);
    let mut ui = ui::UiState::new();
    let mut transport: Option<Box<dyn Transport>> = None;
    let mut events: Option<Receiver<TransportEvent>> = None;

    if cli.mock {
        start_mock(&mut app, &mut transport, &mut events, cli.seed);
    } else if let Some(mac) = app.cfg.connection.device_mac.clone() {
        start_real(&mut app, &mut transport, &mut events, &mac);
    } else {
        app.status = "no adapter configured — press s to scan, or M for mock mode".into();
    }

    let mut terminal = ratatui::init();
    let result = run(
        &mut terminal,
        &mut app,
        &mut ui,
        &mut transport,
        &mut events,
        cli.seed,
    );
    ratatui::restore();
    result
}

fn start_mock(
    app: &mut App,
    transport: &mut Option<Box<dyn Transport>>,
    events: &mut Option<Receiver<TransportEvent>>,
    seed: u64,
) {
    let mut t = MockTransport::new(seed);
    let name = t.name();
    app.conn = ConnState::Connecting;
    match t.start() {
        Ok(rx) => {
            *events = Some(rx);
            *transport = Some(Box::new(t));
            app.mock = true;
            app.device_name = name;
            app.status = "mock adapter started — buckle up".into();
        }
        Err(e) => {
            app.conn = ConnState::Disconnected;
            app.status = format!("mock start failed: {e}");
        }
    }
}

fn start_real(
    app: &mut App,
    transport: &mut Option<Box<dyn Transport>>,
    events: &mut Option<Receiver<TransportEvent>>,
    mac: &str,
) {
    let ch = app.cfg.connection.rfcomm_channel;
    app.conn = ConnState::Connecting;
    match RfcommTransport::connect(mac, ch) {
        Ok(mut t) => {
            let name = t.name();
            match t.start() {
                Ok(rx) => {
                    *events = Some(rx);
                    *transport = Some(Box::new(t));
                    app.mock = false;
                    app.device_name = name;
                    app.status = format!("connecting to {mac}…");
                }
                Err(e) => {
                    app.conn = ConnState::Disconnected;
                    app.status = format!("start {mac}: {e}");
                }
            }
        }
        Err(e) => {
            app.conn = ConnState::Disconnected;
            app.status = format!("connect {mac}: {e}");
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn run(
    terminal: &mut ratatui::DefaultTerminal,
    app: &mut App,
    ui: &mut ui::UiState,
    transport: &mut Option<Box<dyn Transport>>,
    events: &mut Option<Receiver<TransportEvent>>,
    seed: u64,
) -> anyhow::Result<()> {
    let mut last = Instant::now();
    let mut overheat_latch = false;
    let mut reconnect_attempts: u8 = 0;
    let mut last_reconnect = Instant::now()
        .checked_sub(Duration::from_secs(60))
        .unwrap_or_else(Instant::now);

    loop {
        // 1. transport events → app
        if let Some(rx) = events.as_ref() {
            while let Ok(ev) = rx.try_recv() {
                app.on_transport(ev);
            }
        }

        // 1b. auto-reconnect for real transports
        if app.conn == ConnState::Connected {
            reconnect_attempts = 0;
        } else if !app.mock
            && app.cfg.connection.auto_reconnect
            && app.conn == ConnState::Disconnected
            && !app.device_name.is_empty()
            && reconnect_attempts < app.cfg.connection.reconnect_attempts
            && last_reconnect.elapsed() > Duration::from_secs(3)
        {
            reconnect_attempts += 1;
            last_reconnect = Instant::now();
            app.conn = ConnState::Reconnecting(reconnect_attempts);
            app.status = format!(
                "reconnecting… ({}/{})",
                reconnect_attempts, app.cfg.connection.reconnect_attempts
            );
            let mac = app.device_name.clone();
            start_real(app, transport, events, &mac);
        }

        // 2. tick
        let now = Instant::now();
        let dt = (now - last).as_secs_f64().clamp(0.001, 1.0);
        last = now;
        app.tick(dt);
        ui.flash = ui.flash.wrapping_add(1);

        // 3. keep-alive ping
        if let Some(ping) = app.take_ping()
            && let Some(t) = transport.as_mut()
        {
            let _ = t.send(&ping);
        }

        // 4. terminal bell on overheat crossing (plus visual flash in header)
        let crit = app
            .channel_value(proto::opcodes::GaugeCode::Coolant)
            .map(|c| c >= app.cfg.warnings.coolant_high_c)
            .unwrap_or(false);
        if crit && !overheat_latch {
            ui.beep = true;
            overheat_latch = true;
        } else if !crit {
            overheat_latch = false;
        }
        if std::mem::take(&mut ui.beep) {
            use std::io::Write;
            let _ = std::io::stdout().write_all(b"\x07");
            let _ = std::io::stdout().flush();
        }

        // 5. draw
        terminal.draw(|f| ui::draw(f, app, ui))?;

        // 6. input
        if crossterm::event::poll(Duration::from_millis(100))?
            && let crossterm::event::Event::Key(k) = crossterm::event::read()?
            && matches!(
                k.kind,
                crossterm::event::KeyEventKind::Press | crossterm::event::KeyEventKind::Repeat
            )
        {
            match ui::handle_key(ui, k) {
                ui::Action::Quit => break,
                ui::Action::ToggleRecording => {
                    if app.logger.is_some() {
                        match app.stop_logging() {
                            Ok(_) => app.status = "recording stopped".into(),
                            Err(e) => app.status = format!("log: {e}"),
                        }
                    } else {
                        match app.start_logging() {
                            Ok(_) => {
                                let path = app
                                    .logger
                                    .as_ref()
                                    .map(|l| l.path.display().to_string())
                                    .unwrap_or_else(|| {
                                        app.cfg.logging.directory.display().to_string()
                                    });
                                app.status = format!("recording → {path}");
                            }
                            Err(e) => app.status = format!("log: {e}"),
                        }
                    }
                }
                ui::Action::ResetTrip => {
                    app.trip.reset(app.t);
                    app.status = "trip reset".into();
                }
                ui::Action::ImportReport => {
                    match ui::trip::latest_log(&app.cfg.logging.directory) {
                        Some(p) => match ui::trip::fuel_report(&p, &app.cfg.vehicle) {
                            Ok(report) => {
                                app.status = format!("imported {}", p.display());
                                ui.import_report = Some(report);
                            }
                            Err(e) => app.status = format!("import failed: {e}"),
                        },
                        None => app.status = "no OBD1_*.csv logs found in log folder".into(),
                    }
                }
                ui::Action::Scan => {
                    let devices = transport::scan_paired_devices();
                    app.status = if devices.is_empty() {
                        "no paired devices — use bluetoothctl first".into()
                    } else {
                        format!("{} paired device(s)", devices.len())
                    };
                    ui.scanner = Some(ui::ScannerState {
                        devices,
                        selected: 0,
                    });
                    ui.popup = Some(ui::Popup::Scanner);
                }
                ui::Action::StartMock => {
                    start_mock(app, transport, events, seed);
                }
                ui::Action::Connect(mac) => {
                    start_real(app, transport, events, &mac);
                }
                ui::Action::None => {}
            }
        }
    }

    if app.logger.is_some() {
        let _ = app.stop_logging();
    }
    Ok(())
}
