//! Engineering-unit conversions for OBD1 gauge raw values.
//!
//! Ports the display math of the app's `Z.*` value classes. Provenance:
//! `tools/analysis/03-gauges-formulas.md` and `decompiled/sources/Z/*.java`
//! (all formulas quoted with file:line there). Raw values are the single data
//! byte carried by the native protocol opcodes 65–77 (framed devices) or the
//! 13-byte stream (type-1 devices).

use crate::proto::tables;
use serde::{Deserialize, Serialize};

/// Piecewise-linear interpolation with clamping at both ends — port of `Z.d.t`
/// / `X.C0078p.c()` (curve points must be x-ascending).
pub fn interp(curve: &[(f32, f32)], x: f32) -> f32 {
    let n = curve.len();
    if n == 0 {
        return 0.0;
    }
    if x <= curve[0].0 {
        return curve[0].1;
    }
    if x >= curve[n - 1].0 {
        return curve[n - 1].1;
    }
    for w in curve.windows(2) {
        let (x0, y0) = w[0];
        let (x1, y1) = w[1];
        if x >= x0 && x <= x1 {
            let dx = x1 - x0;
            if dx == 0.0 {
                return y1;
            }
            return y0 + (x - x0) * (y1 - y0) / dx;
        }
    }
    curve[n - 1].1
}

// ---------------------------------------------------------------------------
// Core OBD1 channels (raw single byte)
// ---------------------------------------------------------------------------

/// Injector opening duration (gauge 101, `Z.m`): raw × 125 µs, displayed ms.
pub fn inj_ms(raw: u8) -> f32 {
    raw as f32 * 0.125
}

/// Injector duty cycle % (`a0.b.u()`, shown when inj preset = duty mode):
/// `inj_ms / (120000/rpm) × 100`.
pub fn inj_duty_percent(raw: u8, rpm: f32) -> f32 {
    if rpm == 0.0 {
        return 0.0;
    }
    (inj_ms(raw) / (120_000.0 / rpm)) * 100.0
}

/// Ignition timing (gauge 102, `Z.l`): `−table[raw] + distr_offset`.
/// Offset is the user "distributor" setting (−15..+15, default 0).
/// Negative result = BTDC (before top dead centre), positive = ATDC.
pub fn ignition_deg(raw: u8, distr_offset: f32) -> f32 {
    -tables::IGNITION_TIMING_DEG[raw as usize] + distr_offset
}

/// IAC/ISC valve position (gauge 103, `Z.k`): raw / 2.55 → 0–100 %.
pub fn iac_percent(raw: u8) -> f32 {
    raw as f32 / 2.55
}

/// RPM (gauge 104, `Z.q`): raw × 25, with 75 → 0 "engine stopped" sentinel.
pub fn rpm(raw: u8) -> f32 {
    let v = raw as f32 * 25.0;
    if v == 75.0 { 0.0 } else { v }
}

/// VAF/MAF/MAP metering preset (`Y.t.f708y`, chosen per engine spec).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Metering {
    /// 0: "VAF (flapping AFM) 0-5v" → volts
    Vaf5v,
    /// 1: "MAP (NA Map sensor 0-166kpa)" → kPa
    MapNa,
    /// 2: "MAP (Turbo Map sensor 0-247kpa)" → kPa
    MapTurbo,
    /// 3: "MAF 0-510gr/sec max" → g/s
    Maf510,
    /// 4: "Other system 0-5v" → volts
    Other5v,
    /// 5: "3VZ-FE AFM CFM" → CFM (curve)
    Vaf3vzCfm,
    /// 6: "ST205 MAP sensor" → kPa
    MapSt205,
    /// 7: "MAF 0-100 g/s" → g/s
    Maf100,
}

/// Display unit for a metering preset (used by the TUI).
pub fn metering_unit(m: Metering) -> &'static str {
    match m {
        Metering::Vaf5v | Metering::Other5v => "V",
        Metering::MapNa | Metering::MapTurbo | Metering::MapSt205 => "kPa",
        Metering::Maf510 | Metering::Maf100 => "g/s",
        Metering::Vaf3vzCfm => "CFM",
    }
}

/// Curve for the 3VZ-FE AFM (Z/x.java `f802t`), raw → curve value (CFM·k).
const VAF_CFM_CURVE: [(f32, f32); 23] = [
    (26.0, 160.0),
    (28.0, 155.0),
    (30.0, 100.0),
    (32.0, 88.0),
    (36.0, 73.0),
    (37.0, 67.0),
    (43.0, 57.0),
    (48.0, 40.0),
    (51.0, 37.7),
    (57.0, 30.5),
    (61.0, 27.5),
    (63.0, 25.2),
    (65.0, 23.0),
    (75.0, 18.0),
    (78.0, 16.9),
    (84.0, 14.2),
    (87.0, 12.9),
    (96.0, 11.2),
    (99.0, 10.5),
    (103.0, 9.4),
    (114.0, 7.8),
    (125.0, 6.4),
    (198.0, 2.4),
];

/// VAF/MAF/MAP value (gauge 105, `Z.x`) under the selected metering preset.
pub fn metering_value(m: Metering, raw: u8) -> f32 {
    let r = raw as f32;
    match m {
        Metering::Vaf5v | Metering::Other5v => r * 0.01953125,
        Metering::MapNa => r * (166.0 / 255.0),
        Metering::MapTurbo => r * (247.0 / 255.0),
        Metering::Maf510 | Metering::Maf100 => r * 2.0,
        Metering::Vaf3vzCfm => interp(&VAF_CFM_CURVE, r) * 8.304_95e-4 * 35.3147 * 60.0,
        Metering::MapSt205 => r * 1.0901961,
    }
}

/// Coolant temperature °C (gauge 106, `Z.h`): thermistor table, indexed
/// `[255 - raw]`; the engine flag bit 1 (`f353n`) inverts the direction.
pub fn coolant_c(raw: u8, invert_direction: bool) -> f32 {
    let idx = if invert_direction {
        raw as usize
    } else {
        255 - raw as usize
    };
    tables::COOLANT_C[idx]
}

/// Celsius → Fahrenheit (`c0.a.q0`).
pub fn c_to_f(c: f32) -> f32 {
    c * 1.8 + 32.0
}

/// TPS % (gauge 107, `Z.u`): user curve (analog mode only; "digital switches"
/// mode displays no value).
pub fn tps_percent(raw: u8) -> f32 {
    interp(&tables::TPS_CURVE, raw as f32)
}

/// Vehicle speed km/h (gauge 108, `Z.s`): raw × calibration (default 1.0).
pub fn speed_kmh(raw: u8, cal: f32) -> f32 {
    raw as f32 * cal
}

/// Vehicle speed mph (parity with the app's gauge API; exercised by tests).
#[allow(dead_code)]
pub fn speed_mph(raw: u8, cal: f32) -> f32 {
    raw as f32 * 0.6213712 * cal
}

/// O2 sensor feedback / "STFT" ±% (gauges 109/110, `Z.r`) via `f786t` curve.
pub fn o2_percent(raw: u8) -> f32 {
    interp(&tables::O2_CURVE, raw as f32)
}

// ---------------------------------------------------------------------------
// BS1/BS2 ECU status bits (gauges 111/112, `Z.b`/`Z.c`)
// ---------------------------------------------------------------------------

/// BS1 status bits (`Z.b`). "invert" variants take the corresponding engine
/// flag as a parameter where the app makes the label configurable.
pub mod bs1 {
    pub fn after_start_enrichment(raw: u8) -> bool {
        raw & 1 == 1
    }
    pub fn warm_up_enrichment(raw: u8) -> bool {
        raw & 2 == 2
    }
    pub fn knocking_now(raw: u8) -> bool {
        raw & 16 == 16
    }
    /// bit 5 clear = open loop mode.
    pub fn open_loop(raw: u8) -> bool {
        raw & 32 != 32
    }
    pub fn acceleration_enrichment(raw: u8) -> bool {
        raw & 64 == 64
    }
    /// bit 7: O2 sensors bank 2 feedback on.
    pub fn o2_bank2_feedback(raw: u8) -> bool {
        raw & 128 == 128
    }
}

/// BS1 on Toyota ECD diesel ECUs (1KZ-TE): the "correction flags"
/// (補正フラグ), numbered 1-4 from bit 0, from the engine computer data page
/// of Toyota publication 62582 (HiAce Repair Manual Supplement, Aug 1993),
/// 1KZ-TE chapter p. 2-53. Bit 2 is unused.
pub mod bs1_ecd {
    /// Intake throttle sub-valve S/TH2 active.
    pub fn intake_throttle(raw: u8) -> bool {
        raw & 1 == 1
    }
    /// EGR active.
    pub fn egr(raw: u8) -> bool {
        raw & 2 == 2
    }
    /// Glow plug relay on.
    pub fn glow_relay(raw: u8) -> bool {
        raw & 8 == 8
    }
}

/// BS2 status bits (`Z.c`).
pub mod bs2 {
    pub fn starter(raw: u8) -> bool {
        raw & 1 == 1
    }
    pub fn idle_switch(raw: u8) -> bool {
        raw & 2 == 2
    }
    /// bit 2 clear = A/C on (per `Z.c.H()`, invert flag `f357r`).
    pub fn ac_on(raw: u8) -> bool {
        raw & 4 != 4
    }
    pub fn neutral_start_switch(raw: u8) -> bool {
        raw & 8 == 8
    }
    /// O2 sensor 1 rich/lean flag (polarity disputed — see notes 03 §2.9).
    pub fn o2_sensor1_flag(raw: u8) -> bool {
        raw & 16 == 16
    }
    /// O2 sensor 2 rich/lean flag.
    pub fn o2_sensor2_flag(raw: u8) -> bool {
        raw & 32 == 32
    }
    /// TE+E1 diagnostic terminal.
    pub fn te_e1(raw: u8) -> bool {
        raw & 128 == 128
    }
}

// ---------------------------------------------------------------------------
// Battery + analog channels (16-bit values from stats frames)
// ---------------------------------------------------------------------------

/// Battery voltage calibration constant (`Z.e.f753t`).
const BATT_CAL: f32 = 1.024_691_3;

/// Battery ADC → volts (gauge 201, `Z.e`): interpolated curve × calibration.
/// Display hides values below 8.5 V.
const BATTERY_CURVE: [(f32, f32); 13] = [
    (0.0, 0.0),
    (435.0, 9.27),
    (529.0, 12.1),
    (619.0, 12.2),
    (633.0, 12.4),
    (645.0, 12.62),
    (661.0, 12.9),
    (667.0, 13.05),
    (674.0, 13.2),
    (680.0, 13.35),
    (687.0, 13.5),
    (735.0, 14.6),
    (1024.0, 20.0),
];

pub fn battery_v(adc: f32) -> f32 {
    interp(&BATTERY_CURVE, adc) * BATT_CAL
}

/// Analog diagnostic channels TS/VF2/AB/VF1/TC (gauges 205/207/208/209/210,
/// `Z.w`): 10-bit ADC with 5 V reference → volts.
pub fn analog_volts(raw: u16) -> f32 {
    raw as f32 * 0.004_882_812_5
}

/// "TT" channel (gauge 206, `Z.t`): raw × 0.23255815.
pub fn tt_value(raw: u16) -> f32 {
    raw as f32 * 0.23255815
}

/// Inverse piecewise-linear interpolation (y → x), for building raw frames /
/// back-conversions — port of `Z.d.n()` (`Z/d.java:165-190`). Curve points
/// must be x-ascending; handles descending y segments.
pub fn interp_inv(curve: &[(f32, f32)], y: f32) -> f32 {
    for w in curve.windows(2) {
        let (x0, y0) = w[0];
        let (x1, y1) = w[1];
        let (lo, hi) = if y0 <= y1 { (y0, y1) } else { (y1, y0) };
        if y >= lo && y <= hi {
            if (y1 - y0).abs() < f32::EPSILON {
                return x1;
            }
            return x0 + (y - y0) * (x1 - x0) / (y1 - y0);
        }
    }
    curve[curve.len() - 1].0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interp_inv_tps() {
        // 50% on the TPS curve sits between (77,40) and (104,55): x = 77 + 10*27/15 = 95.
        assert!((interp_inv(&tables::TPS_CURVE, 50.0) - 95.0).abs() < 0.01);
        // O2 curve is y-descending: +10% -> raw 64.
        assert!((interp_inv(&tables::O2_CURVE, 10.0) - 64.0).abs() < 0.01);
    }

    #[test]
    fn interp_basics() {
        let c = [(0.0, 0.0), (10.0, 100.0)];
        assert_eq!(interp(&c, -5.0), 0.0); // clamped low
        assert_eq!(interp(&c, 15.0), 100.0); // clamped high
        assert_eq!(interp(&c, 5.0), 50.0);
    }

    #[test]
    fn injection() {
        assert!((inj_ms(8) - 1.0).abs() < 1e-6);
        assert!((inj_ms(255) - 31.875).abs() < 1e-6);
        assert!((inj_duty_percent(8, 6000.0) - 5.0).abs() < 1e-4);
        assert_eq!(inj_duty_percent(8, 0.0), 0.0);
    }

    #[test]
    fn ignition_sign_convention() {
        // raw 0 -> +30.0 (table[0] = -30.0, negated)
        assert!((ignition_deg(0, 0.0) - 30.0).abs() < 1e-4);
        // raw 255 -> -89.4 (table[255] = 89.4, negated)
        assert!((ignition_deg(255, 0.0) + 89.4).abs() < 1e-4);
        // distributor offset shifts the value
        assert!((ignition_deg(0, 2.5) - 32.5).abs() < 1e-4);
    }

    #[test]
    fn ecd_correction_flags() {
        assert!(bs1_ecd::intake_throttle(0b0000_0001));
        assert!(bs1_ecd::egr(0b0000_0010));
        assert!(bs1_ecd::glow_relay(0b0000_1000));
        assert!(!bs1_ecd::glow_relay(0b0000_0100)); // bit 2 is unused
        // the real HiAce idle capture has BS1 = 0x00: nothing active
        assert!(!bs1_ecd::intake_throttle(0) && !bs1_ecd::egr(0) && !bs1_ecd::glow_relay(0));
    }

    #[test]
    fn rpm_sentinel() {
        assert_eq!(rpm(3), 0.0); // 75 -> 0
        assert_eq!(rpm(100), 2500.0);
        assert_eq!(rpm(0), 0.0);
    }

    #[test]
    fn coolant_table() {
        // raw 128 -> 16.0 C (default direction)
        assert!((coolant_c(128, false) - 16.0).abs() < 0.1);
        // raw 255 -> table[0] = 240.0 C
        assert!((coolant_c(255, false) - 240.0).abs() < 1e-4);
        // raw 0 -> table[255] = -70.0 C
        assert!((coolant_c(0, false) + 70.0).abs() < 1e-4);
        assert!((c_to_f(100.0) - 212.0).abs() < 1e-4);
    }

    #[test]
    fn metering_presets() {
        assert!((metering_value(Metering::Vaf5v, 128) - 2.5).abs() < 1e-5);
        assert!((metering_value(Metering::MapNa, 255) - 166.0).abs() < 1e-3);
        assert!((metering_value(Metering::Maf100, 50) - 100.0).abs() < 1e-5);
        // CFM curve start: 160 * 8.30495e-4 * 35.3147 * 60
        assert!((metering_value(Metering::Vaf3vzCfm, 26) - 281.55).abs() < 0.1);
    }

    #[test]
    fn o2_curve() {
        assert_eq!(o2_percent(0), 20.0);
        assert_eq!(o2_percent(128), 0.0);
        assert_eq!(o2_percent(255), -20.0);
        assert!((o2_percent(64) - 10.0).abs() < 1e-4);
    }

    #[test]
    fn battery_interp() {
        assert_eq!(battery_v(0.0), 0.0);
        assert!((battery_v(1024.0) - 20.493_826).abs() < 1e-3);
        // mid-curve point: 661 -> 12.9 * cal
        assert!((battery_v(661.0) - 13.218_52).abs() < 1e-3);
    }

    #[test]
    fn analog_channels() {
        assert!((analog_volts(1024) - 5.0).abs() < 1e-6);
        assert!((tt_value(430) - 100.0).abs() < 0.01);
    }

    #[test]
    fn status_bits() {
        // 0b0101_0010: bit1 (WU) + bit4 (KNK) + bit6 (AE)
        let raw = 0b0101_0010u8;
        assert!(bs1::warm_up_enrichment(raw));
        assert!(bs1::knocking_now(raw));
        assert!(bs1::acceleration_enrichment(raw));
        assert!(!bs1::after_start_enrichment(raw));
        assert!(bs1::open_loop(raw)); // bit5 clear

        // 0b1000_1011: STA + IDL + NSW + TE+E1
        let raw2 = 0b1000_1011u8;
        assert!(bs2::starter(raw2));
        assert!(bs2::idle_switch(raw2));
        assert!(bs2::neutral_start_switch(raw2));
        assert!(bs2::te_e1(raw2));
        assert!(bs2::ac_on(raw2)); // bit2 clear
    }

    #[test]
    fn speed_units() {
        assert!((speed_kmh(100, 1.0) - 100.0).abs() < 1e-5);
        assert!((speed_mph(100, 1.0) - 62.13712).abs() < 1e-4);
    }
}
