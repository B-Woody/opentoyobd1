//! Application state — telemetry store, trip computer, connection state machine.
//!
//! UI-agnostic: the TUI renders from this state, and tests drive it directly
//! (feed it mock frames, poke at channels/trip/CEL).

use crate::config::{Config, Protocol};
use crate::proto::decode::{Decoded, decode_payload};
use crate::proto::frame::{FrameParser, encode_frame};
use crate::proto::gauges;
use crate::proto::opcodes::GaugeCode;
use crate::proto::type1::{self, Type1Parser};
use crate::transport::TransportEvent;
use std::collections::{HashMap, VecDeque};
use std::time::Instant;

pub const HISTORY_LEN: usize = 600;
pub const CEL_HISTORY: usize = 64;
/// Match the dashboard's three-second freshness window.
pub const STALE_AFTER_S: f64 = 3.0;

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
    pub frame_errors: u64,
    device_temp: Option<(u8, f64)>,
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
            frame_errors: 0,
            device_temp: None,
            vcc_v: f32::NAN,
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
    speed_seconds: f64,
    /// Time of the last trip-input event. Distance and fuel accrue between
    /// events while their inputs stay fresh — never backdated and never bridged
    /// across a gap longer than the staleness window.
    last_t: Option<f64>,
    /// True once a speed / fuel observation exists. A measured zero counts; a
    /// missing reading does not, so the UI can show "—" instead of 0.
    pub distance_measured: bool,
    pub fuel_measured: bool,
    /// Economy compares only spans for which both quantities were integrated.
    paired_km: f64,
    paired_l: f64,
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
            speed_seconds: 0.0,
            last_t: None,
            distance_measured: false,
            fuel_measured: false,
            paired_km: 0.0,
            paired_l: 0.0,
            instant_lph: f32::NAN,
            l_per_100km: f32::NAN,
            mpg_uk: f32::NAN,
            mpg_us: f32::NAN,
            km_per_l: f32::NAN,
        }
    }
}

impl Trip {
    /// Integrate the last known readings up to the next trip-input event, never
    /// backdating its new value. A reading counts while it is fresh (within the
    /// staleness window); frames in the same batch share a timestamp.
    fn integrate(&mut self, t: f64, speed_kmh: Option<f32>, fuel_lph: Option<f32>) {
        let Some(previous) = self.last_t.replace(t) else {
            return;
        };
        let dt = t - previous;
        if dt <= 0.0 || dt > STALE_AFTER_S {
            return;
        }
        let hours = dt / 3600.0;
        let km = speed_kmh.map(|v| f64::from(v) * hours);
        let liters = fuel_lph.map(|v| f64::from(v) * hours);
        if let Some(km) = km {
            self.speed_seconds += dt;
            self.distance_km += km;
            self.distance_measured = true;
        }
        if let Some(liters) = liters {
            self.fuel_l += liters;
            self.fuel_measured = true;
        }

        if let (Some(km), Some(liters)) = (km, liters) {
            self.paired_km += km;
            self.paired_l += liters;
            self.recompute();
        }
    }

    pub fn average_speed_kmh(&self) -> Option<f64> {
        (self.speed_seconds > 0.0).then(|| self.distance_km * 3600.0 / self.speed_seconds)
    }

    fn recompute(&mut self) {
        let (km, l) = (self.paired_km, self.paired_l);
        let km_per_l = if l > 0.0 { km / l } else { f64::NAN };
        self.km_per_l = km_per_l as f32;
        self.l_per_100km = if km > 0.0 {
            (l / km * 100.0) as f32
        } else {
            f32::NAN
        };
        self.mpg_uk = (km_per_l * 0.621_371_2 * 4.546_092) as f32;
        self.mpg_us = (km_per_l * 0.621_371_2 * 3.785_412) as f32;
    }

    pub fn reset(&mut self, now: f64) {
        *self = Trip {
            start_t: now,
            last_t: Some(now), // pre-reset live inputs may still cover the next interval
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
    pub early: bool,
    pub code: u16,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ConnState {
    Disconnected,
    Connecting,
    Connected,
    Reconnecting(u8),
}

/// How the adapter's byte stream is framed (chosen at startup from config).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ReadMode {
    /// CRC-framed TOYOCOM/TOYOSRS protocol (also what the simulator emits).
    Native,
    /// Bare 13-byte OBD1READ stream; nothing is ever sent to the reader.
    Type1,
}

// ---------------------------------------------------------------------------
// App
// ---------------------------------------------------------------------------

pub struct App {
    pub cfg: Config,
    pub mock: bool,
    pub parser: FrameParser,
    /// Type-1 readers chunk into bare 13-byte frames instead.
    type1: Type1Parser,
    read_mode: ReadMode,
    pub telemetry: Telemetry,
    pub trip: Trip,
    pub cel_log: VecDeque<CelEvent>,
    pub no_cel_events: bool,
    pub conn: ConnState,
    pub t: f64,
    pub status: String,
    pub device_name: String,
    /// Monotonic epoch for converting transport timestamps into `t`-domain.
    epoch: Instant,
    // Confirmed data source — the adapter whose history is retained.
    trip_source: Option<String>,
    pub next_ping_t: f64,
    pending_ping: bool,
    pub last_frame_t: f64,
    last_log_t: Option<f64>,
    /// A gap marker has been written for the current unsampled stretch.
    gap_marker: bool,
    pub van_phase: f32,
    pub logger: Option<crate::log::CsvLogger>,
}

impl App {
    pub fn new(cfg: Config, mock: bool) -> Self {
        let telemetry = Telemetry::new(&cfg);
        // The simulator speaks the native framing; only real links honour type1.
        let read_mode = match (mock, cfg.connection.protocol) {
            (false, Protocol::Type1) => ReadMode::Type1,
            _ => ReadMode::Native, // Auto/Native; elm327 is rejected before App::new
        };
        Self {
            cfg,
            mock,
            parser: FrameParser::new(),
            type1: Type1Parser::new(),
            read_mode,
            telemetry,
            trip: Trip::default(),
            cel_log: VecDeque::new(),
            no_cel_events: false,
            conn: ConnState::Disconnected,
            t: 0.0,
            status: "starting up".into(),
            device_name: String::new(),
            epoch: Instant::now(),
            trip_source: None,
            next_ping_t: 0.0,
            pending_ping: false,
            last_frame_t: 0.0,
            last_log_t: None,
            gap_marker: false,
            van_phase: 0.0,
            logger: None,
        }
    }

    /// Advance wall-clock-ish state (call every frame of the UI loop).
    pub fn tick(&mut self, dt: f64) {
        self.t += dt;
        self.trip.instant_lph = self.fuel_rate_lph().unwrap_or(f32::NAN);
        let spd = self.channel_value(GaugeCode::Speed).unwrap_or(0.0);
        self.van_phase = (self.van_phase + (2.0 + spd * 0.4) * dt as f32) % 1000.0;
        // Type-1 readers are never sent anything (vendor behaviour: pure stream).
        if self.read_mode == ReadMode::Native
            && self.conn == ConnState::Connected
            && self.t >= self.next_ping_t
        {
            self.pending_ping = true;
            self.next_ping_t = self.t + self.cfg.connection.ping_interval_s as f64;
        }
        // Sample once per UI turn, not per socket read: identical readings must
        // produce identical rows whether frames arrive coalesced or split.
        self.maybe_log_row();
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
        use std::io::{Error, ErrorKind};
        if !self.cfg.logging.csv {
            return Err(Error::new(
                ErrorKind::PermissionDenied,
                "CSV logging is disabled in config",
            ));
        }
        if self.logger.is_some() {
            return Err(Error::new(ErrorKind::AlreadyExists, "already recording"));
        }
        let Some(source) = self
            .trip_source
            .as_ref()
            .filter(|_| self.conn == ConnState::Connected)
        else {
            return Err(Error::new(
                ErrorKind::NotConnected,
                "no connected adapter to record",
            ));
        };
        let meta = crate::log::LogMeta {
            vehicle: if self.cfg.vehicle.description.is_empty() {
                "Toyota OBD1".into()
            } else {
                self.cfg.vehicle.description.clone()
            },
            mac: source.clone(),
        };
        let dir = self.cfg.logging.directory.clone();
        self.logger = Some(crate::log::CsvLogger::create(&dir, &meta)?);
        self.last_log_t = None;
        self.gap_marker = false;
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
        if self.logger.is_none() || self.last_log_t.is_some_and(|last| self.t - last < 1.0) {
            return;
        }
        let raw = |code: GaugeCode| {
            self.telemetry
                .channels
                .get(&code)
                .filter(|c| c.fresh(self.t, STALE_AFTER_S))
                .map(|c| c.raw)
        };
        // Legacy raw rows have no missing-value marker. Never invent the
        // readings consumed by a fuel report. ECU ID is session metadata;
        // optional non-trip columns retain the format's numeric placeholders.
        let (Some(inj), Some(rpm), Some(spd)) = (
            raw(GaugeCode::Injector),
            raw(GaugeCode::Rpm),
            raw(GaugeCode::Speed),
        ) else {
            // Record the gap once, so a later import cannot bridge time that
            // was never sampled.
            if self.last_log_t.is_some() && !self.gap_marker {
                self.gap_marker = true;
                let now = chrono::Local::now();
                let ts = crate::log::fmt_ts(now);
                let epoch = now.timestamp();
                let desc = self.cfg.vehicle.description.clone();
                if let Some(l) = self.logger.as_mut()
                    && let Err(e) = l.gap_row(&ts, &desc, epoch)
                {
                    self.logger = None;
                    self.status = format!("recording stopped: {e}");
                }
            }
            return;
        };
        self.gap_marker = false;
        self.last_log_t = Some(self.t);
        let row = crate::log::RawRow {
            obj_id: self.logging_rows() as i64 + 1,
            ecu: self.telemetry.channels[&GaugeCode::Ecu].raw,
            inj,
            ign: raw(GaugeCode::Ignition).unwrap_or(0),
            iac: raw(GaugeCode::Iac).unwrap_or(0),
            rpm,
            vaf: raw(GaugeCode::Vaf).unwrap_or(0),
            ect: raw(GaugeCode::Coolant).unwrap_or(0),
            tps: raw(GaugeCode::Tps).unwrap_or(0),
            spd,
            ox1: raw(GaugeCode::O2Bank1).unwrap_or(0),
            ox2: raw(GaugeCode::O2Bank2).unwrap_or(0),
            bs1: raw(GaugeCode::Bs1).unwrap_or(0),
            bs2: raw(GaugeCode::Bs2).unwrap_or(0),
        };
        let now = chrono::Local::now();
        let ts = crate::log::fmt_ts(now);
        let epoch = now.timestamp();
        if let Some(l) = self.logger.as_mut()
            && let Err(e) = l.row(&row, &ts, &self.cfg.vehicle.description, epoch)
        {
            self.logger = None;
            self.status = format!("recording stopped: {e}");
        }
    }

    /// End the measurement interval, not the trip. A reconnect must collect
    /// new samples; partial frames and cached values belong to the old link.
    fn invalidate_stream(&mut self) {
        self.parser = FrameParser::new();
        self.pending_ping = false;
        self.trip.last_t = None;
        self.trip.instant_lph = f32::NAN;
        for c in self.telemetry.channels.values_mut() {
            c.raw = 0;
            c.value = f32::NAN;
            c.last_seen = -1.0;
        }
        self.telemetry.device_temp = None;
        self.telemetry.vcc_v = f32::NAN;
        self.no_cel_events = false;
        if self.logger.is_some() {
            match self.stop_logging() {
                Ok(()) => self.status.push_str("; recording stopped"),
                Err(e) => self
                    .status
                    .push_str(&format!("; failed to finish recording: {e}")),
            }
        }
    }

    pub fn on_transport(&mut self, ev: TransportEvent) {
        match ev {
            TransportEvent::Connected(name) => {
                self.status = format!("connected to {name}");
                self.invalidate_stream();
                // MAC addresses are case-insensitive: a reconnect that reports
                // the same adapter in different case is still the same source.
                let same_source = self
                    .trip_source
                    .as_deref()
                    .is_some_and(|prev| prev.eq_ignore_ascii_case(&name));
                if !same_source {
                    self.trip.reset(self.t);
                    self.cel_log.clear();
                    for c in self.telemetry.channels.values_mut() {
                        c.history.clear();
                    }
                    self.trip_source = Some(name.clone());
                }
                self.conn = ConnState::Connected;
                self.device_name = name;
                self.next_ping_t = self.t + self.cfg.connection.ping_interval_s as f64;
            }
            TransportEvent::Bytes { at, data } => {
                if self.conn == ConnState::Connected {
                    // The reader thread's timestamp, not the drain time: bytes
                    // that waited in the queue are as old as they really are.
                    let t_ev = at.saturating_duration_since(self.epoch).as_secs_f64();
                    self.feed_at(t_ev, &data);
                }
            }
            TransportEvent::Disconnected(reason) => {
                self.status = format!("disconnected: {reason}");
                self.invalidate_stream();
                self.conn = ConnState::Disconnected;
                // Keep naming the adapter that produced the retained history,
                // never a candidate whose connect attempt failed.
                self.device_name = self.trip_source.clone().unwrap_or_default();
            }
        }
    }

    /// Feed raw bytes from the adapter into the parser at logical time `t`.
    pub fn feed_at(&mut self, t: f64, bytes: &[u8]) {
        match self.read_mode {
            ReadMode::Native => {
                self.parser.push(bytes);
                loop {
                    let next = self.parser.next_frame();
                    match next {
                        Ok(Some(payload)) => {
                            let d = decode_payload(&payload);
                            self.apply_decoded_inner(t, d);
                        }
                        Ok(None) => break,
                        Err(_) => self.telemetry.frame_errors += 1,
                    }
                }
            }
            ReadMode::Type1 => {
                self.type1.push(bytes);
                while let Some(frame) = self.type1.next_frame() {
                    self.apply_type1_frame(t, &frame);
                }
            }
        }
    }

    /// Feed raw bytes timestamped at the current logical time (test helper).
    #[cfg(test)]
    pub fn feed(&mut self, bytes: &[u8]) {
        self.feed_at(self.t, bytes);
    }

    /// Apply one decoded message at the current logical time (test helper).
    #[cfg(test)]
    pub fn apply_decoded(&mut self, d: Decoded) {
        self.apply_decoded_inner(self.t, d);
    }

    fn apply_decoded_inner(&mut self, t: f64, d: Decoded) {
        self.telemetry.frames_seen += 1;
        self.last_frame_t = t;
        match d {
            Decoded::Gauge {
                code,
                raw,
                fields,
                warning,
            } => {
                self.apply_single(t, code, raw);
                self.apply_async(t, fields, warning);
            }
            Decoded::Empty { fields, warning } => self.apply_async(t, fields, warning),
            Decoded::Cel { early, code } => {
                if code > 1 {
                    self.no_cel_events = false;
                    self.cel_log.push_back(CelEvent {
                        t,
                        early,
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
            Decoded::DeviceTemp(raw) => self.telemetry.device_temp = Some((raw, t)),
            Decoded::Vcc(mv) => self.telemetry.vcc_v = mv as f32 / 1000.0,
            Decoded::PingAck => self.status = "ping ok".into(),
            Decoded::FanData(_) => {}
            Decoded::Ack { .. } => {}
            Decoded::Unknown(5) => self.no_cel_events = true,
            Decoded::Unknown(_) => {}
        }
    }

    /// Apply one type-1 frame: same channels, trip and logging plumbing as a
    /// native batch — only the wire format differs.
    fn apply_type1_frame(&mut self, t: f64, frame: &[u8; 13]) {
        self.telemetry.frames_seen += 1;
        self.last_frame_t = t;
        for (code, raw, val) in type1::decode_frame(frame, &self.cfg.vehicle) {
            self.apply_gauge(t, code, raw, val);
        }
    }

    fn apply_single(&mut self, t: f64, code: GaugeCode, raw: u8) {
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
        self.apply_gauge(t, code, u16::from(raw), val);
    }

    /// Shared gauge plumbing: end the trip interval, store the sample, refresh
    /// the live fuel rate. Never backdates its value; both readers land here.
    fn apply_gauge(&mut self, t: f64, code: GaugeCode, raw: u16, val: f32) {
        if matches!(
            code,
            GaugeCode::Speed | GaugeCode::Injector | GaugeCode::Rpm
        ) {
            // End the interval before consuming the new reading, so a sample is
            // never counted against its own timestamp. A reading counts while
            // fresh; a gap longer than the window is never backfilled.
            self.trip.integrate(
                t,
                self.fresh_value_at(t, GaugeCode::Speed),
                self.flow_lph_at(t),
            );
        }
        if let Some(c) = self.telemetry.channels.get_mut(&code) {
            c.set(raw, val, t);
        }
        if matches!(code, GaugeCode::Rpm | GaugeCode::Injector) {
            self.trip.instant_lph = self.fuel_rate_lph().unwrap_or(f32::NAN);
        }
    }

    /// Value of a channel as of `t`, if received within the freshness window.
    fn fresh_value_at(&self, t: f64, code: GaugeCode) -> Option<f32> {
        self.telemetry
            .channels
            .get(&code)
            .filter(|c| c.last_seen >= 0.0 && t - c.last_seen <= STALE_AFTER_S)
            .map(|c| c.value)
            .filter(|v| v.is_finite())
    }

    /// Fuel flow (L/h) if both inputs are fresh at `t`; `Some(0.0)` for a
    /// confirmed standstill, `None` when a reading is missing or stale.
    fn flow_lph_at(&self, t: f64) -> Option<f32> {
        let rpm = self.fresh_value_at(t, GaugeCode::Rpm)?;
        if rpm == 0.0 {
            return Some(0.0);
        }
        let inj_ms = self.fresh_value_at(t, GaugeCode::Injector)?;
        let v = &self.cfg.vehicle;
        Some(
            inj_ms
                * (v.injector_size_cc_min / 60000.0)
                * f32::from(v.cylinders)
                * v.injection_events
                * 0.5
                * (rpm / 60.0)
                * 3.6,
        )
    }

    /// PROTOCOL §6: cc/s from pulse width, injector spec and RPM; ×3.6 → L/h.
    /// Live display value, as of the current UI time.
    fn fuel_rate_lph(&self) -> Option<f32> {
        self.flow_lph_at(self.t)
    }

    fn apply_async(&mut self, t: f64, fields: Vec<(GaugeCode, u16)>, warning: u8) {
        for (code, raw) in fields {
            self.apply_field(t, code, raw);
        }
        match warning {
            1 => self.status = "device warning: activated".into(),
            2 => self.status = "device warning: MALFUNCTION".into(),
            _ => {}
        }
    }

    fn apply_field(&mut self, t: f64, code: GaugeCode, raw: u16) {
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
            .set(raw, val, t);
    }

    /// Live value only. Historical graphs can still read the channel history.
    pub fn channel_value(&self, code: GaugeCode) -> Option<f32> {
        self.telemetry
            .channels
            .get(&code)
            .filter(|c| c.fresh(self.t, STALE_AFTER_S))
            .map(|c| c.value)
            .filter(|v| v.is_finite())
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
        if let Some((c, seen)) = self.telemetry.device_temp
            && self.t - seen <= STALE_AFTER_S
            && c > 0
            && f32::from(c) >= self.cfg.warnings.device_temp_high_c
        {
            w.push(format!("ADAPTER {c}°C"));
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
        assert!(app.telemetry.frame_errors == 0);
    }

    fn drive_sample(app: &mut App) {
        // 2 ms, 72 km/h, 2,000 rpm. Use the real wire decoder.
        for payload in [[66, 16], [73, 72], [69, 80]] {
            app.feed(&encode_frame(&payload));
        }
    }

    #[test]
    fn trip_does_not_backfill_before_first_reading_or_across_a_gap() {
        let mut app = App::new(Config::default(), true);
        app.on_transport(TransportEvent::Connected("test".into()));
        app.tick(30.0);
        drive_sample(&mut app);
        assert_eq!((app.trip.distance_km, app.trip.fuel_l), (0.0, 0.0));

        app.tick(1.0);
        drive_sample(&mut app);
        let measured = (app.trip.distance_km, app.trip.fuel_l);
        assert!((measured.0 - 0.020).abs() < 1e-8);
        assert!((measured.1 - 0.00034444444).abs() < 1e-9);

        app.tick(30.0);
        drive_sample(&mut app);
        assert_eq!((app.trip.distance_km, app.trip.fuel_l), measured);
        app.tick(1.0);
        drive_sample(&mut app);
        assert!((app.trip.distance_km - 2.0 * measured.0).abs() < 1e-8);
        assert!((app.trip.fuel_l - 2.0 * measured.1).abs() < 1e-9);
    }

    #[test]
    fn speed_only_intervals_count_distance_but_do_not_dilute_economy() {
        let mut app = App::new(Config::default(), true);
        app.feed(&encode_frame(&[73, 72]));
        app.tick(1.0);
        app.feed(&encode_frame(&[73, 72]));
        assert!(
            (app.trip.distance_km - 0.020).abs() < 1e-8,
            "{:?}",
            app.trip
        );
        assert_eq!(app.trip.fuel_l, 0.0);

        drive_sample(&mut app);
        app.tick(1.0);
        drive_sample(&mut app);
        assert!((app.trip.distance_km - 0.040).abs() < 1e-8);
        assert!((app.trip.fuel_l - 0.00034444444).abs() < 1e-9);
        assert!((app.trip.l_per_100km - 1.7222222).abs() < 1e-5);
    }

    #[test]
    fn stale_inputs_stop_only_the_totals_that_depend_on_them() {
        for missing in [66, 69, 73] {
            let mut app = App::new(Config::default(), true);
            drive_sample(&mut app);
            let remaining = [[66, 16], [73, 72], [69, 80]];
            let refresh = |app: &mut App| {
                app.tick(1.0);
                for p in remaining.iter().filter(|p| p[0] != missing) {
                    app.feed(&encode_frame(p));
                }
                app.feed(&encode_frame(&[12])); // link traffic isn't a gauge update
            };
            for _ in 0..3 {
                refresh(&mut app);
            }
            let (km, liters) = (app.trip.distance_km, app.trip.fuel_l);
            assert!(km > 0.0 && liters > 0.0);
            refresh(&mut app);
            if missing == 73 {
                assert_eq!(app.trip.distance_km, km);
                assert!(app.trip.fuel_l > liters);
            } else {
                assert_eq!(app.trip.fuel_l, liters, "missing opcode {missing}");
                assert!(app.trip.distance_km > km);
                assert!(app.trip.instant_lph.is_nan(), "missing opcode {missing}");
            }
            // Reappearance must not backfill the missing measurement.
            let after_gap = (app.trip.distance_km, app.trip.fuel_l);
            app.tick(1.0);
            drive_sample(&mut app);
            if missing == 73 {
                assert_eq!(app.trip.distance_km, after_gap.0);
            } else {
                assert_eq!(app.trip.fuel_l, after_gap.1);
            }
        }
    }

    #[test]
    fn instant_flow_distinguishes_missing_inputs_from_zero_fuel() {
        let mut app = App::new(Config::default(), true);
        drive_sample(&mut app);
        app.tick(1.0);
        drive_sample(&mut app);
        assert!((app.trip.instant_lph - 1.24).abs() < 1e-5);
        app.feed(&encode_frame(&[69, 3])); // engine-stopped sentinel
        assert_eq!(app.trip.instant_lph, 0.0);
        app.feed(&encode_frame(&[69, 80]));
        app.feed(&encode_frame(&[66, 0])); // fuel cut while turning
        assert_eq!(app.trip.instant_lph, 0.0);
        app.tick(4.0);
        assert!(app.trip.instant_lph.is_nan());
        app.feed(&encode_frame(&[69, 3]));
        assert_eq!(app.trip.instant_lph, 0.0); // confirmed stopped, no pulses
        app.feed(&encode_frame(&[69, 80]));
        assert!(app.trip.instant_lph.is_nan()); // no fresh injector reading
        app.feed(&encode_frame(&[66, 16]));
        assert!((app.trip.instant_lph - 1.24).abs() < 1e-5);
        assert!(Trip::default().instant_lph.is_nan());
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
    fn empty_frame_applies_its_async_warning_and_gauge() {
        let mut app = App::new(Config::default(), true);
        app.apply_decoded(Decoded::Empty {
            fields: vec![(GaugeCode::Vf1, 512)],
            warning: 2,
        });
        assert_eq!(app.channel_value(GaugeCode::Vf1), Some(2.5));
        assert!(app.status.contains("MALFUNCTION"), "{}", app.status);
    }

    #[test]
    fn normal_cel_code_is_suppressed_in_both_tables() {
        let mut app = App::new(Config::default(), true);
        for early in [false, true] {
            app.apply_decoded(Decoded::Cel { early, code: 1 });
        }
        assert!(app.cel_log.is_empty());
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
        assert!(app.cel_log.iter().any(|e| e.early));
    }

    #[test]
    fn new_transport_never_inherits_an_unfinished_frame() {
        for disconnect_first in [true, false] {
            // switching adapters need not send EOF
            let mut app = App::new(Config::default(), true);
            app.on_transport(TransportEvent::Connected("old".into()));
            app.on_transport(TransportEvent::bytes(vec![200, 200]));
            if disconnect_first {
                app.on_transport(TransportEvent::Disconnected("EOF".into()));
            }
            app.on_transport(TransportEvent::Connected("new".into()));
            app.on_transport(TransportEvent::bytes(encode_frame(&[73, 72])));
            assert_eq!(app.channel_value(GaugeCode::Speed), Some(72.0));
        }
    }

    #[test]
    fn disconnect_pauses_trip_and_invalidates_live_readings_immediately() {
        let mut app = App::new(Config::default(), true);
        app.on_transport(TransportEvent::Connected("test".into()));
        drive_sample(&mut app);
        app.tick(1.0);
        drive_sample(&mut app);
        let total = (app.trip.distance_km, app.trip.fuel_l);
        app.apply_decoded(Decoded::DeviceTemp(100));
        assert!(!app.warnings().is_empty());
        app.on_transport(TransportEvent::Disconnected("EOF".into()));
        app.on_transport(TransportEvent::bytes(encode_frame(&[73, 99])));
        assert_eq!(app.channel_value(GaugeCode::Speed), None);
        assert!(app.warnings().is_empty());
        assert!(app.trip.instant_lph.is_nan());
        app.tick(0.5); // short enough that timestamps alone would look fresh
        app.on_transport(TransportEvent::Connected("test".into()));
        app.on_transport(TransportEvent::bytes(encode_frame(&[69, 80])));
        assert!(app.trip.instant_lph.is_nan());
        assert_eq!((app.trip.distance_km, app.trip.fuel_l), total);
        drive_sample(&mut app);
        app.tick(1.0);
        drive_sample(&mut app);
        assert!((app.trip.distance_km - 2.0 * total.0).abs() < 1e-8);
        assert!((app.trip.fuel_l - 2.0 * total.1).abs() < 1e-9);
    }

    #[test]
    fn changing_adapters_does_not_mix_trips_or_sensor_history() {
        let mut app = App::new(Config::default(), true);
        app.on_transport(TransportEvent::Connected("MOCK-ADAPTER".into()));
        drive_sample(&mut app);
        app.tick(1.0);
        drive_sample(&mut app);
        app.apply_decoded(Decoded::Cel {
            early: false,
            code: 31,
        });
        assert!(app.trip.distance_km > 0.0);
        app.on_transport(TransportEvent::Connected("other".into()));
        assert_eq!((app.trip.distance_km, app.trip.fuel_l), (0.0, 0.0));
        assert!(app.telemetry.channels[&GaugeCode::Speed].history.is_empty());
        assert!(app.cel_log.is_empty());
        assert_eq!(app.trip.start_t, app.t);
    }

    // Keep tests independent of the user's log directory.
    fn log_test_app(label: &str) -> App {
        let mut cfg = Config::default();
        cfg.logging.directory = crate::testutil::temp_dir(label);
        App::new(cfg, true)
    }

    #[test]
    fn recording_requires_enabled_csv_and_a_connected_source() {
        let mut app = log_test_app("log-policy");
        app.cfg.logging.csv = false;
        app.on_transport(TransportEvent::Connected("test".into()));
        assert!(
            app.start_logging().is_err(),
            "CSV disabled but recording started"
        );
        app.cfg.logging.csv = true;
        app.on_transport(TransportEvent::Disconnected("EOF".into()));
        assert!(
            app.start_logging().is_err(),
            "would record an offline source"
        );
        assert!(app.logger.is_none());
        assert!(!app.cfg.logging.directory.exists());
    }

    #[test]
    fn duplicate_recording_start_preserves_the_open_file() {
        let mut app = log_test_app("log-duplicate");
        app.on_transport(TransportEvent::Connected("test".into()));
        app.start_logging().unwrap();
        let original = app.logger.as_ref().unwrap().path.clone();
        assert!(
            app.start_logging().is_err(),
            "duplicate recording replaced active file"
        );
        assert_eq!(app.logger.as_ref().unwrap().path, original);
        app.stop_logging().unwrap();
        let text = std::fs::read_to_string(original).unwrap();
        assert!(text.ends_with("\"raw_data_ended\"\n"));
        std::fs::remove_dir_all(app.cfg.logging.directory).unwrap();
    }

    #[test]
    fn recording_ends_at_transport_boundary() {
        for boundary in [
            TransportEvent::Disconnected("EOF".into()),
            TransportEvent::Connected("other".into()),
        ] {
            let mut app = log_test_app("log-source");
            app.on_transport(TransportEvent::Connected("first".into()));
            app.start_logging().unwrap();
            let log = app.logger.as_ref().unwrap().path.clone();
            app.on_transport(boundary);
            assert!(
                app.logger.is_none(),
                "recorder retained previous source metadata"
            );
            let text = std::fs::read_to_string(log).unwrap();
            assert!(text.contains("\"adapter\",\"first\""));
            assert!(text.ends_with("\"raw_data_ended\"\n"));
            std::fs::remove_dir_all(app.cfg.logging.directory).unwrap();
        }
    }

    #[test]
    fn csv_does_not_turn_missing_or_stale_trip_inputs_into_samples() {
        let mut app = log_test_app("log-trip-inputs");
        app.on_transport(TransportEvent::Connected("test".into()));
        app.start_logging().unwrap();
        app.tick(1.0);
        app.feed(&encode_frame(&[69, 80]));
        assert_eq!(
            app.logging_rows(),
            0,
            "fabricated row with missing speed/injector"
        );
        drive_sample(&mut app);
        app.tick(0.001); // rows are sampled on UI turns, not socket reads
        assert_eq!(app.logging_rows(), 1);
        app.tick(4.0);
        app.feed(&encode_frame(&[69, 80]));
        assert_eq!(app.logging_rows(), 1, "stale speed/injector replayed");
        drive_sample(&mut app);
        app.tick(0.001);
        assert_eq!(app.logging_rows(), 2);
        let path = app.logger.as_ref().unwrap().path.clone();
        app.stop_logging().unwrap();
        let text = std::fs::read_to_string(path).unwrap();
        let data: Vec<&str> = text
            .split_once("\"raw_data_ahead\"\n")
            .unwrap()
            .1
            .lines()
            .take_while(|l| !l.contains("raw_data_ended"))
            .collect();
        // Two samples with an explicit gap marker between them: the stale
        // stretch is recorded, never fabricated into a sample.
        assert_eq!(data.len(), 3, "{data:?}");
        assert!(data[1].contains("\"---\",\"---\",\"---\""), "{}", data[1]);
        for row in [data[0], data[2]] {
            let cols: Vec<_> = row.split(',').map(|c| c.trim_matches('"')).collect();
            assert_eq!((cols[2], cols[5], cols[9]), ("16", "80", "72"));
        }
        std::fs::remove_dir_all(app.cfg.logging.directory).unwrap();
    }

    #[test]
    fn row_write_failure_stops_recording_and_reports_error() {
        // Exercise the real buffered file writer without filling the disk or
        // changing resource limits for other tests. This app targets Linux.
        const CHILD: &str = "TOYOBD1_TEST_TINY_LOG";
        if std::env::var_os(CHILD).is_none() {
            let output = std::process::Command::new("sh")
                .args(["-c", "ulimit -f 1 && trap '' XFSZ && exec \"$@\"", "sh"])
                .arg(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "app::tests::row_write_failure_stops_recording_and_reports_error",
                ])
                .env(CHILD, "1")
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{}{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            return;
        }
        let mut app = log_test_app("log-full");
        app.on_transport(TransportEvent::Connected("test".into()));
        app.start_logging().unwrap();
        app.cfg.vehicle.description = "x".repeat(32 * 1024);
        drive_sample(&mut app);
        app.tick(1.0); // the sample is written on the next UI turn
        let stopped = app.logger.is_none();
        let status = app.status.clone();
        let dir = app.cfg.logging.directory.clone();
        drop(app);
        std::fs::remove_dir_all(dir).unwrap();
        assert!(stopped, "recorder stayed active after EFBIG");
        assert!(status.contains("recording stopped:"), "{status}");
    }

    #[test]
    fn undefined_economy_is_not_reported_as_zero() {
        let mut app = App::new(Config::default(), true);
        assert!(
            app.trip.l_per_100km.is_nan(),
            "reported economy without any samples"
        );
        for p in [[66, 16], [69, 80], [73, 0]] {
            app.feed(&encode_frame(&p));
        }
        app.tick(1.0);
        app.feed(&encode_frame(&[73, 0]));
        assert!(app.trip.l_per_100km.is_nan()); // idling: no distance denominator
        assert_eq!(app.trip.km_per_l, 0.0); // measured fuel, confirmed standstill
        app.trip.reset(app.t);
        for p in [[66, 0], [73, 72]] {
            app.feed(&encode_frame(&p));
        }
        app.tick(1.0);
        app.feed(&encode_frame(&[73, 72]));
        assert_eq!(app.trip.l_per_100km, 0.0); // measured fuel cut while moving
        assert!(app.trip.km_per_l.is_nan() && app.trip.mpg_uk.is_nan() && app.trip.mpg_us.is_nan());
    }

    #[test]
    fn warnings_expire_per_sensor_even_if_other_frames_continue() {
        let mut app = App::new(Config::default(), true);
        app.feed(&encode_frame(&[71, 255]));
        app.apply_decoded(Decoded::DeviceTemp(100));
        assert_eq!(app.warnings().len(), 2);
        app.tick(3.1);
        app.feed(&encode_frame(&[12]));
        assert!(
            app.warnings().is_empty(),
            "stale alerts: {:?}",
            app.warnings()
        );
        app.apply_decoded(Decoded::DeviceTemp(99));
        assert_eq!(app.warnings(), ["ADAPTER 99°C"]);
    }

    #[test]
    fn csv_uses_all_gauges_in_the_received_batch() {
        let mut app = log_test_app("log-batch");
        app.on_transport(TransportEvent::Connected("test".into()));
        drive_sample(&mut app); // prime the cache with older readings
        app.start_logging().unwrap();
        // The simulator, like a coalesced socket read, sends RPM first.
        let batch: Vec<_> = [[69, 40], [66, 8], [73, 36]]
            .into_iter()
            .flat_map(|p| encode_frame(&p))
            .collect();
        app.feed(&batch);
        app.tick(0.001); // sample on the next UI turn: the whole batch is in
        assert_eq!(app.logging_rows(), 1);
        let path = app.logger.as_ref().unwrap().path.clone();
        app.stop_logging().unwrap();
        let text = std::fs::read_to_string(path).unwrap();
        let row = text
            .split_once("\"raw_data_ahead\"\n")
            .unwrap()
            .1
            .lines()
            .next()
            .unwrap();
        let cols: Vec<_> = row.split(',').map(|c| c.trim_matches('"')).collect();
        assert_eq!((cols[2], cols[5], cols[9]), ("8", "40", "36"));
        std::fs::remove_dir_all(app.cfg.logging.directory).unwrap();
    }

    #[test]
    fn csv_output_is_independent_of_socket_read_boundaries() {
        for split in [false, true] {
            let mut app = log_test_app(if split { "log-split" } else { "log-coalesced" });
            app.on_transport(TransportEvent::Connected("test".into()));
            app.start_logging().unwrap();
            // Identical readings at the same instant; only the read boundaries
            // differ. Both layouts must produce one row with all three values.
            let frames = [[69, 40], [66, 8], [73, 36]];
            if split {
                for p in frames {
                    app.feed(&encode_frame(&p));
                }
            } else {
                let batch: Vec<_> = frames.into_iter().flat_map(|p| encode_frame(&p)).collect();
                app.feed(&batch);
            }
            app.tick(0.001);
            assert_eq!(app.logging_rows(), 1, "split={split}");
            let path = app.logger.as_ref().unwrap().path.clone();
            app.stop_logging().unwrap();
            let text = std::fs::read_to_string(path).unwrap();
            let row = text
                .split_once("\"raw_data_ahead\"\n")
                .unwrap()
                .1
                .lines()
                .next()
                .unwrap();
            let cols: Vec<_> = row.split(',').map(|c| c.trim_matches('"')).collect();
            assert_eq!(
                (cols[2], cols[5], cols[9]),
                ("8", "40", "36"),
                "split={split}"
            );
            std::fs::remove_dir_all(app.cfg.logging.directory).unwrap();
        }
    }

    #[test]
    fn reset_starts_from_reset_time_when_inputs_are_still_measured() {
        let mut app = App::new(Config::default(), true);
        drive_sample(&mut app);
        app.tick(1.0);
        drive_sample(&mut app);
        app.trip.reset(app.t);
        assert_eq!(app.trip.distance_km, 0.0);
        app.tick(1.0);
        drive_sample(&mut app);
        assert_eq!(
            app.trip.distance_km, 0.020,
            "lost observed post-reset interval"
        );
    }

    #[test]
    fn first_complete_sample_is_not_throttled_by_previous_recording() {
        let mut app = log_test_app("log-first");
        app.on_transport(TransportEvent::Connected("test".into()));
        for _ in 0..2 {
            app.start_logging().unwrap();
            drive_sample(&mut app);
            app.tick(0.001); // the first complete sample writes on this turn
            drive_sample(&mut app);
            assert_eq!(
                app.logging_rows(),
                1,
                "expected the first complete sample only"
            );
            app.stop_logging().unwrap();
        }
        std::fs::remove_dir_all(app.cfg.logging.directory).unwrap();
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

    #[test]
    fn same_adapter_with_different_mac_case_keeps_trip_and_cels() {
        let mut app = App::new(Config::default(), true);
        app.on_transport(TransportEvent::Connected("AA:BB:CC:DD:EE:FF".into()));
        drive_sample(&mut app);
        app.tick(1.0);
        drive_sample(&mut app);
        app.apply_decoded(Decoded::Cel {
            early: false,
            code: 31,
        });
        let kept = (app.trip.distance_km, app.trip.fuel_l, app.cel_log.len());
        assert!(kept.0 > 0.0 && kept.2 == 1, "{kept:?}");
        // A reconnect may report the same adapter in a different case.
        app.on_transport(TransportEvent::Disconnected("link down".into()));
        app.on_transport(TransportEvent::Connected("aa:bb:cc:dd:ee:ff".into()));
        assert_eq!(
            (app.trip.distance_km, app.trip.fuel_l, app.cel_log.len()),
            kept
        );
    }

    #[test]
    fn a_speed_dropout_stops_distance_after_the_freshness_window() {
        let mut app = App::new(Config::default(), true);
        app.on_transport(TransportEvent::Connected("test".into()));
        drive_sample(&mut app);
        app.tick(1.0);
        drive_sample(&mut app);
        let distance = app.trip.distance_km;
        let fuel = app.trip.fuel_l;
        assert!((distance - 0.020).abs() < 1e-8);

        // The speed pick-up goes quiet; RPM and injector keep reporting. The
        // held reading counts for the freshness window, then stops — and the
        // gap is never backfilled when speed returns.
        for _ in 0..5 {
            app.tick(1.0);
            app.feed(&encode_frame(&[69, 80]));
            app.feed(&encode_frame(&[66, 16]));
        }
        let held = distance + 3.0 * 0.020; // t=2..4 count; t=5..6 are stale
        assert!(
            (app.trip.distance_km - held).abs() < 1e-9,
            "distance {}",
            app.trip.distance_km
        );
        assert!(
            app.trip.fuel_l > fuel,
            "fresh fuel inputs stopped measuring"
        );

        app.tick(1.0);
        drive_sample(&mut app);
        assert!(
            (app.trip.distance_km - held).abs() < 1e-9,
            "stale speed was backfilled"
        );
        app.tick(1.0);
        drive_sample(&mut app);
        assert!((app.trip.distance_km - held - 0.020).abs() < 1e-8);
    }

    #[test]
    fn queued_readings_keep_their_arrival_time() {
        let mut app = App::new(Config::default(), true);
        app.on_transport(TransportEvent::Connected("test".into()));
        let epoch = app.epoch;

        // A speed frame was read at t=0 but only reaches the app after a 5 s
        // UI stall; an RPM-only frame follows 1 s later.
        app.tick(5.0);
        app.on_transport(TransportEvent::Bytes {
            at: epoch,
            data: encode_frame(&[73, 72]),
        });
        app.tick(1.0);
        app.on_transport(TransportEvent::Bytes {
            at: epoch + std::time::Duration::from_secs(6),
            data: encode_frame(&[69, 80]),
        });
        assert_eq!(
            app.trip.distance_km, 0.0,
            "expired speed accrued distance from its queue wait"
        );

        // The next speed observations start a fresh measured interval.
        app.on_transport(TransportEvent::Bytes {
            at: epoch + std::time::Duration::from_secs(6),
            data: encode_frame(&[66, 16]),
        });
        app.on_transport(TransportEvent::Bytes {
            at: epoch + std::time::Duration::from_secs(7),
            data: encode_frame(&[73, 72]),
        });
        app.on_transport(TransportEvent::Bytes {
            at: epoch + std::time::Duration::from_secs(8),
            data: encode_frame(&[73, 72]),
        });
        assert!((app.trip.distance_km - 0.020).abs() < 1e-8);
    }

    // ---- type-1 (OBD1READ) reader mode ----

    /// First frame captured from Woody's van (idle, cold, parked) — the
    /// literal bytes the probe logged off real hardware.
    const VAN_FRAME: [u8; 13] = [
        0x80, 0x95, 0x47, 0x00, 0x1c, 0x46, 0xe3, 0x18, 0x00, 0xcd, 0x00, 0x00, 0x8a,
    ];

    fn type1_log_app(label: &str) -> App {
        let mut cfg = Config::default();
        cfg.connection.protocol = Protocol::Type1;
        cfg.logging.directory = crate::testutil::temp_dir(label);
        App::new(cfg, false)
    }

    #[test]
    fn type1_frames_drive_channels_trip_and_logging() {
        let mut app = type1_log_app("type1-log");
        app.on_transport(TransportEvent::Connected("test".into()));
        app.feed_at(0.0, &VAN_FRAME);
        app.start_logging().unwrap();
        app.tick(1.0);
        app.feed_at(1.3, &VAN_FRAME);
        app.tick(0.4);
        assert_eq!(app.telemetry.frames_seen, 2);
        assert_eq!(app.channel_value(GaugeCode::Rpm), Some(700.0));
        assert_eq!(app.channel_value(GaugeCode::Speed), Some(0.0));
        assert_eq!(app.channel_value(GaugeCode::Bs2), Some(138.0));
        // Fuel integrates across the ~1.3 s frame gap; speed 0 means no distance.
        assert!(app.trip.fuel_l > 0.0, "fuel {}", app.trip.fuel_l);
        assert_eq!(app.trip.distance_km, 0.0);
        assert_eq!(app.logging_rows(), 1);
        let path = app.logger.as_ref().unwrap().path.clone();
        app.stop_logging().unwrap();
        let text = std::fs::read_to_string(path).unwrap();
        let row = text
            .split_once("\"raw_data_ahead\"\n")
            .unwrap()
            .1
            .lines()
            .next()
            .unwrap();
        let cols: Vec<_> = row.split(',').map(|c| c.trim_matches('"')).collect();
        assert_eq!((cols[2], cols[5], cols[9]), ("149", "28", "0"));
        std::fs::remove_dir_all(app.cfg.logging.directory).unwrap();
    }

    #[test]
    fn type1_never_writes_to_the_reader() {
        let mut app = type1_log_app("type1-ping");
        app.on_transport(TransportEvent::Connected("test".into()));
        app.tick(30.0);
        assert!(
            app.take_ping().is_none(),
            "type-1 readers must not be written to"
        );

        let mut native = App::new(Config::default(), false);
        native.on_transport(TransportEvent::Connected("test".into()));
        native.tick(30.0);
        assert!(native.take_ping().is_some(), "native keep-alive still runs");
    }
}
