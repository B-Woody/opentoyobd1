//! Simulated Toyota OBD1 adapter for `--mock` mode.
//!
//! Emits wire-level native-protocol frames — the same bytes a real type-3
//! (TOYOCOM-style) adapter streams — so the whole pipeline (frame parser →
//! gauge math → UI) runs identically with or without hardware.
//!
//! Model: cold start (~18 °C coolant) → warm-up to ~88 °C, idle ~800 rpm with
//! a wandering drive cycle (periodic "pull"), speed following rpm, sensible
//! injector ms / ignition / IAC / VAF / O2 dynamics, plus a scripted CEL
//! (fault-code) episode every ~90 s. Battery + VF1 ride along in the periodic
//! stats frames.

use crate::proto::frame::encode_frame;
use crate::proto::gauges::interp_inv;
use crate::proto::tables;
use rand::rngs::StdRng;
use rand::{RngExt, SeedableRng};

pub struct MockAdapter {
    rng: StdRng,
    t: f32,
    rpm: f32,
    coolant_c: f32,
    speed_kmh: f32,
    throttle_pct: f32,
    inj_ms: f32,
    ign_deg: f32,
    iac_pct: f32,
    vaf_v: f32,
    o2_phase: f32,
    /// Public for tests: next scripted fault time.
    pub cel_next: f32,
    odo_km: f64,
    fuel_l: f64,
    ticks: u64,
}

impl MockAdapter {
    pub fn new(seed: u64) -> Self {
        Self {
            rng: StdRng::seed_from_u64(seed),
            t: 0.0,
            rpm: 820.0,
            coolant_c: 18.0,
            speed_kmh: 0.0,
            throttle_pct: 2.0,
            inj_ms: 1.6,
            ign_deg: 10.0,
            iac_pct: 32.0,
            vaf_v: 0.9,
            o2_phase: 0.0,
            cel_next: 25.0,
            odo_km: 0.0,
            fuel_l: 0.0,
            ticks: 0,
        }
    }

    /// Advance the simulation by `dt` seconds; returns wire bytes to feed to
    /// the reader (a concatenation of complete frames).
    pub fn tick(&mut self, dt: f32) -> Vec<u8> {
        let dt = dt.clamp(0.001, 0.5);
        self.t += dt;
        self.ticks += 1;

        // --- drive cycle -------------------------------------------------
        let r: f32 = self.rng.random_range(-1.0..1.0);
        let wander = (self.t / 9.0).sin() * 0.5 + 0.5; // 0..1, ~57 s period
        let pull = if (self.t % 45.0) < 6.0 { 0.6 } else { 0.0 };
        let target = (4.0 + 22.0 * wander + 55.0 * pull + r * 2.0).clamp(0.0, 88.0);
        self.throttle_pct += (target - self.throttle_pct) * (dt * 2.0).min(1.0);

        let rpm_target = 800.0 + self.throttle_pct * 42.0 + r * 40.0;
        self.rpm += (rpm_target - self.rpm) * (dt * 1.6).min(1.0);

        let spd_target = ((self.rpm - 820.0).max(0.0) * 0.028).min(110.0);
        self.speed_kmh += (spd_target - self.speed_kmh) * (dt * 0.35).min(1.0);
        self.odo_km += self.speed_kmh as f64 * dt as f64 / 3600.0;

        self.coolant_c += (88.0 - self.coolant_c) * (dt / 90.0) + (self.rpm / 6000.0) * dt * 0.02;

        self.inj_ms = (1.1 + self.rpm / 1000.0 * 0.55 + self.throttle_pct * 0.055 + r * 0.08)
            .clamp(0.6, 25.0);
        self.ign_deg = (12.0 + self.rpm / 1200.0 - self.throttle_pct * 0.09).clamp(-10.0, 45.0);
        self.iac_pct = (34.0 - self.throttle_pct * 0.15).clamp(4.0, 80.0);
        self.vaf_v = (0.7 + self.rpm / 6500.0 * 2.8).min(4.9);
        self.o2_phase += dt * 2.5;

        // Fuel integration — same formula as PROTOCOL §6 (155 cc/min, 4 cyl, 1 event).
        let fuel_cc = self.inj_ms * (155.0 / 60000.0) * 4.0 * 1.0 * 0.5 * (self.rpm / 60.0) * dt;
        self.fuel_l += fuel_cc as f64 / 1000.0;

        // --- emit frames ---------------------------------------------------
        let mut out = Vec::new();

        if self.ticks.is_multiple_of(8) {
            // periodically the RPM frame carries the full async block
            // (battery/VF1/trip channels) per PROTOCOL §2.6
            let mut p = vec![69u8, Self::rpm_raw(self.rpm)];
            p.extend_from_slice(&self.async_fields());
            out.extend_from_slice(&encode_frame(&p));
        } else {
            out.extend_from_slice(&encode_frame(&[69, Self::rpm_raw(self.rpm)]));
        }
        out.extend_from_slice(&encode_frame(&[66, Self::inj_raw(self.inj_ms)]));
        out.extend_from_slice(&encode_frame(&[67, Self::ign_raw(self.ign_deg)]));
        out.extend_from_slice(&encode_frame(&[71, Self::coolant_raw(self.coolant_c)]));
        out.extend_from_slice(&encode_frame(&[72, Self::tps_raw(self.throttle_pct)]));
        out.extend_from_slice(&encode_frame(&[73, self.speed_kmh.clamp(0.0, 255.0) as u8]));
        out.extend_from_slice(&encode_frame(&[70, Self::vaf_raw(self.vaf_v)]));
        out.extend_from_slice(&encode_frame(&[
            68,
            (self.iac_pct * 2.55).clamp(0.0, 255.0) as u8,
        ]));
        out.extend_from_slice(&encode_frame(&[
            74,
            Self::o2_raw(10.0 * (self.o2_phase).sin()),
        ]));
        out.extend_from_slice(&encode_frame(&[
            75,
            Self::o2_raw(10.0 * (self.o2_phase + 0.4).sin()),
        ]));
        out.extend_from_slice(&encode_frame(&[76, Self::bs1_bits()]));
        out.extend_from_slice(&encode_frame(&[77, Self::bs2_bits(self.throttle_pct)]));

        // scripted CEL episode every ~90 s: 3 s of live blips then one stored code
        if self.t >= self.cel_next {
            if self.t < self.cel_next + 3.0 {
                out.extend_from_slice(&encode_frame(&[6, 31])); // live code 31
            } else {
                out.extend_from_slice(&encode_frame(&[7, 100 + 31])); // stored code 31
                self.cel_next += 90.0;
            }
        }

        out
    }

    // --- raw-value encoders (inverse of src/proto/gauges.rs) ----------------

    fn rpm_raw(rpm: f32) -> u8 {
        let r = (rpm / 25.0).round().clamp(0.0, 255.0) as u8;
        if r == 3 {
            4 // avoid the 75-rpm "engine stopped" sentinel
        } else {
            r
        }
    }

    fn inj_raw(ms: f32) -> u8 {
        (ms / 0.125).round().clamp(0.0, 255.0) as u8
    }

    /// Inverse of `ignition_deg` (offset 0): find table index whose display
    /// value (−table[i]) is closest to `deg`.
    fn ign_raw(deg: f32) -> u8 {
        let target = -deg;
        let mut best = 0usize;
        let mut best_err = f32::MAX;
        for (i, v) in tables::IGNITION_TIMING_DEG.iter().take(255).enumerate() {
            let e = (v - target).abs();
            if e < best_err {
                best_err = e;
                best = i;
            }
        }
        best as u8
    }

    /// Inverse of `coolant_c` (default direction): raw = 255 − index.
    fn coolant_raw(c: f32) -> u8 {
        let mut best = 0usize;
        let mut best_err = f32::MAX;
        for (i, v) in tables::COOLANT_C.iter().enumerate() {
            let e = (v - c).abs();
            if e < best_err {
                best_err = e;
                best = i;
            }
        }
        (255 - best) as u8
    }

    fn tps_raw(pct: f32) -> u8 {
        interp_inv(&tables::TPS_CURVE, pct)
            .round()
            .clamp(0.0, 255.0) as u8
    }

    fn vaf_raw(v: f32) -> u8 {
        (v / 0.01953125).round().clamp(0.0, 255.0) as u8
    }

    fn o2_raw(pct: f32) -> u8 {
        interp_inv(&tables::O2_CURVE, pct).round().clamp(0.0, 255.0) as u8
    }

    fn bs1_bits() -> u8 {
        // closed loop (bit5 set); enrichment/knock bits off
        0b0010_0000
    }

    fn bs2_bits(throttle_pct: f32) -> u8 {
        // bit2 set => A/C reported OFF; idle switch (bit1) on at idle
        let mut b = 0b0000_0100u8;
        if throttle_pct < 6.0 {
            b |= 0b0000_0010;
        }
        b
    }

    /// Async block fields per PROTOCOL §2.6 — appended after payload[0..2] of a
    /// channel frame (they land at frame[4..]). 37 bytes.
    pub(crate) fn async_fields(&self) -> Vec<u8> {
        let mut p: Vec<u8> = Vec::new();
        let word = |p: &mut Vec<u8>, v: u16| {
            p.push((v >> 8) as u8);
            p.push((v & 0xff) as u8);
        };
        // payload[2..=17] == frame[4..=19]
        word(&mut p, 668); // 201 battery ADC (~13.2 V)
        word(&mut p, 0xFFFF); // 205 TS
        word(&mut p, 0xFFFF); // 206 TT
        word(&mut p, 0xFFFF); // 207 VF2
        word(&mut p, 0xFFFF); // 208 AB
        p.push(0);
        p.push(0); // 14/15 warning flag: none
        word(&mut p, 512); // 209 VF1 ≈ 2.50 V
        word(&mut p, 0xFFFF); // 210 TC
        p.push(0xFF); // pad to payload[19]
        // triplet 1 (payload[19], type 0 = TS)
        p.push(0);
        word(&mut p, (self.odo_km * 10.0).min(60000.0) as u16);
        p.push(10);
        word(&mut p, (self.fuel_l * 100.0).min(60000.0) as u16);
        p.push(0xFF); // pad to payload[26]
        // triplet 2 (payload[26], type 2 = VF2)
        p.push(2);
        word(&mut p, 2000);
        p.push(10);
        word(&mut p, 1800);
        p.push(0xFF); // pad to payload[33]
        // triplet 3 (payload[33], type 1 = TC)
        p.push(1);
        word(&mut p, 3000);
        p.push(10);
        word(&mut p, 2800);
        p
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proto::frame::FrameParser;
    use std::collections::HashSet;

    #[test]
    fn emissions_parse_and_crc_ok() {
        let mut m = MockAdapter::new(42);
        let mut p = FrameParser::new();
        for _ in 0..200 {
            p.push(&m.tick(0.1));
        }
        let mut ops = HashSet::new();
        let mut frames = 0;
        while let Some(payload) = p.next_frame().expect("all frames must pass CRC") {
            ops.insert(payload[0]);
            frames += 1;
        }
        assert!(frames > 500, "expected many frames, got {frames}");
        for op in [69u8, 66, 67, 71, 72, 73, 70, 68, 74, 75, 76, 77] {
            assert!(ops.contains(&op), "missing opcode {op}");
        }
    }

    #[test]
    fn engine_warms_and_drives() {
        let mut m = MockAdapter::new(7);
        let c0 = m.coolant_c;
        for _ in 0..3000 {
            let _ = m.tick(0.05); // 150 s
        }
        assert!(
            m.coolant_c > c0 + 20.0,
            "coolant should warm: {c0} -> {}",
            m.coolant_c
        );
        assert!(m.coolant_c < 100.0);
        assert!(m.rpm > 600.0 && m.rpm < 7000.0, "rpm sane: {}", m.rpm);
        assert!(m.odo_km > 0.0, "odometer should advance");
        assert!(m.fuel_l > 0.0, "fuel should be consumed");
    }

    #[test]
    fn scripted_cel_fault() {
        let mut m = MockAdapter::new(1);
        m.cel_next = 5.0;
        let mut p = FrameParser::new();
        for _ in 0..2000 {
            p.push(&m.tick(0.05)); // 100 s
        }
        let mut saw_live = false;
        let mut saw_stored = false;
        while let Some(f) = p.next_frame().expect("crc") {
            if f[0] == 6 {
                saw_live = true;
            }
            if f[0] == 7 {
                saw_stored = true;
            }
        }
        assert!(saw_live, "expected live CEL blips");
        assert!(saw_stored, "expected stored CEL frame");
    }
}
