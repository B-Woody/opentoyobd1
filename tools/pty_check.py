#!/usr/bin/env python3
"""Exercise OpenTOYOBD1 in a real terminal, quit with q, and require a clean exit.

Usage: python3 tools/pty_check.py [binary [args...]]
Adjust PTY_CHECK_COLS, PTY_CHECK_ROWS or PTY_CHECK_SECS for compact/quick runs.
"""
import errno
import fcntl
import os
import pty
import select
import signal
import struct
import sys
import termios
import time


def check(cmd, rows, cols, duration):
    pid, fd = pty.fork()
    if pid == 0:
        try:
            # Set before exec so even the very first draw sees the intended size.
            fcntl.ioctl(0, termios.TIOCSWINSZ, struct.pack("HHHH", rows, cols, 0, 0))
            os.environ.setdefault("TERM", "xterm-256color")
            os.execvp(cmd[0], cmd)
        except OSError as exc:
            os.write(2, f"exec failed: {exc}\n".encode())
            os._exit(127)

    buf = bytearray()
    quit_at = time.monotonic() + duration
    deadline = quit_at + 3
    sent_quit = eof = False
    status = None
    try:
        while time.monotonic() < deadline:
            if status is not None and eof:
                break
            if status is None and not sent_quit and not eof and time.monotonic() >= quit_at:
                os.write(fd, b"q")
                sent_quit = True
            if not eof and select.select([fd], [], [], 0.05)[0]:
                try:
                    chunk = os.read(fd, 65536)
                except OSError as exc:
                    if exc.errno != errno.EIO:  # Linux PTY EOF
                        raise
                    chunk = b""
                buf.extend(chunk)
                eof = not chunk
            elif eof and status is None:
                time.sleep(0.01)
            if status is None:
                done, st = os.waitpid(pid, os.WNOHANG)
                if done:
                    status = st
    finally:
        if status is None:
            try:
                os.kill(pid, signal.SIGKILL)
            except ProcessLookupError:
                pass
            _, status = os.waitpid(pid, 0)
        os.close(fd)

    code = os.waitstatus_to_exitcode(status)
    markers = (b"OpenTOYOBD1", b"\x1b[?1049h", b"\x1b[?1049l")
    missing = [repr(m) for m in markers if m not in buf]
    print(f"{cols}x{rows}: {len(buf)} bytes; sent q={sent_quit}; exit={code}; missing={missing}")
    return sent_quit and code == 0 and not missing and b"panicked at" not in buf


if __name__ == "__main__":
    ok = check(sys.argv[1:] or ["./target/debug/toyobd1-tui", "--mock"],
               int(os.environ.get("PTY_CHECK_ROWS", 40)), int(os.environ.get("PTY_CHECK_COLS", 120)),
               float(os.environ.get("PTY_CHECK_SECS", 3)))
    sys.exit(0 if ok else 1)
