//! Toyota OBD1 CEL / diagnostic code descriptions.
//!
//! Extracted from the app (`Z/f.java` = early code set, gauge 203; `Z/g.java` =
//! standard code set, gauge 204) — see `tools/analysis/04-trip-fuel-dtc-config.md` §2.2
//! and PROTOCOL.md §5.5. Codes not present here are displayed by number.

use crate::config::EcuFamily;

/// Early codes (type 203, `cel_early_err_N`).
const EARLY: &[(u16, &str)] = &[
    (1, "Normal Condition"),
    (2, "Air Flow Meter signal"),
    (3, "Ignition signal"),
    (4, "Engine Coolant Temperature Sensor signal"),
    (5, "Oxygen Sensor"),
    (6, "RPM signal (Crank Angle Pulse)"),
    (7, "Throttle Position Sensor signal"),
    (8, "Intake Air Temperature Sensor signal"),
    (9, "Vehicle Speed Sensor signal"),
    (10, "Starter signal - circuit"),
    (11, "Switch signal - A/C switch ON during diagnosis"),
    (12, "Knock sensor (KS) - circuit"),
    (13, "Knock control - malfunction"),
    (14, "Turbocharger (TC) pressure"),
];

/// Standard codes (type 204, `cel_err_N`).
const STANDARD: &[(u16, &str)] = &[
    (11, "Engine control module (ECM) power supply"),
    (12, "Engine speed (RPM) sensor - circuit"),
    (13, "Engine speed (RPM) sensor - above 1000 rpm"),
    (14, "Ignition reference signal - no signal"),
    (16, "Transmission control signal"),
    (21, "Heated oxygen sensor (HO2S) - front circuit"),
    (22, "Engine coolant temperature (ECT) sensor circuit"),
    (23, "Intake air temperature (IAT) sensor circuit"),
    (24, "Intake air temperature (IAT) sensor circuit"),
    (25, "Mixture control - continuously lean"),
    (26, "Mixture control - continuously rich"),
    (27, "Heated oxygen sensor (HO2S) - rear circuit"),
    (28, "No. 2 Oxygen Sensor signal"),
    (31, "MAP or VAF sensor circuit"),
    (32, "Airflow meter"),
    (
        34,
        "Turbocharger (TC) wastegate pressure sensor - high pressure",
    ),
    (35, "Turbocharger (TC) - open or short on (PIM) line"),
    (41, "Throttle position (TP) sensor circuit"),
    (42, "Vehicle speed sensor (VSS) circuit"),
    (43, "Starter signal (STA) circuit"),
    (51, "Switch condition signal"),
    (52, "Knock sensor (KS) - front circuit open or short"),
    (53, "Knock control - ECU malfunction"),
    (54, "Inter-cooler ECM signal"),
    (55, "Knock sensor (KS) - rear circuit"),
    (71, "Exhaust gas recirculation (EGR) system malfunction"),
    (72, "Open circuit in fuel cut solenoid signal"),
    (78, "Fuel pump control circuit"),
    (81, "TCM communication"),
    (82, "TCM communication"),
    (83, "TCM communication"),
    (84, "TCM communication"),
    (85, "TCM communication"),
];

/// Toyota ECD (electronic diesel) codes, 1KZ-TE.
///
/// Source: Toyota publication 62582, "HiAce Repair Manual Supplement"
/// (ハイエース 修理書/追補版, Aug 1993, covers Y-KZH100G/106G/106W/110G/116G/
/// 120G/126G), chapter 2 "1KZ-TE engine", section "ECD system": diagnosis code
/// tables on pp. 2-31 (normal mode) and 2-36 (test mode). Terminal names in
/// brackets are engine-computer pins (pinout on p. 2-49).
const ECD_DIESEL: &[(u16, &str)] = &[
    (
        12,
        "RPM signal 1 - crank position sensor [TDC+/TDC-]: no crank-angle signal above 400 rpm",
    ),
    (
        13,
        "RPM signal 2 - pump speed sensor [NE+/NE-]: no NE signal above 680 rpm, or for 2 s after STA",
    ),
    (
        14,
        "Injection timing control [TCV]: timing 7 deg CA or more off target for 5 s (warm, feedback active)",
    ),
    (22, "Coolant temperature sensor circuit [THW]"),
    (24, "Intake air temperature sensor circuit [THA]"),
    (32, "Correction resistor circuit [VRP/VRT]"),
    (
        35,
        "Turbo pressure sensor circuit [PIM]: boost signal abnormally low or high",
    ),
    (39, "Fuel temperature sensor circuit [THF]"),
    (41, "Throttle position sensor circuit [IDL/VA]"),
    (42, "Vehicle speed sensor circuit [SP1]"),
    (43, "Starter signal circuit [STA] (test mode; not stored)"),
    (
        51,
        "Switch condition signal [A/C, IDL, NSW] (test mode; not stored)",
    ),
];

/// Look up a code for the configured ECU family. Diesel ECD ECUs use their
/// own table regardless of the early/standard flag, since the numbers mean
/// different faults.
pub fn describe_for(ecu: EcuFamily, early: bool, code: u16) -> Option<&'static str> {
    match ecu {
        EcuFamily::Petrol => describe(early, code),
        EcuFamily::EcdDiesel => ECD_DIESEL.iter().find(|(c, _)| *c == code).map(|(_, d)| *d),
    }
}

/// Only look up codes in the indicated family. A number can mean two different faults.
pub fn describe(early: bool, code: u16) -> Option<&'static str> {
    let table = if early { EARLY } else { STANDARD };
    table.iter().find(|(c, _)| *c == code).map(|(_, d)| *d)
}

/// Fuel pump is not a status bit on this protocol — it appears as code 78.
pub const FUEL_PUMP_NOTE: &str = "Fuel pump isn't a live status bit on this protocol — watch DTC 78 (fuel pump control circuit).";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_codes_resolve() {
        assert_eq!(
            describe(true, 4),
            Some("Engine Coolant Temperature Sensor signal")
        );
        assert_eq!(
            describe(false, 21),
            Some("Heated oxygen sensor (HO2S) - front circuit")
        );
        assert_eq!(describe(false, 78), Some("Fuel pump control circuit"));
        assert_eq!(describe(true, 999), None);
    }

    #[test]
    fn ecd_diesel_codes_follow_the_1kz_te_manual() {
        let d = |c| describe_for(EcuFamily::EcdDiesel, false, c).unwrap();
        assert!(d(13).contains("pump speed sensor"));
        assert!(d(14).contains("Injection timing"));
        assert!(d(32).contains("Correction resistor"));
        assert!(d(39).contains("Fuel temperature"));
        // the early/standard flag doesn't change the diesel table
        assert_eq!(
            describe_for(EcuFamily::EcdDiesel, true, 14),
            describe_for(EcuFamily::EcdDiesel, false, 14)
        );
        // codes not used by the ECD ECU stay unknown rather than borrowing a petrol meaning
        assert!(describe_for(EcuFamily::EcdDiesel, false, 21).is_none());
        // petrol behaviour is unchanged
        assert_eq!(
            describe_for(EcuFamily::Petrol, false, 32),
            describe(false, 32)
        );
    }

    #[test]
    fn does_not_guess_from_the_other_code_table() {
        assert!(describe(true, 41).is_none());
        assert!(describe(false, 2).is_none());
        assert_ne!(describe(true, 12), describe(false, 12));
    }
}
