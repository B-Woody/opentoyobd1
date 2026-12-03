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
#[cfg(test)]
mod testutil;
mod transport;
mod ui;

use anyhow::Context;
use clap::Parser;
use config::{Config, Protocol};
use std::sync::mpsc::{Receiver, TryRecvError};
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
    /// Reader protocol: auto (default), native, or type1 (OBD1READ 13-byte stream).
    #[arg(long)]
    protocol: Option<String>,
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
        None => Config::load()?,
    };
    if let Some(mac) = cli.mac.clone() {
        cfg.connection.device_mac = Some(mac);
    }
    if let Some(p) = cli.protocol.as_deref() {
        cfg.connection.protocol = match p {
            "auto" => Protocol::Auto,
            "native" => Protocol::Native,
            "type1" => Protocol::Type1,
            other => {
                return Err(anyhow::anyhow!(
                    "unknown --protocol `{other}` (expected auto, native or type1)"
                ));
            }
        };
    }
    if let Some(ch) = cli.channel {
        cfg.connection.rfcomm_channel = ch;
    }
    if let Some(d) = cli.log_dir.clone() {
        cfg.logging.directory = d;
    }
    if !cli.mock {
        check_real_protocol(cfg.connection.protocol)?;
    }

    let mut app = App::new(cfg, cli.mock);
    let mut ui = ui::UiState::new();
    let mut link = Link::default();

    if cli.mock {
        link.start_mock(&mut app, cli.seed);
    } else if let Some(mac) = app.cfg.connection.device_mac.clone() {
        link.start_real(&mut app, &mac, RfcommTransport::connect);
    } else {
        app.status = "no adapter configured — press s to scan, or M for mock mode".into();
    }

    let mut terminal = ratatui::init();
    let result = run(&mut terminal, &mut app, &mut ui, &mut link, cli.seed);
    ratatui::restore();
    // Try to finish the CSV even when terminal drawing/input returned an error.
    let log_result = app.stop_logging().context("could not finish CSV recording");
    result.and(log_result)
}

/// Keep the writer and event receiver together: queued events belong to exactly
/// one socket. Keep the selected address independently of the UI's device label.
#[derive(Default)]
struct Link {
    live: Option<(Box<dyn Transport>, Receiver<TransportEvent>)>,
    target: Option<String>,
    attempts: u8,
    retry_at: Option<Instant>,
}

const RETRY_DELAY: Duration = Duration::from_secs(3);

impl Link {
    fn replace_source(&mut self, app: &mut App) {
        if self.live.take().is_some() {
            app.on_transport(TransportEvent::Disconnected("source changed".into()));
        }
        *self = Self::default();
    }

    fn attach(&mut self, mut t: impl Transport + 'static) -> std::io::Result<()> {
        let events = t.start()?;
        self.live = Some((Box::new(t), events));
        Ok(())
    }

    fn start_mock(&mut self, app: &mut App, seed: u64) {
        self.replace_source(app);
        let t = MockTransport::new(seed);
        app.mock = true;
        app.conn = ConnState::Connecting;
        match self.attach(t) {
            Ok(()) => app.status = "mock adapter started — buckle up".into(),
            Err(e) => app.on_transport(TransportEvent::Disconnected(format!("mock start: {e}"))),
        }
    }

    fn start_real<T: Transport + 'static>(
        &mut self,
        app: &mut App,
        mac: &str,
        connect: impl FnOnce(&str, u8) -> std::io::Result<T>,
    ) {
        self.replace_source(app);
        app.mock = false;
        app.conn = ConnState::Connecting;
        if let Err(e) = check_real_protocol(app.cfg.connection.protocol) {
            app.on_transport(TransportEvent::Disconnected(e.to_string()));
            return;
        }
        // Remember the chosen address before the first attempt, even if it fails.
        self.target = Some(mac.to_owned());
        self.open_real(app, connect);
    }

    fn open_real<T: Transport + 'static>(
        &mut self,
        app: &mut App,
        connect: impl FnOnce(&str, u8) -> std::io::Result<T>,
    ) {
        let Some(mac) = self.target.as_deref() else {
            return;
        };
        let result = connect(mac, app.cfg.connection.rfcomm_channel);
        let status = match app.conn {
            ConnState::Reconnecting(n) => format!(
                "reconnect {mac} ({n}/{})",
                app.cfg.connection.reconnect_attempts
            ),
            _ => format!("connect {mac}"),
        };
        match result.and_then(|t| self.attach(t)) {
            Ok(()) => app.status = format!("{status}…"),
            Err(e) => {
                if e.kind() == std::io::ErrorKind::InvalidInput {
                    self.target = None; // A malformed address won't improve with retries.
                }
                app.on_transport(TransportEvent::Disconnected(format!("{status}: {e}")));
            }
        }
    }

    fn drain_events(&mut self, app: &mut App) {
        // One batch per UI iteration; a busy reader must not starve input.
        for _ in 0..transport::EVENT_BATCH {
            let Some((_, rx)) = &self.live else { break };
            let ev = match rx.try_recv() {
                Ok(ev) => ev,
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    TransportEvent::Disconnected("reader stopped".into())
                }
            };
            if matches!(ev, TransportEvent::Disconnected(_)) {
                self.live = None;
            }
            app.on_transport(ev);
        }
    }

    fn maybe_reconnect<T: Transport + 'static>(
        &mut self,
        app: &mut App,
        now: Instant,
        connect: impl FnOnce(&str, u8) -> std::io::Result<T>,
    ) {
        if app.conn == ConnState::Connected {
            self.attempts = 0;
            self.retry_at = None;
            return;
        }
        if self.target.is_none()
            || app.conn != ConnState::Disconnected
            || !app.cfg.connection.auto_reconnect
            || self.attempts >= app.cfg.connection.reconnect_attempts
        {
            return;
        }
        if now < *self.retry_at.get_or_insert(now + RETRY_DELAY) {
            return;
        }
        self.attempts += 1;
        self.retry_at = None;
        app.conn = ConnState::Reconnecting(self.attempts);
        self.open_real(app, connect);
    }

    fn send_ping(&mut self, app: &mut App) {
        if let Some(ping) = app.take_ping()
            && let Some((t, _)) = self.live.as_mut()
            && let Err(e) = t.send(&ping)
        {
            self.live = None;
            app.on_transport(TransportEvent::Disconnected(format!("PING: {e}")));
        }
    }
}

fn check_real_protocol(protocol: Protocol) -> std::io::Result<()> {
    match protocol {
        Protocol::Auto | Protocol::Native | Protocol::Type1 => Ok(()),
        Protocol::Elm327 => Err(std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            "connection.protocol = elm327 is not supported; this client reads native framed adapters and the type-1 OBD1READ stream",
        )),
    }
}

fn run(
    terminal: &mut ratatui::DefaultTerminal,
    app: &mut App,
    ui: &mut ui::UiState,
    link: &mut Link,
    seed: u64,
) -> anyhow::Result<()> {
    let mut last = Instant::now();
    let mut overheat_latch = false;

    loop {
        let now = Instant::now();
        // Age cached gauges before accepting this turn's samples. A real pause
        // must remain a gap for trip, logging, warnings and reconnect timers.
        app.tick(now.duration_since(last).as_secs_f64());
        last = now;
        link.drain_events(app);
        link.maybe_reconnect(app, now, RfcommTransport::connect);
        ui.flash = ui.flash.wrapping_add(1);

        // 3. keep-alive ping
        link.send_ping(app);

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
                    link.start_mock(app, seed);
                }
                ui::Action::Connect(mac) => {
                    link.start_real(app, &mac, RfcommTransport::connect);
                }
                ui::Action::None => {}
            }
        }
    }

    Ok(())
}

#[cfg(test)]
mod connection_tests {
    use super::*;

    use std::{io, sync::mpsc};

    struct Fixture(Option<Receiver<TransportEvent>>);

    impl Transport for Fixture {
        fn start(&mut self) -> io::Result<Receiver<TransportEvent>> {
            Ok(self.0.take().unwrap())
        }
        fn send(&mut self, _: &[u8]) -> io::Result<()> {
            Err(io::ErrorKind::BrokenPipe.into())
        }
    }

    fn connected_fixture() -> (App, Link, mpsc::Sender<TransportEvent>) {
        let mut app = App::new(Config::default(), false);
        let mut link = Link::default();
        let (tx, rx) = mpsc::channel();
        let t = Fixture(Some(rx));
        tx.send(TransportEvent::Connected("label, not address".into()))
            .unwrap();
        link.start_real(&mut app, "selected address", |_, _| Ok(t));
        link.drain_events(&mut app);
        assert_eq!(app.conn, ConnState::Connected);
        (app, link, tx)
    }

    #[test]
    fn first_connect_failure_retries_selected_address_with_delay_and_budget() {
        let mut app = App::new(Config::default(), false);
        app.cfg.connection.reconnect_attempts = 2;
        app.cfg.connection.rfcomm_channel = 7;
        let mut link = Link::default();
        let mut calls = Vec::new();
        let mut offline = |mac: &str, channel| -> io::Result<Fixture> {
            calls.push((mac.to_owned(), channel));
            Err(io::ErrorKind::ConnectionRefused.into())
        };
        link.start_real(&mut app, "selected address", &mut offline);
        assert_eq!(app.conn, ConnState::Disconnected);
        app.device_name = "unrelated display name".into();
        let mut now = Instant::now();
        app.cfg.connection.auto_reconnect = false;
        link.maybe_reconnect(&mut app, now, &mut offline);
        now += RETRY_DELAY;
        link.maybe_reconnect(&mut app, now, &mut offline);
        assert_eq!(link.attempts, 0);
        app.cfg.connection.auto_reconnect = true;
        for attempt in 1..=2 {
            link.maybe_reconnect(&mut app, now, &mut offline);
            link.maybe_reconnect(
                &mut app,
                now + RETRY_DELAY - Duration::from_millis(1),
                &mut offline,
            );
            assert_eq!(link.attempts, attempt - 1);
            now += RETRY_DELAY;
            link.maybe_reconnect(&mut app, now, &mut offline);
            assert_eq!(link.attempts, attempt);
            assert!(
                app.status.contains(&format!("{attempt}/2")),
                "{}",
                app.status
            );
        }
        link.maybe_reconnect(&mut app, now + RETRY_DELAY * 2, &mut offline);
        assert_eq!(calls, vec![("selected address".to_owned(), 7); 3]);
        link.start_mock(&mut app, 1);
        assert!(link.target.is_none());
        assert_eq!(link.attempts, 0);
    }

    #[test]
    fn stream_burst_yields_to_ui_without_losing_frames() {
        let (mut app, mut link, tx) = connected_fixture();
        let burst = 256;
        for _ in 0..burst {
            tx.send(TransportEvent::bytes(proto::frame::encode_frame(&[12, 0])))
                .unwrap();
        }
        link.drain_events(&mut app);
        assert!(
            (1..burst).contains(&app.telemetry.frames_seen),
            "one UI tick drained the entire burst"
        );
        for _ in 0..burst {
            if app.telemetry.frames_seen == burst {
                break;
            }
            link.drain_events(&mut app);
        }
        assert_eq!(app.telemetry.frames_seen, burst);
    }

    #[test]
    fn reader_exit_without_event_retires_link() {
        let (mut app, mut link, tx) = connected_fixture();
        drop(tx);
        link.drain_events(&mut app);
        assert_eq!(app.conn, ConnState::Disconnected);
        assert!(link.live.is_none());
        assert_eq!(link.target.as_deref(), Some("selected address"));
    }

    #[test]
    fn disconnect_event_is_terminal_even_with_queued_bytes() {
        let (mut app, mut link, tx) = connected_fixture();
        tx.send(TransportEvent::Disconnected("EOF".into())).unwrap();
        tx.send(TransportEvent::bytes(proto::frame::encode_frame(&[12, 0])))
            .unwrap();
        link.drain_events(&mut app);
        assert!(link.live.is_none());
        assert_eq!(app.telemetry.frames_seen, 0);
        assert!(app.status.contains("EOF"));
    }

    #[test]
    fn failed_keepalive_retires_link_without_waiting_for_reader() {
        let (mut app, mut link, _tx) = connected_fixture();
        app.tick(app.cfg.connection.ping_interval_s as f64);
        link.send_ping(&mut app);
        assert_eq!(app.conn, ConnState::Disconnected);
        assert!(link.live.is_none());
        assert!(app.status.contains("PING"));
    }

    #[test]
    fn failed_switch_retires_previous_source() {
        let mut app = App::new(Config::default(), true);
        let mut link = Link::default();
        link.start_mock(&mut app, 42);
        assert!(link.live.is_some());
        // Wait for the simulator to advertise itself (its thread races us).
        for _ in 0..200 {
            link.drain_events(&mut app);
            if app.conn == ConnState::Connected {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(app.conn, ConnState::Connected);
        assert_eq!(app.device_name, "MOCK-ADAPTER");

        // Rejection during address parsing: never opens a Bluetooth socket.
        link.start_real(&mut app, "not-a-MAC", RfcommTransport::connect);
        assert!(link.live.is_none(), "previous adapter is still live");
        assert!(!app.mock);
        assert_eq!(app.conn, ConnState::Disconnected);
        // The header keeps naming the adapter whose history is retained, not
        // the candidate whose connect attempt failed.
        assert_eq!(app.device_name, "MOCK-ADAPTER");
    }

    #[test]
    fn unsupported_real_protocol_is_reported_before_socket_setup() {
        // Type1 readers are supported now; only elm327 is rejected up front.
        let mut cfg = Config::default();
        cfg.connection.protocol = Protocol::Elm327;
        let mut app = App::new(cfg, false);
        let mut link = Link::default();
        link.start_real::<RfcommTransport>(&mut app, "fixture", |_, _| {
            panic!("opened unsupported transport")
        });
        assert_eq!(app.conn, ConnState::Disconnected);
        assert!(app.status.contains("not supported"), "{}", app.status);
        assert!(link.live.is_none() && link.target.is_none());
    }
}
