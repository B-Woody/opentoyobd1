# OpenTOYOBD1

[![CI](https://github.com/B-Woody/opentoyobd1/actions/workflows/ci.yml/badge.svg)](https://github.com/B-Woody/opentoyobd1/actions/workflows/ci.yml)

**Toyota OBD1 diagnostics in your terminal.** For 1990s Toyotas, a ZF-ScanTools-style
Bluetooth dongle, and a laptop you can make look *extremely* cool at the servo.

```
 ██████╗ ██████╗ ███████╗███╗   ██╗████████╗ ██████╗ ██╗   ██╗ ██████╗ ██████╗ ██████╗  ██╗
██╔═══██╗██╔══██╗██╔════╝████╗  ██║╚══██╔══╝██╔═══██╗╚██╗ ██╔╝██╔═══██╗██╔══██╗██╔══██╗███║
██║   ██║██████╔╝█████╗  ██╔██╗ ██║   ██║   ██║   ██║ ╚████╔╝ ██║   ██║██████╔╝██║  ██║╚██║
██║   ██║██╔═══╝ ██╔══╝  ██║╚██╗██║   ██║   ██║   ██║  ╚██╔╝  ██║   ██║██╔══██╗██║  ██║ ██║
╚██████╔╝██║     ███████╗██║ ╚████║   ██║   ╚██████╔╝   ██║   ╚██████╔╝██████╔╝██████╔╝ ██║
 ╚═════╝ ╚═╝     ╚══════╝╚═╝  ╚═══╝   ╚═╝    ╚═════╝    ╚═╝    ╚═════╝ ╚═════╝ ╚═════╝  ╚═╝
```

![OpenTOYOBD1 dashboard in mock mode: a blue HiAce beside live gauges](docs/screenshot-dashboard.png)

The van bounces, the wheels spin, and the numbers beside it come from the dashboard.
Try `--mock` before you go anywhere near the driveway.

**Hardware-testing status, because honesty is cool:** the framing, gauge conversions,
CSV handling and terminal rendering all have automated tests, and the protocol notes
come from studying the Android app. Real-hardware coverage so far is exactly **one
short bench session**: a 1998 Toyota HiAce, engine idling and parked, through a
ZF-ScanTools **OBD1READ** reader over Bluetooth on Linux — provisional wiring, the
proper connector still to be soldered on. Live frames arrived at the genuine Toyota
OBD1 pace (~1.3 s apart), and that session's first frame is now a test vector in the
suite. **What hasn't happened yet: any actual driving.** No long drive, no
speed/fuel/economy check against a real tank, no O2-under-load or timing-light
session — treat those numbers as modelled until proven. The native (TOYOCOM/TOYOSRS)
reader path is software-tested only, and the screenshot above is a simulator run,
not a road test. Check vehicle-specific readings against the service manual before
acting on them. Built with Hermes and a human who wanted the van to bounce a little
more.

## So what is this, actually?

A Linux terminal dashboard for compatible pre-OBD-II Toyota readers:

- **Dashboard** — animated ASCII van + a grid of every live ECU channel (injector ms,
  ignition timing, IAC, RPM, air metering, coolant, TPS, speed, O2, battery...),
  colour-coded green/yellow/red, plus rolling sparklines and a terminal-bell alarm on
  coolant overheat.
- **Graphs** — multi-series overlay of any channels you like, normalised so you can
  compare a 0–7000 rpm signal with a 0–5 V sensor.
- **Trip & Economy** — live L/100km, MPG (UK/US), instant L/h, trip distance, and a
  fuel report from your logged CSV files.
- **Diagnostics** — streamed Toyota OBD1 fault codes (standard and early code tables) with plain-English
  descriptions, plus indicator LEDs for the ECU switches (IDL, NSW, A/C, STA,
  knock, open loop...).
- **Field guide (`?`)** — searchable home-mechanic explanations for **every** data point:
  what it measures, normal ranges, and what a weird reading usually means. Press
  `Enter` on any gauge for the full spiel.
- **Mock mode** — a complete simulated Toyota that runs cold, warms to 88 °C, does a
  believable drive cycle, and even throws a scripted fault code now and then. No car,
  no dongle, no problem: `--mock`.
- **CSV logging** (`R`) — never overwrites an earlier recording, and records an
  explicit gap marker for unsampled stretches instead of inventing rows. Import the
  newest log with `i` on the Trip tab. The report skips gaps over three seconds and
  estimates economy only where both speed and fuel were measured. Android import is a
  format target, not a tested result; see [CSV details](docs/PROTOCOL-GUIDE.md#13-csv-log-format-interoperability).
- Auto-reconnect, keep-alive pings (native readers), and RFCOMM transport — the works.

## The dongle, explained (and how to get one)

The reader itself is a little Bluetooth translator box: a few **bare wires** on one
end that land on your Toyota's pre-OBD-II diagnostic connector, a Classic Bluetooth
serial port on the other. It isn't a computer — it's a microcontroller with a radio
whose whole job is repeating what the ECU says, in one of two dialects this app
speaks:

| Generation | Personality | In this app |
|---|---|---|
| TOYOCOM / TOYOSRS ("native") | framed binary + CRC, chatty, pingable | `--protocol native` (the default) |
| OBD1READ ("type 1") | 13-byte records, mute and mysterious | `--protocol type1` |

**Getting one:** [ZF-ScanTools' web store](https://zf-scantools.com/) sells them —
look for the **OBD1READ**, historically shipped "with bare wires" (you attach your
own connector — soldering is part of the fun). Around US$70 when we last looked, and
stock comes and goes, so patience is part of the shopping experience. Check
compatibility before ordering — connector shape, wire count and ECU support are
model-specific — and note that a generic ELM327 dongle is *not* one of these
(different protocol, not supported).

**Making one:** the reader side is the easy bit, because this repo documents
everything the box must emit: framing, commands, every sensor conversion. If you
can get an ESP32-class board talking to the diagnostic line the way the vendor
hardware does, speaking the documented frames over Bluetooth is straightforward.
The electrical side (car to reader) is deliberately out of scope here — that's
service manual and forum territory — but the moment your gadget emits the frames,
this app and the [Python example](docs/examples/minimal_reader.py) will happily
talk to it.

## Quick start

You need a Rust toolchain and a C linker. Bluetooth is **not** required for mock mode.
The executable and config directory keep the original `toyobd1-tui` name.

```console
$ cargo build --locked --release

# No adapter, no car — just pretend:
$ ./target/release/toyobd1-tui --mock

# Real adapter (find its MAC with bluetoothctl):
$ ./target/release/toyobd1-tui --mac 98:DA:60:XX:XX:XX

# OBD1READ readers (13-byte stream):
$ ./target/release/toyobd1-tui --mac 98:DA:60:XX:XX:XX --protocol type1
```

Press **1–4** to switch tabs, **?** for help, **q** to leave. That's 90% of it.

## Pairing on Linux (BlueZ)

```console
$ bluetoothctl
[bluetooth]# scan on                    # watch for 98:DA:60:... or similar
[bluetooth]# pair 98:DA:60:XX:XX:XX
[bluetooth]# trust 98:DA:60:XX:XX:XX
[bluetooth]# quit
```

Pair **your adapter** using its instructions (including its PIN if prompted). `s` lists
Bluetooth devices; it does not pair them for you. OpenTOYOBD1 opens an RFCOMM socket
directly; do not bind `/dev/rfcomm0` first. It defaults to channel 1; if your adapter
advertises another channel, use `--channel N`. A real connection or write can
briefly block the screen while Linux waits on the radio.

Both reader generations are supported: the native CRC-framed stream
(TOYOCOM/TOYOSRS) and the 13-byte **OBD1READ** stream — pick the latter with
`--protocol type1` (or `connection.protocol = "type1"`). ELM327 boxes are not
supported. Type-1 readers are never written to, and their frames arrive about
1.3 s apart. The type-1 path is the one with real-capture provenance so far; the
native path has been exercised in the simulator only.

## Keybindings

| Key | Action |
|---|---|
| `1`–`4` / `Tab` | switch tabs |
| `↑↓←→` / `hjkl` | move selection |
| `Enter` | inspect selected sensor (full field-guide entry) |
| `?` / `F1` | searchable help + field guide |
| `R` | toggle CSV recording |
| `T` | reset trip computer |
| `i` | import newest log → fuel report (Trip tab) |
| `s` | scan paired Bluetooth devices |
| `M` | (re)start in mock mode |
| `a` / `n` / `Space` | graphs: all / none / toggle series |
| `q` / `Esc` | quit |

## Configuration

Defaults work without a file. To override them, create `~/.config/toyobd1-tui/config.toml`
(or supply `--config PATH`) and restart. These are example settings, **not** a diesel
calibration: fuel use is an estimate based on injector pulse width and configured flow,
not measured fuel consumption.

```toml
[vehicle]
description = "My Toyota"
cylinders = 4
injector_size_cc_min = 155.0     # for the fuel math
metering = "map_na"              # VAF/MAP/MAF preset — match your engine!
ignition_offset_deg = 0.0        # if base timing was set with a light

[units]
fuel_mode = "l100km"             # mpg | l100km | km_per_l | lph
speed_mph = false
fahrenheit = false

[warnings]
coolant_high_c = 100.0
rpm_high = 6000
battery_low_v = 11.5

[connection]
# device_mac = "..."              # set to your paired adapter’s actual address
rfcomm_channel = 1

[logging]
directory = "logs"
csv = true
```

## The protocol is yours too

If you want a Pi dash, a garage logger, or your own reader, start with the
[protocol guide](docs/PROTOCOL-GUIDE.md) and [Python example](docs/examples/minimal_reader.py).
They document what we could verify about framing and telemetry — including the first
real-hardware capture — and flag what still needs a proper test drive. The idea is to
let more people build tools for the old Toyota diagnostic plug without having to
start the investigation from scratch.

- [`docs/PROTOCOL-GUIDE.md`](docs/PROTOCOL-GUIDE.md) — the build-your-own guide (start here)
- [`PROTOCOL.md`](PROTOCOL.md) — the fully-cited engineering reference
- [`tools/analysis/`](tools/analysis) — the raw reverse-engineering notes
- [`src/proto/`](src/proto) — the Rust implementation, with unit tests

## Credit where it's due

Thanks to the creators at [ZF-ScanTools](https://zf-scantools.com/) for making the
TOYOCOM and OBD1READ adapters and the [original TOYOBD1 Android app](https://play.google.com/store/apps/details?id=zfapps.toyobd1).
Being able to see what the ECU is doing is a gift when you’re keeping an old Toyota
on the road. OpenTOYOBD1 is an independent terminal client, not an official release.

## How this was actually made (and who to blame)

Honesty time: the labour split on this project wasn't close. The human supplied a
1998 HiAce, a Bluetooth dongle, some flying leads, a steady stream of sensor
readings, and vibes. The AI — [Hermes](https://hermes-agent.nousresearch.com), an
LLM agent running on a server in the same house — supplied the decompiling, the
reverse engineering, the Rust, the maths, the tests, the protocol guide and, yes,
this paragraph. The human's proudest technical contribution was plugging things
into the van and reporting back.

The workflow, abridged:

    human:  what if the van had a dashboard?
    robot:  [decompiles an Android app]
    human:  it's not receiving frames
    robot:  [reverse-engineers a second, older protocol]
    human:  [plugs it into the van]  it works!
    robot:  [writes 137 tests about it]

So — standard AI disclaimer: **this could be total slop, use at your own risk**.
Call it vibe coding if you like, except these vibes shipped with a test suite. It's
slop that has been CI-checked and confirmed against one (1) actual 1998 Toyota
HiAce; the MIT licence says "without warranty of any kind", and this section exists
to explain why we mean it. If something's broken, it's probably the robot's fault —
open an issue. If it's excellent, that was the human's vibes doing the heavy lifting.

## Development

```console
$ cargo test --locked
$ cargo clippy --locked --all-targets -- -D warnings
$ python3 -m unittest discover -s docs/examples
$ cargo build --locked       # build the interactive binary for the PTY check
$ python3 tools/pty_check.py ./target/debug/toyobd1-tui --mock   # headless render check
```

The `--seed N` flag makes the simulator deterministic, so you can reproduce "that one
time the van's coolant warning flashed."

On every push and pull request, the same checks run automatically in
[GitHub Actions](.github/workflows/ci.yml) — green tick or red cross on each commit,
no local setup required.

## FAQ

**Does it work on my Toyota?** Check the adapter model, ECU and connector against the
manufacturer’s compatibility information. Sharing a plug shape or engine family
doesn’t establish compatibility. (For the record: exactly one idling bench session on
Woody’s 1998 HiAce so far — see the hardware-testing note at the top.)

**Why is there a van?** Because moon-buggy is a national treasure, and your HiAce
deserves an instrument cluster that moonwalks.

**Is this as fast as a Supra?** No. It is, however, faster than typing `error code 42`
into a forum search in 2004.

**Why “Open”?** The terminal client and protocol notes are here for people to read,
modify, and build on. The original hardware and Android app remain ZF-ScanTools’ work.

**License?** MIT — see [LICENSE](LICENSE). Hack away; that was the whole point of
writing all this down.

---

*Built with Hermes + an unhealthy fondness for 1998 Toyota HiAces. Goes like a rocket,
stops like a boat, displays like a Bloomberg terminal.*
