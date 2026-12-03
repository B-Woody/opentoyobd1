#!/usr/bin/env python3
"""OBD1READ raw-stream probe.

Listens to the ZF-ScanTools OBD1READ reader and prints whatever it sends.
The reader speaks a bare 13-byte-per-frame stream (no framing bytes, no CRC);
nothing is ever sent TO the reader.

Quit OpenTOYOBD1 first — the reader allows one connection at a time.

Usage:  python3 ~/type1_probe.py [seconds]      (default 30)
"""
import socket
import sys
import time

MAC = "98:DA:60:04:E0:CF"
DUR = int(sys.argv[1]) if len(sys.argv) > 1 else 30

s = socket.socket(socket.AF_BLUETOOTH, socket.SOCK_STREAM, socket.BTPROTO_RFCOMM)
s.settimeout(6)
try:
    s.connect((MAC, 1))
except OSError as e:
    print(f"connect failed: {e}")
    sys.exit(1)

print(f"connected to {MAC} — listening {DUR}s (sends nothing to the reader)", flush=True)
s.settimeout(1.0)
buf = bytearray()
frames = 0
first = True
t0 = time.time()

while time.time() - t0 < DUR:
    try:
        chunk = s.recv(4096)
        if not chunk:
            print("reader closed the link", flush=True)
            break
        buf.extend(chunk)
    except socket.timeout:
        pass

    if first and buf:
        first = False
        print(f"first raw bytes: {bytes(buf[:64]).hex(' ')}", flush=True)

    while buf:
        if buf[0] == 0xFF:  # resync padding byte
            del buf[0]
            continue
        if len(buf) < 13:
            break
        f = bytes(buf[:13])
        del buf[:13]
        frames += 1
        t = time.time() - t0
        counter = f[0]
        rpm = (f[1] * 200 + f[2]) / 25.0 if counter == 82 else f[4] * 25
        print(
            f"{t:6.1f}s #{frames:3d} type={counter:3d}  rpm={rpm:7.0f}  spd={f[8]:3d} km/h  "
            f"inj={f[1]:3d} ign={f[2]:3d} iac={f[3]:3d} vaf={f[5]:3d} ect_raw={f[6]:3d} "
            f"tps={f[7]:3d} ox1={f[9]:3d} ox2={f[10]:3d} st=({f[11]:08b},{f[12]:08b})",
            flush=True,
        )

if frames == 0:
    print(
        "\nNO FRAMES — the reader sent nothing.\n"
        "Check, in order: ignition ON? (the ECU must be talking — no ECU traffic, no frames)\n"
        "wires seated on the right pins? reader powered?",
        flush=True,
    )
else:
    print(f"\n— {frames} frames in {DUR}s — reader + wiring look alive.", flush=True)

s.close()
