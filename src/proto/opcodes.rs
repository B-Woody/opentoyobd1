//! Native protocol opcodes (see PROTOCOL.md §2.3) and gauge-code table (§3).

/// RX opcode — first payload byte of a native frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Opcode {
    UnknownCommand,  // 0
    PwdRequest,      // 2
    PwdConfirmation, // 3
    DevConfig,       // 4
    NoCelAsync,      // 5
    CelAsync,        // 6/7 — 7 carries a counter flag
    Ack(u8),         // 8..=11 — value in frame[3]
    PingAck,         // 12
    StatsFrame,      // 13, 32, 34, 35 — ack carrying a value byte (legacy name)
    GetTemp,         // 14
    GetVcc,          // 15
    FanData,         // 33
    EcuData,         // 65
    InjData,         // 66
    IgnData,         // 67
    IacData,         // 68
    RpmData,         // 69
    VafData,         // 70
    EctData,         // 71
    TpsData,         // 72
    SpeedData,       // 73
    Ox1Data,         // 74
    Ox2Data,         // 75
    Bs1Data,         // 76
    Bs2Data,         // 77
    Empty,           // 83 ('S') — nothing new
}

impl Opcode {
    pub fn from_byte(b: u8) -> Opcode {
        match b {
            0 => Opcode::UnknownCommand,
            2 => Opcode::PwdRequest,
            3 => Opcode::PwdConfirmation,
            4 => Opcode::DevConfig,
            5 => Opcode::NoCelAsync,
            6 | 7 => Opcode::CelAsync,
            8..=11 => Opcode::Ack(b),
            12 => Opcode::PingAck,
            13 | 32 | 34 | 35 => Opcode::StatsFrame,
            14 => Opcode::GetTemp,
            15 => Opcode::GetVcc,
            33 => Opcode::FanData,
            65 => Opcode::EcuData,
            66 => Opcode::InjData,
            67 => Opcode::IgnData,
            68 => Opcode::IacData,
            69 => Opcode::RpmData,
            70 => Opcode::VafData,
            71 => Opcode::EctData,
            72 => Opcode::TpsData,
            73 => Opcode::SpeedData,
            74 => Opcode::Ox1Data,
            75 => Opcode::Ox2Data,
            76 => Opcode::Bs1Data,
            77 => Opcode::Bs2Data,
            83 => Opcode::Empty,
            _ => Opcode::UnknownCommand,
        }
    }

    /// True for opcodes that carry a single raw gauge byte at frame[3].
    pub fn single_value_gauge(self) -> Option<GaugeCode> {
        Some(match self {
            Opcode::EcuData => GaugeCode::Ecu,
            Opcode::InjData => GaugeCode::Injector,
            Opcode::IgnData => GaugeCode::Ignition,
            Opcode::IacData => GaugeCode::Iac,
            Opcode::RpmData => GaugeCode::Rpm,
            Opcode::VafData => GaugeCode::Vaf,
            Opcode::EctData => GaugeCode::Coolant,
            Opcode::TpsData => GaugeCode::Tps,
            Opcode::SpeedData => GaugeCode::Speed,
            Opcode::Ox1Data => GaugeCode::O2Bank1,
            Opcode::Ox2Data => GaugeCode::O2Bank2,
            Opcode::Bs1Data => GaugeCode::Bs1,
            Opcode::Bs2Data => GaugeCode::Bs2,
            _ => return None,
        })
    }
}

/// App-internal gauge codes (`f739g`), see PROTOCOL.md §3.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GaugeCode {
    // Primary gauges (single raw byte)
    Injector = 101,
    Ignition = 102,
    Iac = 103,
    Rpm = 104,
    Vaf = 105,
    Coolant = 106,
    Tps = 107,
    Speed = 108,
    O2Bank1 = 109,
    O2Bank2 = 110,
    Bs1 = 111,
    Bs2 = 112,
    Ecu = 113,
    // Async-block special channels (Z.d novel names)
    Battery = 201,
    /// Fan-controller feature — protocol-complete; our decoders don't emit it.
    #[allow(dead_code)]
    FanControl = 202,
    #[allow(dead_code)]
    CelEvent = 203,
    #[allow(dead_code)]
    CelCounter = 204,
    Ts = 205,
    Tt = 206,
    Vf2 = 207,
    Ab = 208,
    Vf1 = 209,
    Tc = 210,
    #[allow(dead_code)]
    GpsSpeed = 211,
    #[allow(dead_code)]
    FuelConsumption = 212,
    #[allow(dead_code)]
    Gear = 213,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn single_value_mapping() {
        assert_eq!(
            Opcode::from_byte(69).single_value_gauge(),
            Some(GaugeCode::Rpm)
        );
        assert_eq!(
            Opcode::from_byte(71).single_value_gauge(),
            Some(GaugeCode::Coolant)
        );
        assert_eq!(Opcode::from_byte(12).single_value_gauge(), None);
    }

    #[test]
    fn ack_range() {
        assert_eq!(Opcode::from_byte(8), Opcode::Ack(8));
        assert_eq!(Opcode::from_byte(11), Opcode::Ack(11));
    }
}
