//! Application state — telemetry store, trip computer, connection state machine.
//!
//! UI-agnostic: the TUI renders from this state, and tests drive it directly
//! (feed it mock frames, poke at channels/trip/CEL).

use crate::config::{Config, Vehicle};
use crate::proto::decode::{Decoded, decode_payload};
use crate::proto::frame::{FrameParser, encode_frame};
use crate::proto::gauges;
use crate::proto::opcodes::GaugeCode;
use crate::transport::TransportEvent;
use std::collections::{HashMap, VecDeque};

pub const HISTORY_LEN: usize = 600;
pub const CEL_HISTORY: usize = 64;

// ---------------------------------------------------------------------------
// Channels
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct Channel {
    pub name: &'static str,
    /// Human-readable unit (display metadata; formatters compute units inline).
    #[allow(dead_code)]
    pub unit: &'static str,
    pub raw: u16,
    pub value: f32,
    pub history: VecDeque<f32>,
    pub last_seen: f64,
}

impl Channel {
    fn new(name: &'static str, unit: &'static str) -> Self {
        Self {
            name,
            unit,
            raw: 0,
            value: f32::NAN,
            history: VecDeque::with_capacity(HISTORY_LEN),
            last_seen: -1.0,
        }
    }

    fn set(&mut self, raw: u16, value: f32, now: f64) {
        self.raw = raw;
        self.value = value;
        self.last_seen = now;
        if self.history.len() >= HISTORY_LEN {
            self.history.pop_front();
        }
        self.history.push_back(value);
    }

    pub fn fresh(&self, now: f64, stale_after: f64) -> bool {
        self.last_seen >= 0.0 && now - self.last_seen <= stale_after
    }
}

pub struct Telemetry {
    pub channels: HashMap<GaugeCode, Channel>,
    pub frames_seen: u64,
    pub crc_errors: u64,
    pub device_temp_c: f32,
    pub vcc_v: f32,
}

impl Telemetry {
    pub fn new(cfg: &Config) -> Self {
        let mut channels = HashMap::new();
        let mut put = |code: GaugeCode, name: &'static str, unit: &'static str| {
            channels.insert(code, Channel::new(name, unit));
        };
        put(GaugeCode::Rpm, "RPM", "rpm");
        put(GaugeCode::Injector, "Injector", "ms");
        put(GaugeCode::Ignition, "Ignition", "°");
        put(GaugeCode::Iac, "IAC", "%");
        put(
            GaugeCode::Vaf,
            "Air",
            gauges::metering_unit(cfg.vehicle.metering),
        );
        put(GaugeCode::Coolant, "Coolant", "°C");
        put(GaugeCode::Tps, "Throttle", "%");
        put(GaugeCode::Speed, "Speed", "km/h");
        put(GaugeCode::O2Bank1, "O2 #1", "%");
        put(GaugeCode::O2Bank2, "O2 #2", "%");
        put(GaugeCode::Bs1, "BS1", "");
        put(GaugeCode::Bs2, "BS2", "");
        put(GaugeCode::Ecu, "ECU", "");
        put(GaugeCode::Battery, "Battery", "V");
        put(GaugeCode::Ts, "TS", "V");
        put(GaugeCode::Tt, "TT", "");
        put(GaugeCode::Vf2, "VF2", "V");
        put(GaugeCode::Ab, "AB", "V");
        put(GaugeCode::Vf1, "VF1", "V");
        put(GaugeCode::Tc, "TC", "V");
        Self {
            channels,
            frames_seen: 0,
            crc_errors: 0,
            device_temp_c: 0.0,
            vcc_v: 0.0,
        }
    }
}

// ---------------------------------------------------------------------------
// Trip computer
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct Trip {
    pub start_t: f64,
    pub distance_km: f64,
    pub fuel_l: f64,
    pub last_t: f64,
    pub instant_lph: f32,
    pub l_per_100km: f32,
    pub mpg_uk: f32,
    pub mpg_us: f32,
    pub km_per_l: f32,
}

impl Default for Trip {
    fn default() -> Self {
        Self {
            start_t: 0.0,
            distance_km: 0.0,
            fuel_l: 0.0,
            last_t: 0.0,
            instant_lph: 0.0,
            l_per_100km: 0.0,
            mpg_uk: 0.0,
            mpg_us: 0.0,
            km_per_l: 0.0,
        }
    }
}

impl Trip {
    /// Integrate one sample. Formula per PROTOCOL §6:
    /// `cc = PW_ms × injSize/60000 × cyl × events × 0.5 × RPM/60 × Δt`.
    pub fn sample(&mut self, t: f64, rpm: f32, inj_ms: f32, speed_kmh: f32, veh: &Vehicle) {
        let dt = (t - self.last_t).clamp(0.0, 5.0) as f32;
        self.last_t = t;
        if dt <= 0.0 || rpm < 1.0 {
            return;
        }
        let cc = inj_ms
            * (veh.injector_size_cc_min / 60000.0)
            * veh.cylinders as f32
            * veh.injection_events
            * 0.5
            * (rpm / 60.0)
            * dt;
        self.fuel_l += (cc / 1000.0) as f64;
        self.distance_km += (speed_kmh * dt / 3600.0) as f64;
        let lph = cc / 1000.0 / dt * 3600.0;
        self.instant_lph = if self.instant_lph <= 0.0 {
            lph
        } else {
            self.instant_lph * 0.9 + lph * 0.1
        };
        self.recompute();
    }

    fn recompute(&mut self) {
        let (km, l) = (self.distance_km, self.fuel_l);
        self.km_per_l = if l > 1e-9 { (km / l) as f32 } else { 0.0 };
        self.l_per_100km = if km > 1e-6 {
            (l / km * 100.0) as f32
        } else {
            0.0
        };
        self.mpg_uk = if l > 1e-9 {
            (km * 0.621_371_2 * 4.546_092 / l) as f32
        } else {
            0.0
        };
        self.mpg_us = if l > 1e-9 {
            (km * 0.621_371_2 * 3.785_412 / l) as f32
        } else {
            0.0
        };
    }

    pub fn reset(&mut self, now: f64) {
        *self = Trip {
            start_t: now,
            last_t: now,
            ..Default::default()
        };
    }
}

// ---------------------------------------------------------------------------
// CEL history + connection state
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub struct CelEvent {
    pub t: f64,
    pub stored: bool,
    pub code: u16,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ConnState {
    Disconnected,
    Connecting,
    Connected,
    Reconnecting(u8),
}

// ---------------------------------------------------------------------------
// App
// ---------------------------------------------------------------------------

pub struct App {
    pub cfg: Config,
    pub mock: bool,
    pub parser: FrameParser,
    pub telemetry: Telemetry,
    pub trip: Trip,
    pub cel_log: VecDeque<CelEvent>,
    pub no_cel_events: bool,
    pub conn: ConnState,
    pub t: f64,
    pub status: String,
    pub device_name: String,
    pub next_ping_t: f64,
    pending_ping: bool,
    pub last_frame_t: f64,
    pub last_log_t: f64,
    pub van_phase: f32,
    pub logger: Option<crate::log::CsvLogger>,
}

impl App {
    pub fn new(cfg: Config, mock: bool) -> Self {
        let telemetry = Telemetry::new(&cfg);
        Self {
            cfg,
            mock,
            parser: FrameParser::new(),
            telemetry,
            trip: Trip::default(),
            cel_log: VecDeque::new(),
            no_cel_events: false,
            conn: ConnState::Disconnected,
            t: 0.0,
            status: "starting up".into(),
            device_name: String::new(),
            next_ping_t: 0.0,
            pending_ping: false,
            last_frame_t: 0.0,
            last_log_t: 0.0,
            van_phase: 0.0,
            logger: None,
        }
    }

    /// Advance wall-clock-ish state (call every frame of the UI loop).
    pub fn tick(&mut self, dt: f64) {
        self.t += dt;
        let spd = self.channel_value(GaugeCode::Speed).unwrap_or(0.0);
        self.van_phase = (self.van_phase + (2.0 + spd * 0.4) * dt as f32) % 1000.0;
        if self.conn == ConnState::Connected && self.t >= self.next_ping_t {
            self.pending_ping = true;
            self.next_ping_t = self.t + self.cfg.connection.ping_interval_s as f64;
        }
    }

    /// If a keep-alive PING is due, take the wire bytes to send.
    pub fn take_ping(&mut self) -> Option<Vec<u8>> {
        self.pending_ping.then(|| {
            self.pending_ping = false;
            encode_frame(b"PING")
        })
    }

    /// Start CSV recording (creates `logging.directory` if needed).
    pub fn start_logging(&mut self) -> std::io::Result<()> {
        let meta = crate::log::LogMeta {
            vehicle: if self.cfg.vehicle.description.is_empty() {
                "Toyota OBD1".into()
            } else {
                self.cfg.vehicle.description.clone()
            },
            mac: if self.device_name.is_empty() {
                "UNKNOWN".into()
            } else {
                self.device_name.clone()
            },
        };
        let dir = self.cfg.logging.directory.clone();
        self.logger = Some(crate::log::CsvLogger::create(&dir, &meta)?);
        Ok(())
    }

    pub fn stop_logging(&mut self) -> std::io::Result<()> {
        if let Some(mut l) = self.logger.take() {
            l.finish()?;
        }
        Ok(())
    }

    pub fn logging_rows(&self) -> u64 {
        self.logger.as_ref().map(|l| l.rows).unwrap_or(0)
    }

    /// Append a rate-limited (1 Hz) raw sample to the CSV log.
    fn maybe_log_row(&mut self) {
        if self.logger.is_none() || self.t - self.last_log_t < 1.0 {
            return;
        }
        self.last_log_t = self.t;
        let raw = |code: GaugeCode| -> u16 {
            self.telemetry
                .channels
                .get(&code)
                .map(|c| c.raw)
                .unwrap_or(0)
        };
        let row = crate::log::RawRow {
            obj_id: self.logging_rows() as i64 + 1,
            ecu: raw(GaugeCode::Ecu),
            inj: raw(GaugeCode::Injector),
            ign: raw(GaugeCode::Ignition),
            iac: raw(GaugeCode::Iac),
            rpm: raw(GaugeCode::Rpm),
            vaf: raw(GaugeCode::Vaf),
            ect: raw(GaugeCode::Coolant),
            tps: raw(GaugeCode::Tps),
            spd: raw(GaugeCode::Speed),
            ox1: raw(GaugeCode::O2Bank1),
            ox2: raw(GaugeCode::O2Bank2),
            bs1: raw(GaugeCode::Bs1),
            bs2: raw(GaugeCode::Bs2),
        };
        let now = chrono::Local::now();
        let ts = crate::log::fmt_ts(now);
        let epoch = now.timestamp();
        let desc = self.cfg.vehicle.description.clone();
        if let Some(l) = self.logger.as_mut() {
            let _ = l.row(&row, &ts, &desc, epoch);
        }
    }

    pub fn on_transport(&mut self, ev: TransportEvent) {
        match ev {
            TransportEvent::Connected(name) => {
                self.conn = ConnState::Connected;
                self.device_name = name.clone();
                self.status = format!("connected to {name}");
                self.next_ping_t = self.t + self.cfg.connection.ping_interval_s as f64;
            }
            TransportEvent::Bytes(b) => self.feed(&b),
            TransportEvent::Disconnected(reason) => {
                self.conn = ConnState::Disconnected;
                self.status = format!("disconnected: {reason}");
            }
        }
    }

    /// Feed raw bytes from the adapter into the frame parser.
    pub fn feed(&mut self, bytes: &[u8]) {
        self.parser.push(bytes);
        loop {
            let next = self.parser.next_frame();
            match next {
                Ok(Some(payload)) => {
                    let d = decode_payload(&payload);
                    self.apply_decoded(d);
                }
                Ok(None) => break,
                Err(_) => self.telemetry.crc_errors += 1,
            }
        }
    }

    pub fn apply_decoded(&mut self, d: Decoded) {
        self.telemetry.frames_seen += 1;
        self.last_frame_t = self.t;
        match d {
            Decoded::Gauge {
                code,
                raw,
                fields,
                warning,
            } => {
                self.apply_single(code, raw);
                for (c, v) in fields {
                    self.apply_field(c, v);
                }
                if warning != 0 {
                    self.status = match warning {
                        1 => "device warning: activated".into(),
                        2 => "device warning: MALFUNCTION".into(),
                        _ => self.status.clone(),
                    };
                }
            }
            Decoded::Empty { fields, warning } => {
                for (c, v) in fields {
                    self.apply_field(c, v);
                }
                let _ = warning;
            }
            Decoded::Cel { stored, code } => {
                if code > 1 {
                    self.no_cel_events = false;
                    self.cel_log.push_back(CelEvent {
                        t: self.t,
                        stored,
                        code: code as u16,
                    });
                    while self.cel_log.len() > CEL_HISTORY {
                        self.cel_log.pop_front();
                    }
                } else if code == 0 {
                    self.no_cel_events = true;
                }
            }
            Decoded::Config(_) => self.status = "config received".into(),
            Decoded::DeviceTemp(t) => self.telemetry.device_temp_c = t as f32,
            Decoded::Vcc(mv) => self.telemetry.vcc_v = mv as f32 / 1000.0,
            Decoded::PingAck => self.status = "ping ok".into(),
            Decoded::FanData(_) => {}
            Decoded::Ack { .. } => {}
            Decoded::Unknown(5) => self.no_cel_events = true,
            Decoded::Unknown(_) => {}
        }
    }

    fn apply_single(&mut self, code: GaugeCode, raw: u8) {
        let v = &self.cfg.vehicle;
        let val = match code {
            GaugeCode::Injector => gauges::inj_ms(raw),
            GaugeCode::Ignition => gauges::ignition_deg(raw, v.ignition_offset_deg),
            GaugeCode::Iac => gauges::iac_percent(raw),
            GaugeCode::Rpm => gauges::rpm(raw),
            GaugeCode::Vaf => gauges::metering_value(v.metering, raw),
            GaugeCode::Coolant => gauges::coolant_c(raw, v.coolant_invert),
            GaugeCode::Tps => gauges::tps_percent(raw),
            GaugeCode::Speed => gauges::speed_kmh(raw, v.speed_calibration),
            GaugeCode::O2Bank1 | GaugeCode::O2Bank2 => gauges::o2_percent(raw),
            GaugeCode::Bs1 | GaugeCode::Bs2 | GaugeCode::Ecu => raw as f32,
            _ => raw as f32,
        };
        if let Some(c) = self.telemetry.channels.get_mut(&code) {
            c.set(raw as u16, val, self.t);
        }
        if code == GaugeCode::Rpm {
            let inj = self.channel_value(GaugeCode::Injector).unwrap_or(0.0);
            let spd = self.channel_value(GaugeCode::Speed).unwrap_or(0.0);
            self.trip.sample(self.t, val, inj, spd, &self.cfg.vehicle);
            self.maybe_log_row();
        }
    }

    fn apply_field(&mut self, code: GaugeCode, raw: u16) {
        let (val, unit) = match code {
            GaugeCode::Battery => (gauges::battery_v(raw as f32), "V"),
            GaugeCode::Ts | GaugeCode::Vf2 | GaugeCode::Ab | GaugeCode::Vf1 | GaugeCode::Tc => {
                (gauges::analog_volts(raw), "V")
            }
            GaugeCode::Tt => (gauges::tt_value(raw), ""),
            _ => (raw as f32, ""),
        };
        self.telemetry
            .channels
            .entry(code)
            .or_insert_with(|| Channel::new(leak_name(code), unit))
            .set(raw, val, self.t);
    }

    pub fn channel_value(&self, code: GaugeCode) -> Option<f32> {
        self.telemetry
            .channels
            .get(&code)
            .map(|c| c.value)
            .filter(|v| !v.is_nan())
    }

    /// Active warnings, per config thresholds (PROTOCOL §8).
    pub fn warnings(&self) -> Vec<String> {
        let mut w = Vec::new();
        if let Some(c) = self.channel_value(GaugeCode::Coolant)
            && c >= self.cfg.warnings.coolant_high_c
        {
            w.push(format!("COOLANT {c:.0}°C"));
        }
        if let Some(r) = self.channel_value(GaugeCode::Rpm)
            && r >= self.cfg.warnings.rpm_high as f32
        {
            w.push(format!("RPM {r:.0}"));
        }
        if let Some(b) = self.channel_value(GaugeCode::Battery)
            && b > 1.0
            && b <= self.cfg.warnings.battery_low_v
        {
            w.push(format!("BATTERY {b:.1}V"));
        }
        if self.telemetry.device_temp_c >= self.cfg.warnings.device_temp_high_c
            && self.telemetry.device_temp_c > 0.0
        {
            w.push(format!("ADAPTER {:.0}°C", self.telemetry.device_temp_c));
        }
        w
    }
}

fn leak_name(code: GaugeCode) -> &'static str {
    // Names for channels that can appear via async fields only.
    match code {
        GaugeCode::Battery => "Battery",
        GaugeCode::Ts => "TS",
        GaugeCode::Tt => "TT",
        GaugeCode::Vf2 => "VF2",
        GaugeCode::Ab => "AB",
        GaugeCode::Vf1 => "VF1",
        GaugeCode::Tc => "TC",
        GaugeCode::FanControl => "Fan",
        GaugeCode::CelEvent => "CEL",
        GaugeCode::CelCounter => "CEL count",
        GaugeCode::GpsSpeed => "GPS speed",
        GaugeCode::FuelConsumption => "Fuel",
        GaugeCode::Gear => "Gear",
        _ => "?",
    }
}

// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mock::MockAdapter;

    #[test]
    fn feeds_mock_frames_into_channels() {
        let mut app = App::new(Config::default(), true);
        let mut mock = MockAdapter::new(5);
        for _ in 0..150 {
            app.tick(0.1);
            app.feed(&mock.tick(0.1));
        }
        assert!(app.telemetry.frames_seen > 100);
        let rpm = app.channel_value(GaugeCode::Rpm).unwrap();
        assert!(rpm > 500.0 && rpm < 7000.0, "rpm {rpm}");
        let coolant = app.channel_value(GaugeCode::Coolant).unwrap();
        assert!(coolant > 15.0 && coolant < 100.0, "coolant {coolant}");
        let batt = app.channel_value(GaugeCode::Battery).unwrap();
        assert!(batt > 8.0 && batt < 16.0, "battery {batt}");
        assert!(app.telemetry.crc_errors == 0);
    }

    #[test]
    fn trip_accumulates() {
        let mut app = App::new(Config::default(), true);
        let mut mock = MockAdapter::new(7);
        for _ in 0..600 {
            app.tick(0.1);
            app.feed(&mock.tick(0.1));
        }
        assert!(app.trip.fuel_l > 0.0, "fuel {}", app.trip.fuel_l);
        assert!(
            app.trip.distance_km > 0.0,
            "distance {}",
            app.trip.distance_km
        );
        // sensible economy: between 3 and 60 L/100km for the sim
        assert!(
            app.trip.l_per_100km > 1.0 && app.trip.l_per_100km < 60.0,
            "l/100km {}",
            app.trip.l_per_100km
        );
        assert!(app.trip.mpg_uk > 0.0, "mpg {}", app.trip.mpg_uk);
    }

    #[test]
    fn cel_events_land_in_log() {
        let mut app = App::new(Config::default(), true);
        let mut mock = MockAdapter::new(1);
        mock.cel_next = 5.0;
        for _ in 0..1000 {
            app.tick(0.05);
            app.feed(&mock.tick(0.05)); // 50 s
        }
        assert!(!app.cel_log.is_empty(), "expected CEL events");
        assert!(app.cel_log.iter().any(|e| e.code == 31));
        assert!(app.cel_log.iter().any(|e| e.stored));
    }

    #[test]
    fn ping_scheduling() {
        let mut cfg = Config::default();
        cfg.connection.ping_interval_s = 20;
        let mut app = App::new(cfg, true);
        app.on_transport(TransportEvent::Connected("X".into()));
        assert!(app.take_ping().is_none());
        for _ in 0..250 {
            app.tick(0.1);
        } // 25 s
        let ping = app.take_ping().expect("ping due");
        assert_eq!(&ping[2..6], &b"PING"[..]);
        assert!(app.take_ping().is_none());
    }

    #[test]
    fn warnings_thresholds() {
        let mut app = App::new(Config::default(), true);
        app.apply_decoded(Decoded::Gauge {
            code: GaugeCode::Coolant,
            raw: 200,
            fields: vec![],
            warning: 0,
        });
        app.apply_decoded(Decoded::Gauge {
            code: GaugeCode::Rpm,
            raw: 251, // 6275 rpm
            fields: vec![],
            warning: 0,
        });
        let w = app.warnings();
        assert!(w.iter().any(|s| s.contains("RPM")), "{w:?}");
    }
}
