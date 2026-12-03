#!/usr/bin/env python3
"""Headless PTY smoke test for toyobd1-tui.

Runs the TUI under a pseudo-terminal for a few seconds, captures the render
stream, and fails if the app panics or produces almost nothing.
"""
import fcntl
import os
import pty
import select
import signal
import struct
import sys
import termios
import time

cmd = sys.argv[1:] or ["./target/debug/toyobd1-tui", "--mock"]
duration = float(os.environ.get("PTY_CHECK_SECS", "6"))
cols = int(os.environ.get("PTY_CHECK_COLS", "120"))
rows = int(os.environ.get("PTY_CHECK_ROWS", "40"))

pid, fd = pty.fork()
if pid == 0:  # child
    os.environ.setdefault("TERM", "xterm-256color")
    try:
        os.execvp(cmd[0], cmd)
    except Exception as e:  # noqa: BLE001
        os.write(2, f"exec failed: {e}\n".encode())
        os._exit(127)

# give the pty a sane window size (fresh ptys are 0x0 — nothing renders)
fcntl.ioctl(fd, termios.TIOCSWINSZ, struct.pack("HHHH", rows, cols, 0, 0))

buf = b""
start = time.time()
while time.time() - start < duration:
    r, _, _ = select.select([fd], [], [], 0.2)
    if not r:
        continue
    try:
        chunk = os.read(fd, 65536)
    except OSError:
        break
    if not chunk:
        break
    buf += chunk

try:
    os.kill(pid, signal.SIGKILL)
except ProcessLookupError:
    pass
try:
    os.waitpid(pid, os.WNOHANG)
except ChildProcessError:
    pass

text = buf.decode("utf-8", "replace")
panicked = "panic" in text.lower()
print(f"captured {len(buf)} bytes")
print("PANIC FOUND" if panicked else "no panic")
for marker in ("TOYOBD1-TUI", "Dashboard", "RPM", "km/h", "moon-buggy"):
    print(f"  contains {marker!r}: {marker in text}")

sys.exit(1 if panicked or len(buf) < 500 else 0)
