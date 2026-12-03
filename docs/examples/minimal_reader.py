#!/usr/bin/env python3
"""Minimal TOYOBD1 adapter reader — Python reference implementation.

Connects over Bluetooth SPP (RFCOMM), sends PING, and decodes a live stream of
Toyota OBD1 data using the protocol documented in ../PROTOCOL-GUIDE.md.

Usage:
    python3 minimal_reader.py 98:DA:60:XX:XX:XX [channel]

Requires: Python 3.9+, Linux with BlueZ (AF_BLUETOOTH sockets).
The adapter must be paired first, e.g.:
    bluetoothctl pair 98:DA:60:XX:XX:XX
    bluetoothctl trust 98:DA:60:XX:XX:XX

No third-party packages needed.
"""
import socket
import struct
import sys
import time
import zlib

PING_INTERVAL_S = 20
RECONNECT_DELAY_S = 3
RECONNECT_ATTEMPTS = 5

# ---- framing ---------------------------------------------------------------


def make_frame(payload: bytes) -> bytes:
    """Wrap a payload in the native frame format: [LEN][LEN][payload][CRC32 BE]."""
    total = len(payload) + 6
    body = bytes([total, total]) + payload
    return body + zlib.crc32(body).to_bytes(4, "big")


def parse(buffer: bytearray):
    """Yield frame payloads from a rolling byte buffer.

    Drops resync bytes and CRC-bad frames exactly like the reference
    implementation: a mismatch of the duplicated length byte advances ONE byte.
    """
    while len(buffer) >= 2:
        if buffer[0] != buffer[1]:  # length bytes must be identical
            del buffer[0]
            continue
        n = buffer[0]
        if n < 6:  # the one-byte length already bounds n to 255
            del buffer[0]
            continue
        if len(buffer) < n:
            return  # need more bytes
        raw = bytes(buffer[:n])
        del buffer[:n]
        if zlib.crc32(raw[:-4]) != struct.unpack(">I", raw[-4:])[0]:
            continue  # bad CRC — drop silently (noise happens)
        yield raw[2:-4]


# ---- value decoding (see PROTOCOL-GUIDE.md §9) ------------------------------
# Full tables live in the Rust crate (src/proto/tables.rs) — these are the
# mechanics, with a linear-interp helper for the curves.

def interp(curve, x: float) -> float:
    """Piecewise-linear interpolation with clamping (curve: [(x, y), ...])."""
    if x <= curve[0][0]:
        return curve[0][1]
    for (x0, y0), (x1, y1) in zip(curve, curve[1:]):
        if x <= x1:
            return y0 + (x - x0) * (y1 - y0) / (x1 - x0)
    return curve[-1][1]


TPS_CURVE = [(0, 0), (17, 10), (51, 30), (77, 40), (104, 55),
             (142, 75), (169, 90), (195, 100), (210, 110)]
O2_CURVE = [(0, 20), (64, 10), (128, 0), (192, -10), (255, -20)]
BATTERY_CURVE = [(0, 0), (435, 9.27), (529, 12.1), (619, 12.2), (633, 12.4),
                 (645, 12.62), (661, 12.9), (667, 13.05), (674, 13.2),
                 (680, 13.35), (687, 13.5), (735, 14.6), (1024, 20)]


def decode(op: int, payload: bytes):
    """Decode one payload → (label, human string) or None."""
    if op == 12:
        return ("PING", "ping ok")
    if op == 83:
        return ("ASYNC", "auxiliary channels")
    if not 65 <= op <= 77:
        # Config replies can include private settings. Don't print their contents.
        return (f"OP{op}", f"{len(payload)} bytes")
    if len(payload) < 2:
        return None
    raw = payload[1]
    if op == 66:
        return ("INJ", f"{raw * 0.125:.2f} ms")
    if op == 67:
        return ("IGN", f"raw {raw} (table lookup: -table[raw] + offset)")
    if op == 68:
        return ("IAC", f"{raw / 2.55:.0f} %")
    if op == 69:
        return ("RPM", "0 (stopped)" if raw == 3 else f"{raw * 25}")
    if op == 71:
        return ("ECT", f"raw {raw} (table lookup: table[255-raw] °C)")
    if op == 72:
        return ("TPS", f"{interp(TPS_CURVE, raw):.0f} %")
    if op == 73:
        return ("SPD", f"{raw} km/h")
    if op in (74, 75):
        return (f"O2 #{op - 73}", f"{interp(O2_CURVE, raw):+.0f} %")
    if op == 76:
        return ("BS1", f"{raw:#010b} (see guide §9.3)")
    if op == 77:
        return ("BS2", f"{raw:#010b} (see guide §9.3)")
    return (f"OP{op}", f"raw {raw}")


def async_bits(payload: bytes):
    """Extract the async block if present (battery etc.) — guide §8."""
    if not payload or not (65 <= payload[0] <= 77 or payload[0] == 83):
        return None

    def be16(i):
        return int.from_bytes(payload[i:i + 2], "big") if i + 1 < len(payload) else 0xffff
    batt = be16(2)
    vf1 = be16(14)
    warn = payload[12:14]
    parts = []
    if batt != 0xFFFF:
        parts.append(f"batt {interp(BATTERY_CURVE, batt) * 1.0246913:.2f} V")
    if vf1 != 0xFFFF:
        parts.append(f"VF1 {vf1 * 5 / 1024:.2f} V")
    if len(warn) == 2 and warn not in (b"\xff\xff", b"\x00\x00"):
        parts.append(f"WARN({1 if warn[0] else 2})")
    return "  ".join(parts) or None


# ---- main loop --------------------------------------------------------------


def run(mac: str, channel: int) -> None:
    with socket.socket(socket.AF_BLUETOOTH, socket.SOCK_STREAM, socket.BTPROTO_RFCOMM) as sock:
        sock.settimeout(PING_INTERVAL_S)
        sock.connect((mac, channel))
        print(f"connected to {mac} (channel {channel})")
        buf = bytearray()
        next_ping = time.monotonic()
        while True:
            now = time.monotonic()
            if now >= next_ping:
                sock.sendall(make_frame(b"PING"))
                next_ping = now + PING_INTERVAL_S
            sock.settimeout(max(0.001, next_ping - time.monotonic()))
            try:
                chunk = sock.recv(4096)
            except socket.timeout:
                continue  # let the keepalive run even when the adapter is silent
            if not chunk:
                raise ConnectionError("adapter closed the link")
            buf.extend(chunk)
            for payload in parse(buf):
                if not payload:
                    continue
                decoded = decode(payload[0], payload)
                if decoded is None:
                    continue
                bits = async_bits(payload)
                line = f"{decoded[0]:>4}: {decoded[1]}"
                print(f"{line}   [{bits}]" if bits else line)


def main() -> int:
    if len(sys.argv) not in (2, 3):
        print(__doc__)
        return 2
    mac = sys.argv[1]
    try:
        channel = int(sys.argv[2]) if len(sys.argv) > 2 else 1
        if not 1 <= channel <= 30:
            raise ValueError
    except ValueError:
        print("RFCOMM channel must be 1–30", file=sys.stderr)
        return 2
    attempts = 0
    while attempts < RECONNECT_ATTEMPTS:
        try:
            run(mac, channel)
            return 0
        except OSError as e:
            attempts += 1
            print(f"attempt {attempts}/{RECONNECT_ATTEMPTS}: {e}")
            if attempts < RECONNECT_ATTEMPTS:
                time.sleep(RECONNECT_DELAY_S)
    print("giving up — is the adapter powered and paired?")
    return 1


if __name__ == "__main__":
    sys.exit(main())
