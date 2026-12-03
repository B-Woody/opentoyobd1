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
    /// CEL fault code (opcodes 6/7); the flag selects the early code table, not fault age.
    Cel {
        early: bool,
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
    let warning = match payload.get(12..14) {
        None | Some([0xff, 0xff] | [0, 0]) => 0,
        Some([0, _]) => 2,
        Some(_) => 1,
    };

    // curve-channel triplets at payload[19], [26], [33]:
    //   [type][A_hi][A_lo][div][C_hi][C_lo] + 1 pad byte
    for off in [19usize, 26, 33] {
        if off + 5 >= payload.len() || get(off + 1) == 0xffff {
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
    match (Opcode::from_byte(op), &payload[1..]) {
        (Opcode::PingAck, _) => Decoded::PingAck,
        (Opcode::CelAsync, &[raw, ..]) => {
            // Either opcode uses the same discriminator (X/C0073k.java:68–109).
            let early = raw >= 100;
            Decoded::Cel {
                early,
                code: if early { raw - 100 } else { raw },
            }
        }
        (Opcode::DevConfig, args) => Decoded::Config(args.to_vec()),
        (Opcode::GetTemp, &[_, _, _, temp, ..]) => Decoded::DeviceTemp(temp),
        (Opcode::GetVcc, &[a, b, c, d, ..]) => Decoded::Vcc(u32::from_be_bytes([a, b, c, d])),
        (Opcode::FanData, args) => Decoded::FanData(args.to_vec()),
        (Opcode::Empty, _) => {
            let (fields, warning) = parse_async_block(payload);
            Decoded::Empty { fields, warning }
        }
        (Opcode::Ack(_) | Opcode::StatsFrame, &[value, ..]) => Decoded::Ack { opcode: op, value },
        (kind, &[raw, ..]) if let Some(code) = kind.single_value_gauge() => {
            let (fields, warning) = parse_async_block(payload);
            Decoded::Gauge {
                code,
                raw,
                fields,
                warning,
            }
        }
        _ => Decoded::Unknown(op),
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
                early: false,
                code: 31
            }
        );
        // X/C0073k.java:68–109: either opcode can carry either code set.
        for op in [6, 7] {
            for (raw, early, code) in [(12, false, 12), (112, true, 12), (101, true, 1)] {
                assert_eq!(decode_payload(&[op, raw]), Decoded::Cel { early, code });
            }
        }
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
    fn incomplete_payloads_do_not_invent_readings() {
        for op in [6u8, 7, 8, 13, 14, 15, 65, 69, 77] {
            assert_eq!(decode_payload(&[op]), Decoded::Unknown(op));
        }
        assert_eq!(decode_payload(&[15, 1, 2, 3]), Decoded::Unknown(15));
        let mut partial = vec![0xff; 13];
        partial[12] = 0;
        assert_eq!(
            parse_async_block(&partial).1,
            0,
            "missing second warning byte"
        );
    }

    #[test]
    fn absent_curve_slot_cannot_overwrite_a_real_adc_value() {
        let mut p = [0xff; 25];
        p[4..6].copy_from_slice(&512_u16.to_be_bytes()); // fixed TS value
        p[19] = 0; // TS curve slot; A is 0xffff (absent), C contains old data
        p[23..25].copy_from_slice(&128_u16.to_be_bytes());
        assert_eq!(parse_async_block(&p).0, vec![(GaugeCode::Ts, 512)]);
        p[20..22].copy_from_slice(&1_u16.to_be_bytes());
        assert_eq!(parse_async_block(&p).0.last(), Some(&(GaugeCode::Ts, 128)));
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
