#!/usr/bin/env python3
"""Capture toyobd1-tui's rendered screen (text + coloured HTML) via pty + pyte.

Usage: uv run --with pyte python3 capture_screen.py <app-binary> [args...]
Env: CAP_COLS, CAP_ROWS, CAP_SECS, CAP_TEXT, CAP_HTML
"""
import codecs
import fcntl
import html
import os
import pty
import select
import signal
import struct
import sys
import termios
import time

import pyte

COLS = int(os.environ.get("CAP_COLS", "118"))
ROWS = int(os.environ.get("CAP_ROWS", "40"))
SECS = float(os.environ.get("CAP_SECS", "6"))
OUT_TEXT = os.environ.get("CAP_TEXT", "capture.txt")
OUT_HTML = os.environ.get("CAP_HTML", "capture.html")

cmd = sys.argv[1:]
if not cmd:
    sys.exit("usage: capture_screen.py <cmd...>")

pid, fd = pty.fork()
if pid == 0:
    os.environ["TERM"] = "xterm-256color"
    os.environ["COLORTERM"] = "truecolor"
    os.execvp(cmd[0], cmd)

fcntl.ioctl(fd, termios.TIOCSWINSZ, struct.pack("HHHH", ROWS, COLS, 0, 0))

buf = bytearray()
start = time.time()
while time.time() - start < SECS:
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

with open(os.environ.get("CAP_RAW", "raw.bin"), "wb") as f:
    f.write(bytes(buf))

try:
    os.kill(pid, signal.SIGKILL)
except ProcessLookupError:
    pass
try:
    os.waitpid(pid, 0)
except ChildProcessError:
    pass

screen = pyte.Screen(COLS, ROWS)
stream = pyte.Stream(screen)
decoded = codecs.getincrementaldecoder("utf-8")("replace").decode(bytes(buf), True)
stream.feed(decoded)

# --- text dump ---------------------------------------------------------------
lines = []
for y in range(ROWS):
    row = "".join((screen.buffer[y][x].data or " ") for x in range(COLS))
    lines.append(row.rstrip())
text = "\n".join(lines)
with open(OUT_TEXT, "w", encoding="utf-8") as f:
    f.write(text + "\n")
print(text)
print(f"[captured {COLS}x{ROWS} from {len(buf)} bytes -> {OUT_TEXT}]")

# --- html dump (colours) -------------------------------------------------------
NAMES = {
    "default": "#d8d8e0", "black": "#14141c", "red": "#e05252", "green": "#57c957",
    "brown": "#d8c25a", "yellow": "#d8c25a", "blue": "#7a95e8", "magenta": "#c878c8",
    "cyan": "#4fc4c4", "white": "#e6e6e6", "brightblack": "#6b6b7b",
    "brightred": "#ff7a7a", "brightgreen": "#82e682", "brightbrown": "#ffd97a",
    "brightyellow": "#ffd97a", "brightblue": "#96b0ff", "brightmagenta": "#e89ae8",
    "brightcyan": "#7fe8e8", "brightwhite": "#ffffff",
}


def col(c, is_bg=False):
    if c == "default":
        return "transparent" if is_bg else "#d8d8e0"
    if c in NAMES:
        return NAMES[c]
    if isinstance(c, str):
        s = c[1:] if c.startswith("#") else c
        if len(s) == 6 and all(ch in "0123456789abcdefABCDEF" for ch in s):
            return "#" + s
    return "transparent" if is_bg else "#d8d8e0"


rows_html = []
for y in range(ROWS):
    last = -1
    for x in range(COLS):
        ch = screen.buffer[y][x]
        if (ch.data or " ").strip() or col(ch.bg, True) != "transparent":
            last = x
    if last < 0:
        rows_html.append("")
        continue
    spans = []
    cur = None
    txt = ""

    def flush():
        if txt and cur:
            fg, bg, bold = cur
            style = f"color:{fg};"
            if bg != "transparent":
                style += f"background:{bg};"
            if bold:
                style += "font-weight:700;"
            spans.append(f'<span style="{style}">{html.escape(txt)}</span>')

    for x in range(last + 1):
        ch = screen.buffer[y][x]
        key = (col(ch.fg), col(ch.bg, True), bool(ch.bold))
        if key != cur:
            flush()
            cur = key
            txt = ""
        txt += ch.data or " "
    flush()
    rows_html.append("".join(spans))

doc = (
    '<!doctype html>\n<html><head><meta charset="utf-8"><title>toyobd1-tui capture</title>\n'
    "<style>\n"
    "  html,body { margin:0; padding:0; background:#0b0b12; }\n"
    "  body { padding:26px 30px; }\n"
    "  pre { margin:0; white-space:pre; font-family: 'DejaVu Sans Mono', ui-monospace, "
    "'Liberation Mono', Menlo, Consolas, monospace; font-size:15px; line-height:1.17; "
    "text-rendering: geometricPrecision; color:#d8d8e0; }\n"
    "</style></head>\n<body><pre>" + "\n".join(rows_html) + "</pre></body></html>\n"
)
with open(OUT_HTML, "w", encoding="utf-8") as f:
    f.write(doc)
print(f"[html written: {OUT_HTML}]")
