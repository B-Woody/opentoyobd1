# OpenTOYOBD1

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

```
    ████████████████████████████████████╲
    █████████│████████│████████│█████████╲
    █████████│████████│████████│██████████╲
    █───────────────────────│──────────────█
    █▐██████████████████████│▪██████████████
·oO*█▐████▄▄▄▄██████████████│███▄▄▄▄██████▫█
  █████████○○████████████████████○○███████████
          ▀▀▀▀                  ▀▀▀▀
      33 km/h   2925 rpm   ECT  20°C
```

<p align="center">
  <img src="docs/screenshot-dashboard.png" width="760" alt="OpenTOYOBD1 — the animated van and live telemetry">
</p>

<p align="center"><em>Captured from the real app in mock mode — the art above is what it looks
like in a plain terminal with the colour switched off.</em></p>

Yes, that's a little ASCII van with spinning wheels, exhaust puffs and suspension
bounce (moon-buggy style). It accelerates with your RPM, gets smokier under throttle,
and sits next to a wall of live engine data. This is, genuinely, the entire design
brief: *cool terminal diagnostics on a laptop screen so you can show off like some
corny "Fast and the Furious" racing scene.* Family.

> **Vibe alert:** this project is ~100% vibe-coded. The protocol was reverse-engineered
> from a decompiled vendor app and verified against a real adapter; the code was written
> by an AI agent (Hermes) with a human pointing at "make the van bounce more." There is
> no warranty. If it breaks, you get to keep both pieces.

---

## So what is this, actually?

A full-featured terminal dashboard for pre-OBD-II Toyotas:

- **Dashboard** — animated ASCII van + a grid of every live ECU channel (injector ms,
  ignition timing, IAC, RPM, air metering, coolant, TPS, speed, O2, battery...),
  colour-coded green/yellow/red, plus rolling sparklines and a terminal-bell alarm on
  coolant overheat.
- **Graphs** — multi-series overlay of any channels you like, normalised so you can
  compare a 0–7000 rpm signal with a 0–5 V sensor.
- **Trip & Economy** — live L/100km, MPG (UK/US), instant L/h, trip distance, and a
  fuel report from your logged CSV files.
- **Diagnostics** — Toyota OBD1 fault codes (live + stored) with plain-English
  descriptions, plus indicator LEDs for the ECU switches (IDL, NSW, A/C, STA,
  knock, open loop...).
- **Field guide (?) ** — searchable home-mechanic explanations for **every** data point:
  what it measures, normal ranges, and what a weird reading usually means. Press
  `Enter` on any gauge for the full spiel.
- **Mock mode** — a complete simulated Toyota that runs cold, warms to 88 °C, does a
  believable drive cycle, and even throws a scripted fault code now and then. No car,
  no dongle, no problem: `--mock`.
- **CSV logging** (`R`) — writes log files that **import into the original Android app**.
- Auto-reconnect, keep-alive pings, and RFCOMM transport — the works.

## Quick start

```console
$ cargo build --release

# No adapter, no car — just pretend:
$ ./target/release/toyobd1-tui --mock

# Real adapter (find its MAC with bluetoothctl):
$ ./target/release/toyobd1-tui --mac 98:DA:60:XX:XX:XX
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

The adapter speaks **Classic Bluetooth SPP** — no BLE, no passkeys, no moods. If the
in-app scanner (`s`) finds your device, you don't even need the console. Older-school
alternative that some folks prefer:

```console
$ sudo rfcomm connect /dev/rfcomm0 98:DA:60:XX:XX:XX 1
```

(SPP is almost always RFCOMM channel 1; override with `--channel N` if your hardware
disagrees.)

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

Settings live in `~/.config/toyobd1-tui/config.toml` (created with defaults on first
run — tweak and restart):

```toml
[vehicle]
description = "1998 HiAce Super Custom 1KZ-TE"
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
device_mac = "98:DA:60:XX:XX:XX"
rfcomm_channel = 1

[logging]
directory = "logs"
csv = true
```

## The protocol is yours too

Everything this app knows about the adapter — the Bluetooth transport, the checksummed
frame format, every command, every byte offset, all the value math, fault codes, even
the vendor app's CSV format — is written up for **building your own gadgets** in
[`docs/PROTOCOL-GUIDE.md`](docs/PROTOCOL-GUIDE.md), with a runnable
[Python reference reader](docs/examples/minimal_reader.py) and byte-exact test vectors
you can paste into your own test suite.

Why? Because this whole class of 1990s Toyota diagnostic boxes was welded to a single
abandoned Android app, and when that app dies the hardware becomes e-waste. We knocked
the protocol open — for interoperability, from a dongle we own — and we're publishing
it so you can build a Raspberry Pi dash, an ESP32 gauge cluster, a home-server logger,
or whatever else your old Toyota deserves. **Old cars deserve new tools.** If you build
something cool, open-source it and let the next person find it in five minutes instead
of reverse-engineering for five weeks.

- [`docs/PROTOCOL-GUIDE.md`](docs/PROTOCOL-GUIDE.md) — the build-your-own guide (start here)
- [`PROTOCOL.md`](PROTOCOL.md) — the fully-cited engineering reference
- [`tools/analysis/`](tools/analysis) — the raw reverse-engineering notes
- [`src/proto/`](src/proto) — the Rust implementation, with unit tests

## Credit where it's due

**None of this exists without [ZF-ScanTools](https://zf-scantools.com/).** Their
**TOYOBD1** Android app and **TOYOCOM / OBD1READ** adapters are the reason a 90s Toyota
can have modern diagnostics at all — they kept this corner of the scene alive for cars
the rest of the industry forgot, and their app is still the reference implementation for
everything written in [`docs/`](docs/). This project is an open-source love letter to
that work: same dongles, same cars, documented so the knowledge can't be lost again.

Thank you for making such a genuinely awesome tool for our old Toyotas. If you have an
Android phone and one of these readers, do yourself a favour and install the original:
**[TOYOBD1 on Google Play](https://play.google.com/store/apps/details?id=zfapps.toyobd1)**.

## Development

```console
$ cargo test                 # 57 tests: framing, math, trip computer, TUI key handling
$ cargo clippy --all-targets # clean
$ python3 tools/pty_check.py ./target/debug/toyobd1-tui --mock   # headless render check
```

The `--seed N` flag makes the simulator deterministic, so you can reproduce "that one
time the van's coolant warning flashed."

## FAQ

**Does it work on my Toyota?** If it's a late-80s to mid-90s Toyota with the old
diagnostic plug and one of these reader boxes works with it, yes. The protocol is
engine-agnostic; pick the closest preset.

**Why is there a van?** Because moon-buggy is a national treasure, and your HiAce
deserves an instrument cluster that moonwalks.

**Is this as fast as a Supra?** No. It is, however, faster than typing `error code 42`
into a forum search in 2004.

**Why "Open"?** Because the original TOYOBD1 app is closed source, and this class of
hardware deserves to outlive it. Same protocol, your terminal, fully documented — and
all the credit for cracking it stays with ZF-ScanTools (see above).

**License?** MIT — see [LICENSE](LICENSE). Hack away; that was the whole point of
writing all this down.

---

*Built with Hermes + an unhealthy fondness for 1998 Toyota HiAces. Goes like a rocket,
stops like a boat, displays like a Bloomberg terminal.*
