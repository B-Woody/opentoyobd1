//! Type-1 reader support: the bare 13-byte OBD1READ stream.
//!
//! Vendored reader class `X/C0072j.java` — "OBD1READ" devices (e.g. the
//! chidoken reader list). No framing bytes, no CRC, nothing is ever sent to
//! the reader: it emits one 13-byte record per ~1.3 s of ECU traffic.
//!
//! Resync rule (vendor-exact, `C0072j.java:35-40`): the first byte read at a
//! frame boundary, when it is `0xFF`, is discarded, and the *next* 13 bytes
//! are the frame — even if they also start with `0xFF`.
//!
//! Field layout (`C0072j.java:43-59`): counter, injector, ignition, IAC, RPM
//! (counter 82 uses `(b1×200 + b2) / 25` instead), VAF, coolant, TPS, speed,
//! OX1, OX2, two ECU state bytes. Fields land in the same Z.n slots as the
//! native protocol, so gauge conversions are shared.

use crate::config::Vehicle;
use crate::proto::gauges;
use crate::proto::opcodes::GaugeCode;
use std::collections::VecDeque;

/// One decoded field: (channel, raw byte from the frame, engineering value).
pub type Type1Field = (GaugeCode, u16, f32);

/// Rolling 13-byte frame chunker.
#[derive(Default)]
pub struct Type1Parser {
    buf: VecDeque<u8>,
    /// A 0xFF padding byte was consumed: the next 13 bytes are the frame
    /// unconditionally, even if they begin with 0xFF.
    take_next: bool,
}

impl Type1Parser {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&mut self, bytes: &[u8]) {
        self.buf.extend(bytes);
    }

    /// Next complete frame, if enough bytes have arrived.
    pub fn next_frame(&mut self) -> Option<[u8; 13]> {
        loop {
            if !self.take_next {
                let first = *self.buf.front()?;
                if first == 0xFF {
                    self.buf.pop_front();
                    self.take_next = true;
                    continue;
                }
            }
            if self.buf.len() < 13 {
                return None;
            }
            self.take_next = false;
            let mut frame = [0u8; 13];
            for b in frame.iter_mut() {
                *b = self.buf.pop_front().expect("length checked above");
            }
            return Some(frame);
        }
    }
}

/// Decode one 13-byte frame into channel updates (raw byte + value).
pub fn decode_frame(frame: &[u8; 13], v: &Vehicle) -> Vec<Type1Field> {
    // Counter 82 ('R') re-encodes RPM across bytes 1-2 (`C0072j.java:47-48`).
    let rpm = if frame[0] == 82 {
        (f32::from(frame[1]) * 200.0 + f32::from(frame[2])) / 25.0
    } else {
        gauges::rpm(frame[4])
    };
    vec![
        (
            GaugeCode::Injector,
            u16::from(frame[1]),
            gauges::inj_ms(frame[1]),
        ),
        (
            GaugeCode::Ignition,
            u16::from(frame[2]),
            gauges::ignition_deg(frame[2], v.ignition_offset_deg),
        ),
        (
            GaugeCode::Iac,
            u16::from(frame[3]),
            gauges::iac_percent(frame[3]),
        ),
        (GaugeCode::Rpm, u16::from(frame[4]), rpm),
        (
            GaugeCode::Vaf,
            u16::from(frame[5]),
            gauges::metering_value(v.metering, frame[5]),
        ),
        (
            GaugeCode::Coolant,
            u16::from(frame[6]),
            gauges::coolant_c(frame[6], v.coolant_invert),
        ),
        (
            GaugeCode::Tps,
            u16::from(frame[7]),
            gauges::tps_percent(frame[7]),
        ),
        (
            GaugeCode::Speed,
            u16::from(frame[8]),
            gauges::speed_kmh(frame[8], v.speed_calibration),
        ),
        (
            GaugeCode::O2Bank1,
            u16::from(frame[9]),
            gauges::o2_percent(frame[9]),
        ),
        (
            GaugeCode::O2Bank2,
            u16::from(frame[10]),
            gauges::o2_percent(frame[10]),
        ),
        (GaugeCode::Bs1, u16::from(frame[11]), f32::from(frame[11])),
        (GaugeCode::Bs2, u16::from(frame[12]), f32::from(frame[12])),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    /// First frame captured from Woody's van (idle, cold, parked) — the
    /// literal bytes the probe logged on real hardware.
    const VAN_FRAME: [u8; 13] = [
        0x80, 0x95, 0x47, 0x00, 0x1c, 0x46, 0xe3, 0x18, 0x00, 0xcd, 0x00, 0x00, 0x8a,
    ];

    #[test]
    fn chunks_consecutive_frames() {
        let mut p = Type1Parser::new();
        p.push(&VAN_FRAME);
        assert_eq!(p.next_frame(), Some(VAN_FRAME));
        assert_eq!(p.next_frame(), None);
        p.push(&VAN_FRAME);
        p.push(&VAN_FRAME);
        assert_eq!(p.next_frame(), Some(VAN_FRAME));
        assert_eq!(p.next_frame(), Some(VAN_FRAME));
        assert_eq!(p.next_frame(), None);
    }

    #[test]
    fn frames_split_across_reads_reassemble() {
        let mut p = Type1Parser::new();
        p.push(&VAN_FRAME[..5]);
        assert_eq!(p.next_frame(), None);
        p.push(&VAN_FRAME[5..]);
        assert_eq!(p.next_frame(), Some(VAN_FRAME));
    }

    #[test]
    fn a_lone_ff_at_a_boundary_is_padding() {
        let mut p = Type1Parser::new();
        p.push(&[0xFF]);
        p.push(&VAN_FRAME);
        assert_eq!(p.next_frame(), Some(VAN_FRAME));
        assert_eq!(p.next_frame(), None);
    }

    #[test]
    fn a_double_ff_takes_the_next_thirteen_even_starting_with_ff() {
        // Vendor rule: one 0xFF is discarded, then 13 bytes are the frame
        // regardless of content (C0072j.java:35-40).
        let mut frame = VAN_FRAME;
        frame[0] = 0xFF; // frame that itself starts with 0xFF
        let mut p = Type1Parser::new();
        p.push(&[0xFF]);
        p.push(&frame);
        assert_eq!(p.next_frame(), Some(frame));
        assert_eq!(p.next_frame(), None);
    }

    #[test]
    fn decodes_the_real_van_frame() {
        let cfg = Config::default();
        let fields = decode_frame(&VAN_FRAME, &cfg.vehicle);
        let get = |code: GaugeCode| fields.iter().find(|f| f.0 == code).copied().unwrap();

        let (_, raw, rpm) = get(GaugeCode::Rpm);
        assert_eq!(raw, 0x1c);
        assert_eq!(rpm, 700.0, "28 × 25 raster");
        let (_, raw, speed) = get(GaugeCode::Speed);
        assert_eq!((raw, speed), (0x00, 0.0));
        let (_, raw, inj) = get(GaugeCode::Injector);
        assert_eq!((raw, inj), (149, 18.625));
        let (_, raw, iac) = get(GaugeCode::Iac);
        assert_eq!((raw, iac), (0, 0.0));
        let (_, raw, bs2) = get(GaugeCode::Bs2);
        assert_eq!((raw, bs2), (0x8a, 138.0));
        // Remaining conversions are the shared native functions.
        let (_, raw, coolant) = get(GaugeCode::Coolant);
        assert_eq!(
            coolant,
            gauges::coolant_c(raw as u8, cfg.vehicle.coolant_invert)
        );
        let (_, raw, tps) = get(GaugeCode::Tps);
        assert_eq!(tps, gauges::tps_percent(raw as u8));
        assert_eq!(fields.len(), 12);
    }

    #[test]
    fn counter_82_reencodes_rpm() {
        let cfg = Config::default();
        let mut frame = VAN_FRAME;
        frame[0] = 82;
        frame[1] = 6;
        frame[2] = 100;
        let fields = decode_frame(&frame, &cfg.vehicle);
        let (_, _, rpm) = fields
            .iter()
            .find(|f| f.0 == GaugeCode::Rpm)
            .copied()
            .unwrap();
        assert_eq!(rpm, (6.0 * 200.0 + 100.0) / 25.0);
    }
}
