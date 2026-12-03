//! Field guide — practical, home-mechanic explanations for every data point,
//! used by the Help overlay and the "Inspect Sensor" popup (Enter on a cell).
//!
//! Examples describe typical petrol-engine signals, not model-specific limits or
//! a calibration of the 1KZ-TE diesel. Consult the manual for the actual ECU.

use crate::proto::opcodes::GaugeCode;

pub struct SensorGuide {
    pub code: GaugeCode,
    pub title: &'static str,
    /// What it physically measures on the engine.
    pub measures: &'static str,
    /// Normal operating ranges (cold / idle / cruise).
    pub normal: &'static str,
    /// What high / low / stuck readings usually indicate.
    pub abnormal: &'static str,
}

pub const GUIDE: &[SensorGuide] = &[
    SensorGuide {
        code: GaugeCode::Rpm,
        title: "Engine Speed (RPM)",
        measures: "Engine revolutions per minute, picked up from the ignition/starter pulse (crank angle signal) and reported by the ECU.",
        normal: "Compare with the tachometer once warm. Idle targets and maximum engine speeds are engine-specific; the displayed RPM limit is a configurable warning, not the vehicle redline.",
        abnormal: "Hunting/fluctuating idle: vacuum leak, carboned-up IAC valve, or air in the fuel (diesel). Won't settle to idle: misadjusted TPS or dashpot. Sags under load: fuel starvation or boost/EGR issue.",
    },
    SensorGuide {
        code: GaugeCode::Injector,
        title: "Injector Pulse Width",
        measures: "On a compatible petrol ECU, the commanded injector pulse duration in milliseconds. A diesel pump-control signal is not a calibrated injector flow measurement.",
        normal: "Idle: ~1.5-2.5 ms. Light cruise: 2-4 ms. Hard acceleration / hill: 5-8+ ms. Cold start: higher until warm.",
        abnormal: "High at idle: over-fuelling (cold-start injector stuck, failing coolant-temp sensor reading cold, high fuel pressure, leaking injector). Low under load: weak pump, clogged filter, vacuum leak (petrol) or air leak (diesel). Compare across similar conditions, not absolute numbers.",
    },
    SensorGuide {
        code: GaugeCode::Ignition,
        title: "Ignition Timing",
        measures: "Timing value calculated from the ECU byte and the configured offset. Do not assume a diesel ECU reports pump timing on this channel.",
        normal: "Idle: 8-15° BTDC (petrol). Cruise: 25-35° BTDC. Note: the app/tool adds your distributor offset setting — set it in config if base timing was checked with a light.",
        abnormal: "Base timing wrong: distributor installed a tooth out or timing light check overdue. Big retard under load: knock control pulling timing (bad fuel, carbon, overheat) or knock sensor issue. Erratic: worn distributor bushings or pickup.",
    },
    SensorGuide {
        code: GaugeCode::Iac,
        title: "IAC / ISC Valve",
        measures: "Idle air control valve opening percentage — how much air the ECU is bleeding past the throttle to hold idle.",
        normal: "Warm idle: ~20-40%. Cold start: higher (50-70%). Zero at open throttle (duty switches to dashpot control).",
        abnormal: "Very high at warm idle: vacuum leak, or the ECU compensating for something (check for lean codes). Stuck/solid: carboned IAC — clean it. Zero at idle: IAC circuit dead or blocked passage.",
    },
    SensorGuide {
        code: GaugeCode::Vaf,
        title: "Air Metering (MAP / VAF / MAF)",
        measures: "Engine air load via whichever meter your engine has: manifold pressure (MAP, kPa), flapper-door airflow (VAF, volts), or hot-wire mass air (MAF, g/s). Pick the right preset in config.",
        normal: "MAP (NA): ~30-40 kPa at idle, ~95-100 kPa at full load. Turbo MAP: up to ~180-200 kPa on boost. VAF: ~0.5-1.0 V at idle rising to 4+ V at full throttle. MAF: idle ~5-15 g/s, WOT 60-100+ g/s.",
        abnormal: "MAP high at idle / low at WOT: intake restriction or cam timing. Idle MAP chasing 60+: vacuum leak. VAF voltage jumpy with key-on engine-off: worn resistive track. MAF idle >20 g/s: dirty element or leak downstream of the meter.",
    },
    SensorGuide {
        code: GaugeCode::Coolant,
        title: "Coolant Temperature (ECT)",
        measures: "Engine coolant temperature from the ECU's thermistor, at the water outlet.",
        normal: "Cold start = ambient (10-30°C). Warms to 80-95°C within ~5-10 minutes of driving and holds there. Fans/thermostat management keeps it under ~100°C.",
        abnormal: "Never warms up: thermostat stuck open (diesel takes forever — check). Creeps up at idle but drops at speed: weak fan(s) or low airflow. Creeps up at speed: radiator blocked, water pump, or (worse) head gasket. Spikes/drops suddenly: air pocket — bleed the system. 100°C+ = back off and let it cool.",
    },
    SensorGuide {
        code: GaugeCode::Tps,
        title: "Throttle Position (TPS)",
        measures: "How far the throttle plate is open, as a percentage of travel.",
        normal: "0-2% closed (foot off), rising smoothly to ~100% at full travel. Base idle switch should click just off closed.",
        abnormal: "Doesn't reach 0: cable/throttle stop misadjusted or TPS rotated. Doesn't reach 100: cable stretch — you're not getting full power. Jumpy/blank spots: worn TPS track — replace. Reads 40%+ with foot off: check for a stuck idle-up (A/C, cold start) or wrong TPS calibration.",
    },
    SensorGuide {
        code: GaugeCode::Speed,
        title: "Vehicle Speed (VSS)",
        measures: "Road speed from the speed sensor in the gearbox/dash, km/h.",
        normal: "Tracks your dash speedo (within a few %). 100 km/h ≈ 62 mph.",
        abnormal: "Zero while moving: VSS, wiring, or (older vans) broken speedo cable — your trip meter and fuel economy calcs will read wrong too. Erratic: dirty connector or dying sensor. Over-reads: mismatched tyres/diff — set speed calibration in config.",
    },
    SensorGuide {
        code: GaugeCode::O2Bank1,
        title: "Oxygen Sensor Feedback #1 (O2 / VF1)",
        measures: "The ECU’s bank-1 mixture feedback channel, scaled to a percentage. It is neither a wideband air/fuel reading nor the separate VF1 voltage.",
        normal: "Swings rich/lean about once a second at warm cruise (±10-20%), settles near 0 at steady state. VF1 voltage around 2.5 V ± 1 V at cruise.",
        abnormal: "A fixed value may mean open-loop operation or an unsupported channel. Check the ECU mode and vehicle-specific service data before diagnosing the sensor.",
    },
    SensorGuide {
        code: GaugeCode::O2Bank2,
        title: "Oxygen Sensor Feedback #2",
        measures: "Second feedback channel if the ECU provides it. The adapter value alone does not identify the physical sensor or its location.",
        normal: "Same behaviour as #1: oscillates at warm cruise, settles at steady state.",
        abnormal: "A flat or missing second channel can be normal on an ECU that does not report it. Identify the bank and operating mode in the service manual before comparing it with bank 1.",
    },
    SensorGuide {
        code: GaugeCode::Bs1,
        title: "ECU Status Flags (BS1)",
        measures: "Bit field of what the ECU is doing right now: after-start enrichment, warm-up enrichment, knock, open/closed loop, acceleration enrichment, O2 bank-2 feedback.",
        normal: "Warm cruise: closed loop ON, others off. Cold or hard acceleration: enrichments momentarily ON. Occasional knock blips on bad fuel are normal.",
        abnormal: "Stuck open loop at warm cruise: O2 sensor or coolant-temp signal — the ECU gave up learning. Knock flag dancing constantly: bad fuel, over-advanced timing, or knock sensor sensing something real (even loose brackets!).",
    },
    SensorGuide {
        code: GaugeCode::Bs2,
        title: "ECU Switch Flags (BS2)",
        measures: "Switch states seen by the ECU: starter (STA), idle switch (IDL), A/C request, neutral start (NSW), O2 rich/lean flags, TE+E1 diagnostic terminal.",
        normal: "IDL: on with foot off, off when driving. STA: on only while cranking. NSW: neutral/park only (autos).",
        abnormal: "IDL never shows: idle switch/adjustment — hurts idle quality. STA on while running: wiring/ignition switch. A/C flag toggling with no A/C: wiring or the ECU's idle-up logic. NSW wrong on an auto: the ECU won't control idle-down properly.",
    },
    SensorGuide {
        code: GaugeCode::Battery,
        title: "Battery / Supply Voltage",
        measures: "Supply voltage at the adapter (roughly battery voltage).",
        normal: "Engine off: 12.4-12.7 V healthy. Running: 13.5-14.8 V (charging). Cranking can dip to 10-11 V briefly.",
        abnormal: "Running below 13 V: alternator, belt, or wiring — this van runs the glow system too, so watch it on cold mornings. Above 15 V: regulator overcharging — cooks batteries. The CEL readout needs >10 V, so a dying battery shows up here first.",
    },
    SensorGuide {
        code: GaugeCode::Ts,
        title: "TS — Diagnostic Terminal",
        measures: "Toyota diagnostic channel TS: a service-terminal voltage the reader samples while the ECU runs its self-tests (used for timing/diagnostic mode checks).",
        normal: "Steady mid-range voltage while the ECU is in normal mode; changes when diagnostic mode is triggered.",
        abnormal: "Unusual to read meaningfully without invoking diagnostic mode. If wild, suspect reader wiring — not the engine.",
    },
    SensorGuide {
        code: GaugeCode::Tt,
        title: "TT — Diagnostic Channel",
        measures: "Toyota diagnostic channel TT — a secondary test-line sample from the same self-test machinery.",
        normal: "Stable, unremarkable values during normal running.",
        abnormal: "Wander along with TS → usually reader-side. Compare with TS behaviour before condemning anything.",
    },
    SensorGuide {
        code: GaugeCode::Vf2,
        title: "VF2 — Fuel Trim Feedback (2nd)",
        measures: "Second VF feedback line (bank 2 / late-model ECUs): the ECU's mixture-trim voltage.",
        normal: "Similar to VF1: ~2.5 V ±1 V cycling at warm cruise.",
        abnormal: "Flat-lined while VF1 moves: sensor/line issue or not fitted on your van (many are single-bank — zero readings are fine).",
    },
    SensorGuide {
        code: GaugeCode::Vf1,
        title: "VF1 — Fuel Trim Feedback (1st)",
        measures: "The classic Toyota fuel-trim voltage: the ECU tells the reader how far it's correcting mixture (higher = leaner correction demand, roughly).",
        normal: "Cycles around 2.5 V at warm cruise; drifts a little with load.",
        abnormal: "Pinned high (~4-5 V): ECU adding fuel — vacuum leak/weak pump. Pinned low: removing fuel — rich condition. Frozen: the ECU isn't trimming — O2 circuit fault.",
    },
    SensorGuide {
        code: GaugeCode::Ab,
        title: "AB — Diagnostic Channel",
        measures: "Toyota diagnostic channel AB — an auxiliary test point sampled by the reader.",
        normal: "Quiet and slow-moving in normal operation.",
        abnormal: "Rarely meaningful alone; compare against its siblings (TS/TT/TC). Erratic = reader side.",
    },
    SensorGuide {
        code: GaugeCode::Tc,
        title: "TC — Diagnostic Terminal",
        measures: "Voltage reported on the adapter’s TC channel. Pin function varies with the ECU; the displayed reading is not an instruction to bridge diagnostic terminals.",
        normal: "Static voltage until service mode is invoked.",
        abnormal: "Check the adapter setup and the wiring diagram for your exact model before interpreting this channel.",
    },
    SensorGuide {
        code: GaugeCode::Ecu,
        title: "ECU Identifier",
        measures: "Raw ECU-type byte reported by the reader — identifies which ECU family answered.",
        normal: "Constant for your van.",
        abnormal: "Changing values mid-session: loose reader connector or interference — everything else will look flaky too.",
    },
];

/// Look up the guide entry for a gauge.
pub fn guide(code: GaugeCode) -> Option<&'static SensorGuide> {
    GUIDE.iter().find(|g| g.code == code)
}

/// Case-insensitive search across titles + text (for the help overlay).
pub fn search(query: &str) -> Vec<&'static SensorGuide> {
    let q = query.to_lowercase();
    GUIDE
        .iter()
        .filter(|g| {
            g.title.to_lowercase().contains(&q)
                || g.measures.to_lowercase().contains(&q)
                || g.normal.to_lowercase().contains(&q)
                || g.abnormal.to_lowercase().contains(&q)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coverage_for_core_gauges() {
        for code in [
            GaugeCode::Rpm,
            GaugeCode::Injector,
            GaugeCode::Ignition,
            GaugeCode::Iac,
            GaugeCode::Vaf,
            GaugeCode::Coolant,
            GaugeCode::Tps,
            GaugeCode::Speed,
            GaugeCode::O2Bank1,
            GaugeCode::O2Bank2,
            GaugeCode::Bs1,
            GaugeCode::Bs2,
            GaugeCode::Battery,
        ] {
            assert!(guide(code).is_some(), "missing guide for {code:?}");
        }
    }

    #[test]
    fn search_matches_the_normal_range_text_too() {
        // A pasted sentence from the sensor’s "normal" row should find its entry.
        let g = guide(GaugeCode::Rpm).unwrap();
        assert!(search(g.normal).iter().any(|entry| entry.code == g.code));
    }

    #[test]
    fn search_finds_things() {
        assert!(!search("thermostat").is_empty());
        assert!(!search("O2").is_empty());
        assert!(search("zzzz-no-such-thing").is_empty());
    }
}
