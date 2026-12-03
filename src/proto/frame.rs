//! Native protocol framing codec.
//!
//! Wire format (both directions, see PROTOCOL.md §2.1):
//!
//! ```text
//! [LEN] [LEN] [payload ...] [CRC32_0] [CRC32_1] [CRC32_2] [CRC32_3]
//! ```
//!
//! * `LEN` = total frame length in bytes (payload + 6), doubled as the two
//!   leading bytes.
//! * CRC = standard IEEE/zlib CRC-32 (same as `java.util.zip.CRC32`,
//!   poly 0xEDB88320 reflected, init/xorout 0xFFFFFFFF) over everything
//!   except the four trailing CRC bytes, appended big-endian.
//!
//! The parser is byte-oriented and transport-agnostic; feed it whatever the
//! RFCOMM stream yields.

use crc32fast::Hasher;

/// Upper bound on a frame (the app allocates a 2048-byte buffer).
pub const MAX_FRAME: usize = 2048;

/// Compute the IEEE CRC-32 used by the protocol.
pub fn crc32(data: &[u8]) -> u32 {
    let mut h = Hasher::new();
    h.update(data);
    h.finalize()
}

/// Encode a payload (opcode + args, or raw command bytes) into a wire frame.
pub fn encode_frame(payload: &[u8]) -> Vec<u8> {
    let total = payload.len() + 6;
    let mut buf = Vec::with_capacity(total);
    buf.push(total as u8);
    buf.push(total as u8);
    buf.extend_from_slice(payload);
    let crc = crc32(&buf);
    buf.extend_from_slice(&crc.to_be_bytes());
    buf
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum FrameError {
    /// First two bytes disagreed — resynchronisation happened.
    Desync,
    /// Length byte outside sane bounds.
    BadLen,
    /// CRC mismatch on a complete frame.
    BadCrc,
}

/// Incremental frame parser.
///
/// Push raw bytes from the transport, then drain complete frames with
/// [`FrameParser::next_frame`]. The returned payload excludes the two length
/// bytes and the four CRC bytes (i.e. starts at the opcode).
#[derive(Default)]
pub struct FrameParser {
    buf: Vec<u8>,
}

impl FrameParser {
    pub fn new() -> Self {
        Self { buf: Vec::new() }
    }

    pub fn push(&mut self, bytes: &[u8]) {
        self.buf.extend_from_slice(bytes);
    }

    /// Try to extract the next complete, CRC-valid frame payload.
    ///
    /// * `Ok(None)` — need more bytes.
    /// * `Ok(Some(payload))` — complete valid frame.
    /// * `Err(FrameError)` — stream was resynchronised (bytes were dropped),
    ///   or a full frame failed CRC; caller should log and continue.
    pub fn next_frame(&mut self) -> Result<Option<Vec<u8>>, FrameError> {
        loop {
            if self.buf.len() < 2 {
                return Ok(None);
            }
            let len = self.buf[0] as usize;
            if self.buf[1] as usize != len {
                // The app logs "the 2 bytes are not equal something messed up"
                // and skips forward one byte ("PanicShifted alignement").
                self.buf.remove(0);
                return Err(FrameError::Desync);
            }
            if !(6..=MAX_FRAME).contains(&len) {
                self.buf.remove(0);
                return Err(FrameError::BadLen);
            }
            if self.buf.len() < len {
                return Ok(None);
            }

            let frame: Vec<u8> = self.buf[..len].to_vec();
            let expect = crc32(&frame[..len - 4]);
            let got = u32::from_be_bytes([
                frame[len - 4],
                frame[len - 3],
                frame[len - 2],
                frame[len - 1],
            ]);
            self.buf.drain(..len);

            if expect != got {
                return Err(FrameError::BadCrc);
            }
            return Ok(Some(frame[2..len - 4].to_vec()));
        }
    }

    /// Discard `n` bytes from the pending buffer (the app does `skip(3)` when
    /// frames arrive too late / out of sync).
    pub fn skip(&mut self, n: usize) {
        let n = n.min(self.buf.len());
        self.buf.drain(..n);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Golden vector generated with python3 zlib.crc32 (== java.util.zip.CRC32):
    //   frame = 0A 0A "PING" + crc32_be(0A 0A 50 49 4E 47)
    const PING_WIRE: &[u8] = &[0x0A, 0x0A, 0x50, 0x49, 0x4E, 0x47, 0x68, 0xED, 0x95, 0x31];
    const PING_PAYLOAD: &[u8] = b"PING";

    #[test]
    fn crc_matches_python_zlib() {
        let d = [0x0A, 0x0A, 0x50, 0x49, 0x4E, 0x47];
        assert_eq!(crc32(&d), 0x68ED9531);
    }

    #[test]
    fn encode_ping_matches_golden_vector() {
        assert_eq!(encode_frame(PING_PAYLOAD).as_slice(), PING_WIRE);
    }

    #[test]
    fn encode_command_vectors_match_reference() {
        // Reference vectors from tools/analysis/01-frame-codec.md §1.4 (zlib-verified).
        assert_eq!(
            encode_frame(b"GETCFG"),
            [0x0C, 0x0C, 0x47, 0x45, 0x54, 0x43, 0x46, 0x47, 0x0F, 0x4B, 0xDA, 0x63]
        );
        assert_eq!(
            encode_frame(b"GETTMP"),
            [0x0C, 0x0C, 0x47, 0x45, 0x54, 0x54, 0x4D, 0x50, 0x76, 0x05, 0x33, 0x9A]
        );
        assert_eq!(
            encode_frame(b"GETVCC"),
            [0x0C, 0x0C, 0x47, 0x45, 0x54, 0x56, 0x43, 0x43, 0x6F, 0xBC, 0x8B, 0xA4]
        );
        assert_eq!(
            encode_frame(b"RPWR"),
            [0x0A, 0x0A, 0x52, 0x50, 0x57, 0x52, 0x27, 0xCE, 0x88, 0xB6]
        );
    }

    #[test]
    fn roundtrip_single_frame() {
        let wire = encode_frame(PING_PAYLOAD);
        let mut p = FrameParser::new();
        p.push(&wire);
        assert_eq!(p.next_frame().unwrap().unwrap().as_slice(), PING_PAYLOAD);
        assert!(p.next_frame().unwrap().is_none());
    }

    #[test]
    fn roundtrip_in_chunks() {
        let wire = encode_frame(&[66, 123, 0, 0, 0, 0, 255, 255]);
        let mut p = FrameParser::new();
        for chunk in wire.chunks(3) {
            p.push(chunk);
        }
        let payload = p.next_frame().unwrap().unwrap();
        assert_eq!(payload.as_slice(), &[66u8, 123, 0, 0, 0, 0, 255, 255][..]);
    }

    #[test]
    fn desync_recovers() {
        let wire = encode_frame(PING_PAYLOAD);
        let mut p = FrameParser::new();
        p.push(&[0xAA]); // garbage leading byte
        p.push(&wire);
        // First call may report desync (drops the 0xAA), then parse.
        let mut got = None;
        for _ in 0..3 {
            match p.next_frame() {
                Ok(Some(f)) => {
                    got = Some(f);
                    break;
                }
                Ok(None) => break,
                Err(_) => continue,
            }
        }
        assert_eq!(got.unwrap().as_slice(), PING_PAYLOAD);
    }

    #[test]
    fn bad_crc_detected() {
        let mut wire = encode_frame(PING_PAYLOAD);
        let n = wire.len();
        wire[n - 1] ^= 0xFF;
        let mut p = FrameParser::new();
        p.push(&wire);
        assert_eq!(p.next_frame(), Err(FrameError::BadCrc));
    }
}
