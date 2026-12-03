//! Frame payload decoding — classify opcodes and extract values.
//!
//! Mirrors the reader classes `X/C0073k.java` / `X/C0074l.java` (see PROTOCOL.md
//! §2.5/§2.6). Input: a frame payload as returned by `frame::FrameParser`
//! (i.e. starts at the opcode byte, excludes the two LEN bytes and the CRC).

use crate::proto::opcodes::{GaugeCode, Opcode};

/// A decoded frame, classified by opcode.
#[derive(Debug, Clone, PartialEq)]
pub enum Decoded {
    /// A single-value channel frame; may carry extra async fields.
    Gauge {
        code: GaugeCode,
        raw: u8,
        fields: Vec<(GaugeCode, u16)>,
        warning: u8,
    },
    /// CEL fault code (opcodes 6/7). `stored` = came from long-term memory.
    Cel {
        stored: bool,
        code: u8,
    },
    /// Config reply (opcode 4) — raw config bytes (see PROTOCOL §2.4).
    Config(Vec<u8>),
    /// Device temperature (opcode 14).
    DeviceTemp(u8),
    /// Supply voltage, u32 big-endian (opcode 15).
    Vcc(u32),
    /// Fan data (opcode 33).
    FanData(Vec<u8>),
    /// Simple ack for opcodes 8-11, 13, 32, 34, 35 — carries one value byte.
    Ack {
        opcode: u8,
        value: u8,
    },
    /// PING acknowledgement (opcode 12).
    PingAck,
    /// EMPTY ('S', opcode 83) — only async fields, nothing new.
    Empty {
        fields: Vec<(GaugeCode, u16)>,
        warning: u8,
    },
    Unknown(u8),
}

/// Parse the async block that rides on channel frames 65-77 and 83.
///
/// Layout per PROTOCOL §2.6 — payload indices (frame index − 2):
/// `2..=17` fixed fields, triplets at `19`, `26`, `33`. Returns the present
/// values (0xFFFF = absent is skipped) and the warning flag (0/1/2).
pub fn parse_async_block(payload: &[u8]) -> (Vec<(GaugeCode, u16)>, u8) {
    let get = |i: usize| -> u16 {
        if i + 1 < payload.len() {
            ((payload[i] as u16) << 8) | payload[i + 1] as u16
        } else {
            0xFFFF
        }
    };
    let mut fields = Vec::new();
    let mut push = |code: GaugeCode, idx: usize| {
        let v = get(idx);
        if v != 0xFFFF {
            fields.push((code, v));
        }
    };
    push(GaugeCode::Battery, 2);
    push(GaugeCode::Ts, 4);
    push(GaugeCode::Tt, 6);
    push(GaugeCode::Vf2, 8);
    push(GaugeCode::Ab, 10);
    push(GaugeCode::Vf1, 14);
    push(GaugeCode::Tc, 16);

    // warning flag (frame[14], frame[15] = payload[12], payload[13]) — two bytes
    let mut warning = 0u8;
    let (w_hi, w_lo) = (
        payload.get(12).copied().unwrap_or(0xFF),
        payload.get(13).copied().unwrap_or(0xFF),
    );
    if (w_hi, w_lo) != (0xFF, 0xFF) {
        warning = if w_hi != 0 {
            1
        } else if w_lo != 0 {
            2
        } else {
            0
        };
    }

    // curve-channel triplets at payload[19], [26], [33]:
    //   [type][A_hi][A_lo][div][C_hi][C_lo] + 1 pad byte
    for off in [19usize, 26, 33] {
        if off + 5 >= payload.len() {
            continue;
        }
        let code = match payload[off] {
            0 => GaugeCode::Ts,
            1 => GaugeCode::Tc,
            2 => GaugeCode::Vf2,
            _ => continue,
        };
        let c = get(off + 4);
        if c != 0xFFFF {
            fields.push((code, c));
        }
    }

    (fields, warning)
}

/// Decode one frame payload into a [`Decoded`] event.
pub fn decode_payload(payload: &[u8]) -> Decoded {
    let Some(&op) = payload.first() else {
        return Decoded::Unknown(0);
    };
    let val = |i: usize| payload.get(i).copied().unwrap_or(0);
    match Opcode::from_byte(op) {
        Opcode::PingAck => Decoded::PingAck,
        Opcode::CelAsync => Decoded::Cel {
            stored: op == 7,
            code: val(1),
        },
        Opcode::DevConfig => Decoded::Config(payload[1..].to_vec()),
        Opcode::GetTemp => Decoded::DeviceTemp(val(4)),
        Opcode::GetVcc => Decoded::Vcc(
            ((val(1) as u32) << 24)
                | ((val(2) as u32) << 16)
                | ((val(3) as u32) << 8)
                | val(4) as u32,
        ),
        Opcode::FanData => Decoded::FanData(payload[1..].to_vec()),
        Opcode::Empty => {
            let (fields, warning) = parse_async_block(payload);
            Decoded::Empty { fields, warning }
        }
        _ => {
            if let Some(code) = Opcode::from_byte(op).single_value_gauge() {
                let (fields, warning) = parse_async_block(payload);
                Decoded::Gauge {
                    code,
                    raw: val(1),
                    fields,
                    warning,
                }
            } else if matches!(op, 8..=11 | 13 | 32 | 34 | 35) {
                Decoded::Ack {
                    opcode: op,
                    value: val(1),
                }
            } else {
                Decoded::Unknown(op)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mock::MockAdapter;

    #[test]
    fn decode_channel_frame_with_block() {
        let mock = MockAdapter::new(1);
        let fields = mock.async_fields();
        let mut payload = vec![69u8, 100]; // RPM frame
        payload.extend_from_slice(&fields);
        let dec = decode_payload(&payload);
        match dec {
            Decoded::Gauge {
                code,
                raw,
                fields,
                warning,
            } => {
                assert_eq!(code, GaugeCode::Rpm);
                assert_eq!(raw, 100);
                assert!(
                    fields
                        .iter()
                        .any(|(c, v)| *c == GaugeCode::Battery && *v == 668)
                );
                assert!(
                    fields
                        .iter()
                        .any(|(c, v)| *c == GaugeCode::Vf1 && *v == 512)
                );
                assert_eq!(warning, 0);
            }
            other => panic!("unexpected: {other:?}"),
        }
    }

    #[test]
    fn decode_cel_variants() {
        assert_eq!(
            decode_payload(&[6, 31]),
            Decoded::Cel {
                stored: false,
                code: 31
            }
        );
        assert_eq!(
            decode_payload(&[7, 131]),
            Decoded::Cel {
                stored: true,
                code: 131
            }
        );
    }

    #[test]
    fn decode_ack_and_ping() {
        assert_eq!(
            decode_payload(&[8, 1]),
            Decoded::Ack {
                opcode: 8,
                value: 1
            }
        );
        assert_eq!(decode_payload(&[12]), Decoded::PingAck);
        assert_eq!(
            decode_payload(&[13, 5]),
            Decoded::Ack {
                opcode: 13,
                value: 5
            }
        );
    }

    #[test]
    fn decode_vcc_and_temp() {
        // opcode 15: u32 BE at payload[1..5]
        assert_eq!(
            decode_payload(&[15, 0x00, 0x00, 0x2C, 0x9C]),
            Decoded::Vcc(0x2C9C)
        );
        assert_eq!(decode_payload(&[14, 0, 0, 0, 42]), Decoded::DeviceTemp(42));
    }

    #[test]
    fn absent_fields_skipped() {
        // A bare RPM frame with no block: no fields beyond length.
        let dec = decode_payload(&[69, 100]);
        match dec {
            Decoded::Gauge { fields, .. } => assert!(fields.is_empty()),
            other => panic!("unexpected: {other:?}"),
        }
    }
}
