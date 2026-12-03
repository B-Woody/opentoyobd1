#!/usr/bin/env python3
"""Capture multiple toyobd1-tui screens (tabs) by driving keystrokes via pty."""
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

COLS, ROWS = 118, 40
cmd = sys.argv[1:]

pid, fd = pty.fork()
if pid == 0:
    os.environ["TERM"] = "xterm-256color"
    os.execvp(cmd[0], cmd)
fcntl.ioctl(fd, termios.TIOCSWINSZ, struct.pack("HHHH", ROWS, COLS, 0, 0))

screen = pyte.Screen(COLS, ROWS)
stream = pyte.Stream(screen)
dec = codecs.getincrementaldecoder("utf-8")("replace")


def pump(duration):
    end = time.time() + duration
    while time.time() < end:
        r, _, _ = select.select([fd], [], [], 0.1)
        if r:
            try:
                chunk = os.read(fd, 65536)
            except OSError:
                return
            if not chunk:
                return
            stream.feed(dec.decode(chunk))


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


def snapshot(name):
    rows_html, rows_txt = [], []
    for y in range(ROWS):
        last = -1
        for x in range(COLS):
            ch = screen.buffer[y][x]
            if (ch.data or " ").strip() or col(ch.bg, True) != "transparent":
                last = x
        if last < 0:
            rows_html.append("")
            rows_txt.append("")
            continue
        spans, cur, txt = [], None, ""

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
        rows_txt.append("".join((screen.buffer[y][x].data or " ") for x in range(COLS)).rstrip())

    doc = (
        '<!doctype html>\n<html><head><meta charset="utf-8"><title>toyobd1-tui '
        + name
        + '</title>\n<style>\n  html,body { margin:0; padding:0; background:#0b0b12; }\n'
        "  body { padding:26px 30px; }\n"
        "  pre { margin:0; white-space:pre; font-family: 'DejaVu Sans Mono', ui-monospace, "
        "'Liberation Mono', Menlo, Consolas, monospace; font-size:15px; line-height:1.17; "
        'text-rendering: geometricPrecision; color:#d8d8e0; }\n</style></head>\n<body><pre>' + "\n".join(rows_html) + "</pre></body></html>\n"
    )
    with open(f"tab_{name}.html", "w", encoding="utf-8") as f:
        f.write(doc)
    with open(f"tab_{name}.txt", "w", encoding="utf-8") as f:
        f.write("\n".join(rows_txt) + "\n")
    print(f"snapshot: {name} -> tab_{name}.html")


# Drive the app: let the dashboard fill, then walk the tabs (+ help overlay)
pump(3.5)
snapshot("dashboard")
for key, name in [(b"2", "graphs"), (b"3", "trip"), (b"4", "diag"), (b"?", "help")]:
    os.write(fd, key)
    pump(1.4)
    snapshot(name)

try:
    os.kill(pid, signal.SIGKILL)
except ProcessLookupError:
    pass
print("DONE")
