//! Transport layer — bytes in/out over RFCOMM (real adapter) or the built-in
//! simulator (`--mock`), plus paired-device scanning via `bluetoothctl`.
//!
//! Both transports produce a stream of [`TransportEvent`]s on a channel and
//! accept raw bytes to send. Framing/CRC is handled above this layer
//! (`proto::frame`); transports just move bytes.
//!
//! Linux-specific: the real transport is a raw `AF_BLUETOOTH`/`BTPROTO_RFCOMM`
//! socket (`btproto` = 3). SPP devices usually expose channel 1, but this is
//! configurable (`connection.rfcomm_channel`) for adapters that differ.

use std::io;
use std::sync::mpsc::{Receiver, Sender, channel, sync_channel};
use std::thread;
use std::time::Duration;

use crate::mock::MockAdapter;
use crate::proto::frame::{FrameParser, encode_frame};

/// Backpressure the reader when the UI is busy, without dropping stream bytes.
pub(crate) const EVENT_BATCH: usize = 64;

/// Events emitted by a transport.
#[derive(Debug, Clone)]
pub enum TransportEvent {
    /// Link is up (device name/address).
    Connected(String),
    /// Raw bytes received, stamped when they were read from the socket —
    /// not when the UI happens to drain the queue.
    Bytes {
        at: std::time::Instant,
        data: Vec<u8>,
    },
    /// Link went down (reason).
    Disconnected(String),
}

impl TransportEvent {
    /// Bytes event carrying the current time (tests and simple producers).
    #[cfg(test)]
    pub fn bytes(data: impl Into<Vec<u8>>) -> Self {
        Self::Bytes {
            at: std::time::Instant::now(),
            data: data.into(),
        }
    }
}

/// A byte transport to an adapter.
pub trait Transport: Send {
    /// Start the transport; events flow through the returned receiver.
    fn start(&mut self) -> io::Result<Receiver<TransportEvent>>;
    /// Send raw bytes to the adapter (framing done by the caller).
    fn send(&mut self, bytes: &[u8]) -> io::Result<()>;
}

// ---------------------------------------------------------------------------
// Mock transport
// ---------------------------------------------------------------------------

/// Runs the [`MockAdapter`] simulator on a background thread.
pub struct MockTransport {
    seed: u64,
    interval: Duration,
    cmd_tx: Option<Sender<Vec<u8>>>,
}

impl MockTransport {
    pub fn new(seed: u64) -> Self {
        Self {
            seed,
            interval: Duration::from_millis(100),
            cmd_tx: None,
        }
    }

    /// Faster tick rate for tests.
    #[cfg(test)]
    pub fn with_interval(seed: u64, interval: Duration) -> Self {
        Self {
            seed,
            interval,
            cmd_tx: None,
        }
    }
}

impl Transport for MockTransport {
    fn start(&mut self) -> io::Result<Receiver<TransportEvent>> {
        let (tx, rx) = sync_channel(EVENT_BATCH);
        let (cmd_tx, cmd_rx) = channel::<Vec<u8>>();
        self.cmd_tx = Some(cmd_tx);
        let seed = self.seed;
        let interval = self.interval;

        thread::spawn(move || {
            let mut mock = MockAdapter::new(seed);
            let mut commands = FrameParser::new();
            let _ = tx.send(TransportEvent::Connected("MOCK-ADAPTER".into()));
            loop {
                // answer any commands the app sent us
                while let Ok(bytes) = cmd_rx.try_recv() {
                    commands.push(&bytes);
                    loop {
                        match commands.next_frame() {
                            Ok(Some(cmd)) => {
                                if let Some(reply) = mock_reply(&cmd)
                                    && tx
                                        .send(TransportEvent::Bytes {
                                            at: std::time::Instant::now(),
                                            data: reply,
                                        })
                                        .is_err()
                                {
                                    return;
                                }
                            }
                            Ok(None) => break,
                            Err(_) => continue,
                        }
                    }
                }
                let dt = interval.as_secs_f32();
                let bytes = mock.tick(dt);
                if tx
                    .send(TransportEvent::Bytes {
                        at: std::time::Instant::now(),
                        data: bytes,
                    })
                    .is_err()
                {
                    return; // app dropped the receiver — exit quietly
                }
                thread::sleep(interval);
            }
        });

        Ok(rx)
    }

    fn send(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.cmd_tx
            .as_ref()
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotConnected, "transport not started"))?
            .send(bytes.to_vec())
            .map_err(|_| io::Error::new(io::ErrorKind::BrokenPipe, "mock thread gone"))
    }
}

/// Canned responses for commands sent to the simulator (PING/GETVCC/GETTMP/GETCFG).
fn mock_reply(cmd: &[u8]) -> Option<Vec<u8>> {
    match cmd {
        b"PING" => Some(encode_frame(&[12, 0])),
        b"GETVCC" => Some(encode_frame(&[15, 0x00, 0x00, 0x30, 0x68])), // millivolts
        b"GETTMP" => Some(encode_frame(&[14, 0, 0, 0, 39])),            // 39 °C
        b"GETCFG" => Some(encode_frame(&mock_config_payload())),
        _ => None,
    }
}

/// 59-byte config reply (opcode 4) with benign defaults — mirrors PROTOCOL §2.4.
pub(crate) fn mock_config_payload() -> Vec<u8> {
    let mut p = vec![4u8];
    p.extend_from_slice(&[1, 0, 0, 0]); // code_version
    p.extend_from_slice(&0u32.to_le_bytes()); // eeprom word
    p.extend_from_slice(&[0u8; 32]); // system password (none)
    for v in [100u16, 70, 105, 60, 120, 90, 115] {
        p.extend_from_slice(&v.to_le_bytes());
    }
    p.push(0); // pre-emptive fan duration
    p.extend_from_slice(&0u32.to_le_bytes()); // ram word
    // NOTE: field order above follows U(int[]) in PROTOCOL §2.4 — adjust if a
    // real device capture disagrees; the decoder treats it as opaque bytes.
    p
}

// ---------------------------------------------------------------------------
// RFCOMM transport
// ---------------------------------------------------------------------------

/// Bluetooth MAC with conversion helpers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MacAddr(pub [u8; 6]);

impl MacAddr {
    /// Parse "AA:BB:CC:DD:EE:FF" (case-insensitive).
    pub fn parse(s: &str) -> io::Result<Self> {
        let parts: Vec<&str> = s.split(':').collect();
        if parts.len() != 6 {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "bad MAC"));
        }
        let mut b = [0u8; 6];
        for (i, p) in parts.iter().enumerate() {
            if p.len() != 2 || !p.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(io::Error::new(io::ErrorKind::InvalidInput, "bad MAC octet"));
            }
            b[i] = u8::from_str_radix(p, 16)
                .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "bad MAC octet"))?;
        }
        Ok(MacAddr(b))
    }

    /// `sockaddr_rc.rc_bdaddr` layout — reverse of display order (matches
    /// BlueZ `str2ba`: b[5] = first displayed octet). Documented + tested.
    pub fn to_bdaddr(&self) -> [u8; 6] {
        let m = self.0;
        [m[5], m[4], m[3], m[2], m[1], m[0]]
    }
}

const AF_BLUETOOTH: i32 = 31;
const BTPROTO_RFCOMM: i32 = 3;

#[repr(C)]
struct SockAddrRc {
    rc_family: u16,
    rc_bdaddr: [u8; 6],
    rc_channel: u8,
}

/// Raw `AF_BLUETOOTH`/`BTPROTO_RFCOMM` connection (Linux/BlueZ).
pub struct RfcommTransport {
    mac: String,
    fd: Option<std::os::fd::RawFd>,
}

impl RfcommTransport {
    pub fn connect(mac: &str, channel: u8) -> io::Result<Self> {
        let addr = MacAddr::parse(mac)?;
        let bd = addr.to_bdaddr();
        unsafe {
            let fd = libc::socket(AF_BLUETOOTH, libc::SOCK_STREAM, BTPROTO_RFCOMM);
            if fd < 0 {
                return Err(io::Error::last_os_error());
            }
            let sa = SockAddrRc {
                rc_family: AF_BLUETOOTH as u16,
                rc_bdaddr: bd,
                rc_channel: channel,
            };
            let rc = libc::connect(
                fd,
                &sa as *const SockAddrRc as *const libc::sockaddr,
                std::mem::size_of::<SockAddrRc>() as libc::socklen_t,
            );
            if rc < 0 {
                let e = io::Error::last_os_error();
                libc::close(fd);
                return Err(e);
            }
            Ok(Self {
                mac: mac.to_string(),
                fd: Some(fd),
            })
        }
    }
}

impl Transport for RfcommTransport {
    fn start(&mut self) -> io::Result<Receiver<TransportEvent>> {
        let (tx, rx) = sync_channel(EVENT_BATCH);
        let raw = self
            .fd
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotConnected, "not connected"))?;
        let name = self.mac.clone();

        // reader thread gets its own fd; writer uses the original
        let read_fd = unsafe { libc::dup(raw) };
        if read_fd < 0 {
            return Err(io::Error::last_os_error());
        }
        let _ = tx.send(TransportEvent::Connected(name));
        thread::spawn(move || {
            let mut buf = [0u8; 1024];
            loop {
                let n = unsafe {
                    libc::read(read_fd, buf.as_mut_ptr() as *mut libc::c_void, buf.len())
                };
                if n > 0 {
                    if tx
                        .send(TransportEvent::Bytes {
                            at: std::time::Instant::now(),
                            data: buf[..n as usize].to_vec(),
                        })
                        .is_err()
                    {
                        break;
                    }
                } else if n == 0 {
                    let _ = tx.send(TransportEvent::Disconnected("EOF".into()));
                    break;
                } else {
                    let e = io::Error::last_os_error();
                    if e.kind() == io::ErrorKind::Interrupted {
                        continue;
                    }
                    let _ = tx.send(TransportEvent::Disconnected(e.to_string()));
                    break;
                }
            }
            unsafe { libc::close(read_fd) };
        });

        Ok(rx)
    }

    fn send(&mut self, bytes: &[u8]) -> io::Result<()> {
        let fd = self
            .fd
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotConnected, "not connected"))?;
        let mut off = 0;
        while off < bytes.len() {
            let n = unsafe {
                libc::write(
                    fd,
                    bytes[off..].as_ptr() as *const libc::c_void,
                    bytes.len() - off,
                )
            };
            if n < 0 {
                let e = io::Error::last_os_error();
                if e.kind() == io::ErrorKind::Interrupted {
                    continue;
                }
                return Err(e);
            }
            if n == 0 {
                return Err(io::Error::new(io::ErrorKind::WriteZero, "rfcomm write 0"));
            }
            off += n as usize;
        }
        Ok(())
    }
}

impl Drop for RfcommTransport {
    fn drop(&mut self) {
        if let Some(fd) = self.fd.take() {
            // Closing this descriptor alone leaves the reader's duplicate alive
            // and blocked in read() on an idle adapter, even after replacement.
            unsafe {
                libc::shutdown(fd, libc::SHUT_RDWR);
                libc::close(fd);
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Device scanner (paired devices via bluetoothctl)
// ---------------------------------------------------------------------------

/// List paired Bluetooth devices using `bluetoothctl devices`.
/// Returns `(mac, name)` pairs; empty if bluetoothctl is unavailable.
pub fn scan_paired_devices() -> Vec<(String, String)> {
    match std::process::Command::new("bluetoothctl")
        .arg("devices")
        .output()
    {
        Ok(o) if o.status.success() => {
            parse_bluetoothctl_devices(&String::from_utf8_lossy(&o.stdout))
        }
        _ => Vec::new(),
    }
}

/// Parse `bluetoothctl devices` output: `Device AA:BB:CC:DD:EE:FF Name...`.
pub fn parse_bluetoothctl_devices(out: &str) -> Vec<(String, String)> {
    out.lines()
        .filter_map(|l| {
            let rest = l.strip_prefix("Device ")?;
            let (mac, name) = rest.split_once(' ')?;
            Some((mac.to_string(), name.trim().to_string()))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proto::frame::FrameParser;

    use std::io::{Read, Write};
    use std::os::{fd::IntoRawFd, unix::net::UnixStream};

    fn socket_fixture() -> (RfcommTransport, UnixStream) {
        let (socket, peer) = UnixStream::pair().unwrap();
        (
            RfcommTransport {
                mac: "local fixture".into(),
                fd: Some(socket.into_raw_fd()),
            },
            peer,
        )
    }

    #[test]
    fn native_reader_delivers_complete_stream_before_peer_eof() {
        let (mut transport, mut peer) = socket_fixture();
        let events = transport.start().unwrap();
        assert!(matches!(
            events.recv().unwrap(),
            TransportEvent::Connected(_)
        ));
        let wire = [encode_frame(&[73, 20]), encode_frame(&[73, 30])].concat();
        for bytes in wire.chunks(3) {
            peer.write_all(bytes).unwrap();
        }
        peer.shutdown(std::net::Shutdown::Write).unwrap();
        let mut received = Vec::new();
        loop {
            match events.recv_timeout(Duration::from_secs(2)).unwrap() {
                TransportEvent::Bytes { data, .. } => received.extend(data),
                TransportEvent::Disconnected(reason) => {
                    assert_eq!(reason, "EOF");
                    break;
                }
                TransportEvent::Connected(_) => panic!("duplicate Connected event"),
            }
        }
        assert_eq!(received, wire);
        assert!(matches!(
            events.recv_timeout(Duration::from_secs(2)),
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected)
        ));
    }

    #[test]
    fn dropping_transport_shuts_down_idle_reader() {
        let (mut transport, mut peer) = socket_fixture();
        let events = transport.start().unwrap();
        assert!(matches!(
            events.recv().unwrap(),
            TransportEvent::Connected(_)
        ));
        drop(transport);

        // EOF must not depend on the peer sending more bytes to wake the reader.
        peer.set_nonblocking(true).unwrap();
        assert_eq!(peer.read(&mut [0]).unwrap(), 0);
        assert!(matches!(
            events.recv_timeout(Duration::from_secs(2)),
            Ok(TransportEvent::Disconnected(_))
        ));
    }

    #[test]
    fn mac_octets_are_exactly_two_hex_digits() {
        for invalid in [
            "0:11:22:33:44:55",
            "000:11:22:33:44:55",
            "+A:11:22:33:44:55",
        ] {
            assert!(MacAddr::parse(invalid).is_err(), "accepted {invalid}");
        }
        assert!(MacAddr::parse("aA:bB:cC:Dd:Ee:Ff").is_ok());
    }

    #[test]
    fn mac_parsing_and_bdaddr_reversal() {
        let m = MacAddr::parse("00:1A:7D:DA:71:13").unwrap();
        assert_eq!(m.0, [0x00, 0x1A, 0x7D, 0xDA, 0x71, 0x13]);
        // str2ba order: b[5] = first displayed octet
        assert_eq!(m.to_bdaddr(), [0x13, 0x71, 0xDA, 0x7D, 0x1A, 0x00]);
        assert!(MacAddr::parse("nope").is_err());
        assert!(MacAddr::parse("00:1A:7D:DA:71:GG").is_err());
    }

    #[test]
    fn parse_bluetoothctl_output() {
        let sample = "Device 98:DA:60:07:6B:00 OBD1READ\n\
                      Device 20:17:01:02:03:04 Some Radio\nnot a device line\n";
        let devs = parse_bluetoothctl_devices(sample);
        assert_eq!(devs.len(), 2);
        assert_eq!(devs[0], ("98:DA:60:07:6B:00".into(), "OBD1READ".into()));
        assert_eq!(devs[1].1, "Some Radio");
    }

    #[test]
    fn mock_replies_to_valid_frames_independently_of_send_boundaries() {
        let mut t = MockTransport::with_interval(42, Duration::from_millis(10));
        let events = t.start().unwrap();
        let ping = encode_frame(b"PING");
        t.send(&ping[..4]).unwrap();
        t.send(&ping[4..]).unwrap();
        t.send(&[encode_frame(b"GETTMP"), encode_frame(b"GETVCC")].concat())
            .unwrap();
        t.send(&encode_frame(b"not-PING")).unwrap();
        let mut corrupt = ping;
        *corrupt.last_mut().unwrap() ^= 1;
        t.send(&corrupt).unwrap();
        t.send(&encode_frame(b"GETCFG")).unwrap(); // End marker in the same queue.

        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        let mut parser = FrameParser::new();
        let mut replies = Vec::new();
        loop {
            let remaining = deadline.saturating_duration_since(std::time::Instant::now());
            assert!(!remaining.is_zero(), "end marker not received");
            if let TransportEvent::Bytes { data, .. } = events.recv_timeout(remaining).unwrap() {
                parser.push(&data);
                while let Some(payload) = parser.next_frame().unwrap() {
                    match payload[0] {
                        4 => {
                            assert_eq!(replies, [12, 14, 15]);
                            return;
                        }
                        op @ (12 | 14 | 15) => replies.push(op),
                        _ => {}
                    }
                }
            }
        }
    }

    #[test]
    fn mock_connects_then_streams_valid_frames() {
        let mut t = MockTransport::new(99);
        let rx = t.start().unwrap();
        let timeout = Duration::from_secs(2);
        assert!(
            matches!(rx.recv_timeout(timeout).unwrap(), TransportEvent::Connected(name) if name == "MOCK-ADAPTER")
        );
        let TransportEvent::Bytes { data, .. } = rx.recv_timeout(timeout).unwrap() else {
            panic!("expected streamed telemetry");
        };
        let mut parser = FrameParser::new();
        parser.push(&data);
        let mut frames = 0;
        while parser.next_frame().expect("crc").is_some() {
            frames += 1;
        }
        assert!(frames > 5, "expected streamed frames, got {frames}");
    }
}
