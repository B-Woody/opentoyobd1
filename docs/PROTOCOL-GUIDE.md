# The TOYOBD1 Adapter Protocol — A Build-Your-Own Guide

*How the ZF-Scantools TOYOBD1 hardware talks — documented from scratch so you can build
your own apps, dashboards, and gadgets for 1990s Toyotas.*

---

## Why this exists

There's a whole class of small Bluetooth boxes sold for reading data out of 1990s Toyotas —
the Toyota diagnostic plug (the little grey connector under the dash of almost every
Toyota from ~1989–1995) predates OBD-II, never had a public protocol, and every commercial
reader for it speaks a closed, undocumented dialect to a single vendor app.

That's a shame, because the boxes themselves are just dumb serial tunnelers, and the
protocol — once you knock the obfuscation off — is simple, well-structured, and speaks
for itself. When the vendor app eventually rots off the app store (it was last updated
for devices old enough to vote), the hardware becomes e-waste *unless someone writes the
protocol down*.

So we did. This document contains everything needed to talk to a TOYOBD1-family adapter
directly: the Bluetooth transport, the framing and checksums, every command, every byte
offset, and the math that turns raw bytes into real engineering units. No app code is
redistributed here — only protocol facts, verified against the wire and against a device
we own, for interoperability.

**Go build something.** A Raspberry Pi dash. An ESP32 gauge cluster. A home-server logger
that emails you when your van runs hot. Old Toyotas deserve new tools, and there is no
reason your 1998 HiAce should be less instrumented than a Tesla.

---

## Table of contents

1. [What you need](#1-what-you-need)
2. [The big picture](#2-the-big-picture)
3. [Bluetooth transport](#3-bluetooth-transport)
4. [Frame format](#4-frame-format)
5. [Talking to the adapter: commands](#5-talking-to-the-adapter-commands)
6. [The configuration reply](#6-the-configuration-reply)
7. [Reading data: opcodes and channels](#7-reading-data-opcodes-and-channels)
8. [The async block (battery, VF1, trip channels)](#8-the-async-block-battery-vf1-trip-channels)
9. [Value math — raw bytes to real units](#9-value-math--raw-bytes-to-real-units)
10. [Fault codes (CEL)](#10-fault-codes-cel)
11. [Trip computer & fuel math](#11-trip-computer--fuel-math)
12. [Device variants: type-1 and ELM327 modes](#12-device-variants-type-1-and-elm327-modes)
13. [CSV log format (interoperability)](#13-csv-log-format-interoperability)
14. [Example code: minimal Python reader](#14-example-code-minimal-python-reader)
15. [Gotchas and hard-won lessons](#15-gotchas-and-hard-won-lessons)
16. [Where to go next](#16-where-to-go-next)

---

## 1. What you need

**Hardware**

- A TOYOBD1-family adapter (ZF-Scantools, or one of the rebadged clones). It is a small
  box with a classic Bluetooth radio that plugs into the Toyota diagnostic connector
  (the pre-OBD "diagnosis" plug — a 3-pin grey connector on most 1989–1995 Toyotas;
  various 17-pin round and rectangular connectors exist on later models).
- A 1990s Toyota that the box supports (the app preset list covers everything from
  3S-GTE Celicas to 1KZ-TE diesel HiAces and Landcruisers).
- Any host with Bluetooth: Linux/BlueZ, macOS, Windows, or a Pi/ESP32 with a serial
  Bluetooth module.

**Software**

- Anything that can open a Classic Bluetooth **SPP (RFCOMM)** socket. On Linux this is
  built into BlueZ. No BLE, no pairing dance beyond the usual trust/allow.
- This repo's Rust implementation (**OpenTOYOBD1**) is a complete reference — but the
  protocol below is language-agnostic. A [minimal Python reader](examples/minimal_reader.py)
  ships alongside this guide.

> **Scope note:** this guide describes the *native* protocol of the reader devices
> (what the vendor app calls the "TOYOCOM / TOYOSRS" readers). Some newer adapter
> generations instead expose an ELM327-style ASCII interface — see §12.

---

## 2. The big picture

There are three moving parts:

```
   1998 Toyota HiAce                TOYOBD1 box                 Your app
 ┌───────────────────┐          ┌───────────────────┐      ┌─────────────────┐
 │ ECU + diagnostic  │  Toyota  │ microcontroller    │ SPP  │  this protocol  │
 │ connector (DLC)   │◄────────►│ + Bluetooth radio  │◄────►│  (CRC framing)  │
 └───────────────────┘  wiring  └───────────────────┘      └─────────────────┘
```

- The **ECU** exposes live engine data (injector pulse width, ignition timing, RPM,
  speed, temperatures, ...) through its diagnostic connector, using Toyota's own
  pre-OBD-II serial scheme.
- The **adapter box** decodes those signals in hardware and **streams** them to you
  over Bluetooth as framed binary records. It also accepts a handful of commands
  (ping, read config, set thresholds, request fault codes, ...).
- **You** speak that framed binary protocol. That's this document.

Two facts changed everything for implementers:

1. The box **streams data asynchronously** — you don't poll for each value. After
   connecting, records arrive continuously (roughly ten per second per channel).
2. The box is a **dumb pipe** — almost all the interesting math (turning raw bytes
   into °C, ms, %, volts) happens *in the app*, not in the box. So this document
   doubles as a math reference: §9 is where most of the value lives.

---

## 3. Bluetooth transport

- **Classic Bluetooth SPP** (serial port profile). Standard SPP UUID:
  `00001101-0000-1000-8000-00805F9B34FB`.
- A few special device revisions use a *second* UUID for their diagnostic port:
  `00001201-0000-1000-8000-00805F9B34FB`.
- The RFCOMM **channel is usually 1**, and that is what most implementations should use.
  If a connection times out, try channels 1–3 or do a proper SDP lookup.
- There is **no baud rate** to set — the link is a virtual serial port and timing is
  entirely driven by the protocol (and your polling cadence).
- **Keep-alive:** send a `PING` command every ~20 seconds. The box answers with a
  ping-ack frame. If you don't ping, some firmware revisions will eventually drop you.
- **Reconnect:** connection loss is normal (cheap radios, ignition noise). Budget for
  auto-reconnect — the vendor app tries **5 times**, backing off between attempts. We
  recommend retrying every ~3 s up to a limit.

### Pairing on Linux (BlueZ)

```console
$ bluetoothctl
[bluetooth]# scan on            # wait for 98:DA:60:... to show up
[bluetooth]# pair 98:DA:60:XX:XX:XX
[bluetooth]# trust 98:DA:60:XX:XX:XX
[bluetooth]# quit
```

Paired devices can be listed non-interactively with `bluetoothctl devices`. To open a
plain serial device (handy for `screen`/`cat` experiments):

```console
$ sudo rfcomm connect /dev/rfcomm0 98:DA:60:XX:XX:XX 1
```

...but for real integrations, open an RFCOMM socket directly — every language has one
(Python: `socket.AF_BLUETOOTH`; Rust: raw `AF_BLUETOOTH` socket; ESP32: `BluetoothSerial`).

> **Finding the right device:** adapters in the wild share OUIs like `98:DA:60:*`,
> `98:D3:31:*`, `20:17:01:*`, `00:13:EF:10:*`. If several paired devices exist, the
> vendor app's own device database (fetched from `chidoken.blogspot.com`) maps MACs to
> reader type — but for a first connection, just try each device and send a PING.

---

## 4. Frame format

Every message, in both directions, is one frame:

```
 offset:  0    1    2        3 .. LEN-5   LEN-4 .. LEN-1
        ┌────┬────┬────┬───────────────┬───────────────┐
        │LEN │LEN │ op │    payload    │  CRC32 (BE)   │
        └────┴────┴────┴───────────────┴───────────────┘
```

- **`LEN`** — total frame length in bytes, **written twice**. A frame is then
  `LEN` bytes long total: `2 (length) + payload + 4 (CRC)`, i.e. `LEN = payload + 6`.
  Maximum frame is 2048 bytes (the length byte allows up to 255 anyway).
- **op** — the first payload byte. For host→box commands this is `0x00` (see below);
  for box→host data it identifies the record type (§7).
- **CRC32** — standard IEEE CRC-32 (the same one as `zlib.crc32` / `java.util.zip.CRC32` /
  polynomial `0xEDB88320` reflected, init & xorout `0xFFFFFFFF`), computed over
  **all bytes except the trailing 4**, appended **big-endian**.

### Worked example: PING

```
PING payload                     = 50 49 4E 47            ("PING")
frame without CRC                = 0A 0A 50 49 4E 47
CRC32 of those 6 bytes           = 68 ED 95 31            (big-endian)
whole frame                      = 0A 0A 50 49 4E 47 68 ED 95 31
```

Verify it yourself: `python3 -c "import zlib; print(hex(zlib.crc32(bytes.fromhex('0A0A50494E47'))))"`
→ `0x68ed9531`. 

More reference vectors — all byte-exact, ready to paste into your unit tests:

| Command | Wire bytes |
|---|---|
| `PING`   | `0A 0A 50 49 4E 47 68 ED 95 31` |
| `GETCFG` | `0C 0C 47 45 54 43 46 47 0F 4B DA 63` |
| `GETTMP` | `0C 0C 47 45 54 54 4D 50 76 05 33 9A` |
| `GETVCC` | `0C 0C 47 45 54 56 43 43 6F BC 8B A4` |
| `RPWR`   | `0A 0A 52 50 57 52 27 CE 88 B6` |

### Reading frames from the stream

The receiver algorithm, exactly as the reference implementations do it:

1. Read **2 bytes**. They must be **equal** (that's the duplicated LEN). If not, you are
   out of sync: drop **one** byte, and loop (the vendor app calls this the
   "PanicShifted alignment" path — note it only advances one byte, not two).
2. Validate LEN: minimum 6, maximum 2048. Invalid → drop one byte, retry.
3. Read the remaining `LEN − 2` bytes.
4. Check CRC over `frame[0 .. LEN−4]` against the trailing 4 bytes (big-endian). Bad CRC
   → **drop the frame silently** and continue (do not disconnect; noise happens).
5. Hand the payload (`frame[2 .. LEN−4]`) to your opcode dispatch (§7).

A tolerant rolling-buffer implementation (Python) is in §14.

---

## 5. Talking to the adapter: commands

Command frames are built as `[LEN][LEN][0x00][0x00] + ASCII-command + args + CRC` —
in other words the **payload starts with two zero bytes** followed by the command
mnemonic as plain ASCII (this is what the vendor app does; the two zeros appear to be a
reserved opcode/channel pair).

| Command | Payload after LEN×2 | Password | Arguments | Reply |
|---|---|---|---|---|
| `PING`    | `50 49 4E 47` | — | — | opcode 12 |
| `RPWR`    | `52 50 57 52` | — | — | opcode 2 (password request) |
| `RPWC`    | `52 50 57 43` | +32 B | — | opcode 3 (password confirmation) |
| `GETCFG`  | `47 45 54 43 46 47` | — | — | opcode 4 |
| `GETTMP`  | `47 45 54 54 4D 50` | — | — | opcode 14 |
| `GETVCC`  | `47 45 54 56 43 43` | — | — | opcode 15 |
| `SETASS`  | `53 45 54 41 53 53` | +32 B | 16-bit little-endian config values, constant byte `0x05`, 8 flag bytes, 1 on/off | ack |
| `CEL`     | `43 45 4C` | +32 B | one byte: `'O'` (0x4F) = start stream, `'-'` (0x2D) = stop | acks + code stream |
| `SETCFG`  | `53 45 54 43 46 47` | +32 B | 3 × u16 LE, 1 byte, 4 × u16 LE, 4 flag bytes | ack |
| `SETFAN`  | `53 45 54 46 41 4E` | +32 B | 1 flag | ack |
| `SETOBD`  | `53 45 54 4F 42 44` | +32 B | 1 flag | ack |
| `SETTC`   | `53 45 54 54 43` | +32 B | 1 flag | ack |
| `SETTS`   | `53 45 54 54 53` | +32 B | 1 flag | ack |
| `SETVF2`  | `53 45 54 56 46 32` | +32 B | 1 flag | ack |
| `SETWRN`  | `53 45 54 57 52 4E` | +32 B | 1 flag | ack |

Notes:

- **Password field** — when required, append **32 bytes**: the SHA-256 digest of the
  password. Default password is `admin` (i.e. `SHA-256("admin")`), or the user's
  password, Base64-decoded to raw bytes. For most readers you can skip password-gated
  commands entirely — streaming data doesn't need them.
- **16-bit values are little-endian** in command arguments (`[lo][hi]`).
- **On/off flags** are usually `'O'` (0x4F) / `'-'` (0x2D), though some boxes
  accept `'O'`/`0x00`.
- **Ping cadence:** every ~20 s; **config poll cadence** during discovery: keep asking
  `GETCFG` every ~400 ms until you get the config reply (some boxes take a moment
  after link-up before they answer).

---

## 6. The configuration reply

Answer to `GETCFG` (opcode 4). The payload after the opcode is a 59-byte structure:

| Offset | Field | Type |
|---|---|---|
| 0–3   | code version | 4 bytes |
| 4–7   | EEPROM boolean-states word | u32 **little-endian** |
| 8–39  | system password (stored copy) | 32 bytes |
| 40–41 | high-temperature threshold | u16 LE |
| 42–43 | low-temperature threshold | u16 LE |
| 44    | pre-emptive fan-on duration | u8 |
| 45–46 | low-speed threshold | u16 LE |
| 47–48 | high-speed threshold | u16 LE |
| 49–50 | operating temperature | u16 LE |
| 51–52 | overheating temperature | u16 LE |
| 53–54 | low-battery threshold | u16 LE |
| 55–58 | RAM boolean-state word | u32 LE |

(Offsets are relative to the first byte after the opcode; treat unknown bytes as
reserved rather than guessing.)

---

## 7. Reading data: opcodes and channels

Once connected, the box **streams** records. Each record is a frame whose payload
starts with an opcode:

| Opcode | Meaning |
|---|---|
| `0`  | unknown command — you sent something odd |
| `2` / `3` | password request / confirmation |
| `4`  | config reply (§6) |
| `5`  | "no CEL events" — fault-code stream is idle/clean |
| `6` / `7` | **fault code event** — `7` = code read from long-term memory (§10) |
| `8`–`11` | command acks — value in `payload[1]` |
| `12` | PING ack |
| `13`, `32`, `34`, `35` | command acks (value byte) |
| `14` | device temperature: byte at `payload[4]` (°C) |
| `15` | supply voltage: u32 big-endian at `payload[1..5]` (millivolts) |
| `33` | fan-controller data |
| `65` | ECU identifier — gauge 113 |
| `66`…`77` | **live channel records** — INJ, IGN, IAC, RPM, VAF, ECT, TPS, SPD, OX1, OX2, BS1, BS2 (see below) |
| `83` (`'S'`) | empty record — nothing new, but the async block may still be present |

The per-channel opcode block is beautifully regular — `65..77` are ASCII `'A'..'M'`,
one per channel:

| Opcode | Channel | Raw value | Gauge code |
|---|---|---|---|
| 66 | Injector pulse width | `payload[1]` | 101 |
| 67 | Ignition timing | `payload[1]` | 102 |
| 68 | IAC / ISC valve | `payload[1]` | 103 |
| 69 | RPM | `payload[1]` | 104 |
| 70 | VAF / MAP / MAF air metering | `payload[1]` | 105 |
| 71 | Engine coolant temperature | `payload[1]` | 106 |
| 72 | Throttle position | `payload[1]` | 107 |
| 73 | Vehicle speed | `payload[1]` | 108 |
| 74 | O2 feedback #1 | `payload[1]` | 109 |
| 75 | O2 feedback #2 | `payload[1]` | 110 |
| 76 | Status bits BS1 | `payload[1]` | 111 |
| 77 | Status bits BS2 | `payload[1]` | 112 |
| 65 | ECU id | `payload[1]` | 113 |

The raw value is a single byte; §9 turns it into engineering units. **Every channel
frame also carries the async block** (next section) — so a full snapshot arrives with
every record, roughly every 50–100 ms.

---

## 8. The async block (battery, VF1, trip channels)

Appended to every channel record (`opcode 65..77` and `83`), starting at
`payload[2]` (i.e. `frame[4]`). All values are **u16 big-endian**; `0xFFFF` means
"absent / not fitted":

| Payload offset | Channel | Gauge code | Notes |
|---|---|---|---|
| 2–3   | Battery | 201 | ADC counts → volts (§9) |
| 4–5   | TS  | 205 | diagnostic terminal, volts |
| 6–7   | TT  | 206 | diagnostic channel |
| 8–9   | VF2 | 207 | fuel-trim feedback #2 |
| 10–11 | AB  | 208 | auxiliary diagnostic channel |
| 12–13 | warning flag | — | 2 bytes: `1` = "activated", `2` = "**malfunction**" (severe); both `0xFF` = absent |
| 14–15 | VF1 | 209 | fuel-trim feedback #1 (classic VF line) |
| 16–17 | TC  | 210 | diagnostic terminal |
| 19, 26, 33 | 3 × 7-byte "curve channel" triplets | 205/210/207 | `[type][A:u16][div:u8][C:u16]` + 1 pad; type 0 = TS, 1 = TC, 2 = VF2. C = raw value (e.g. VF voltage × 100-ish); A/div give the additional derivations the vendor app computes (`k = div / A × 1000`, `l = A/10`, `m = (C/10)/div`, `n = ((A/10)−(C/10))/div`) |

**Warning flag semantics:** `1` = a stored/streamed condition became active; `2` =
serious malfunction — the vendor app plays an alarm for `2` and its fan-controller
revision can even be configured to auto-start a fault-code readout when it sees it.
Display it prominently.

---

## 9. Value math — raw bytes to real units

This is the heart of the guide. All formulas verified against the vendor app's own
tables and constants.

### 9.1 Single-byte channels

| Channel | Formula | Notes |
|---|---|---|
| **Injector (101)** | `ms = raw × 0.125` | Duty% = `ms / (120000 / rpm) × 100` |
| **Ignition (102)** | `deg = −table[raw] + offset` | `offset` is −15..+15 (user-calibrated distributor offset). **Negative = BTDC.** The 257-entry table is Toyota-specific — see `tables.rs` in this repo. |
| **IAC (103)** | `% = raw / 2.55` | idle air control valve opening |
| **RPM (104)** | `rpm = raw × 25`, except `raw = 75` → **engine stopped (0)** | sentinel value |
| **Air metering (105)** | depends on preset — see §9.4 | |
| **Coolant (106)** | `°C = table[255 − raw]` (or `table[raw]` if inverted) | 256-entry NTC curve; both directions supported per vehicle. °F = C × 1.8 + 32. |
| **TPS (107)** | piecewise curve: (0,0) (17,10) (51,30) (77,40) (104,55) (142,75) (169,90) (195,100) (210,110) | linear interpolation between points, clamp outside |
| **Speed (108)** | `km/h = raw × calibration` (default 1.0) | mph = × 0.6213712 |
| **O2 #1/#2 (109/110)** | curve: (0,+20) (64,+10) (128,0) (192,−10) (255,−20) % | ±% around stoich; see RICH/LEAN flags in §9.3 |
| **BS1/BS2 (111/112)** | bitfields — §9.3 | |
| **ECU id (113)** | raw byte | identifies ECU family |

Interpolation rule: linear between the two surrounding points; clamp to the first/last
point outside the range. (Same helper used for every curve below.)

### 9.2 16-bit async-block channels

| Channel | Formula |
|---|---|
| **Battery (201)** | piecewise curve: (0,0) (435,9.27) (529,12.1) (619,12.2) (633,12.4) (645,12.62) (661,12.9) (667,13.05) (674,13.2) (680,13.35) (687,13.5) (735,14.6) (1024,20) → volts, then × 1.0246913. Hide below ~8.5 V (that's "no reading"). |
| **TS, VF2, AB, VF1, TC (205/207/208/209/210)** | `V = raw × 5 / 1024` (10-bit ADC) |
| **TT (206)** | `value = raw × 0.23255815` |

### 9.3 Status bits

**BS1 (gauge 111):**

| Bit | Meaning |
|---|---|
| 0 | after-start enrichment ON |
| 1 | warm-up enrichment ON |
| 4 | engine knocking |
| 5 | **clear = open loop** (set = closed loop) |
| 6 | acceleration enrichment ON |
| 7 | O2 bank-2 feedback ON |

**BS2 (gauge 112):**

| Bit | Meaning |
|---|---|
| 0 | starter (STA) engaged |
| 1 | idle switch (IDL) closed |
| 2 | **clear = A/C on** (set = A/C off) |
| 3 | neutral start switch (NSW) |
| 4 | O2 #1 rich/lean flag |
| 5 | O2 #2 rich/lean flag |
| 7 | TE+E1 diagnostic terminal |

Some labels are invertible per-engine in the vendor app — surface them as config
options rather than hardcoding if you care about every variant.

### 9.4 Air-metering presets (channel 105)

The box ships one raw byte; how to interpret it depends on what the engine actually
has. The vendor app exposes these presets — match yours to the engine:

| Preset | Formula | Unit |
|---|---|---|
| 0 | VAF flapping AFM 0–5 V | `V = raw × 5/256` |
| 1 | MAP, naturally aspirated, 0–166 kPa | `kPa = raw × 166/255` |
| 2 | MAP, turbo, 0–247 kPa | `kPa = raw × 247/255` |
| 3 | MAF 0–510 g/s | `g/s = raw × 2` |
| 4 | Other 0–5 V sensor | `V = raw × 5/256` |
| 5 | 3VZ-FE AFM (CFM curve) | see `tables.rs` |
| 6 | ST205 MAP | `kPa = raw × 278/255` |
| 7 | MAF 0–100 g/s | `g/s = raw × 2` |

If your readings look wrong by a constant factor, you're on the wrong preset —
this is the #1 setup mistake.

---

## 10. Fault codes (CEL)

The reader firmware can **stream diagnostic fault codes**. You don't decode blink
timing yourself — the box already did — you just watch opcodes 6 and 7:

- Opcode **6** — code arrives live; `payload[1]` is the code **if `payload[1] < 100`**.
- Opcode **7** — code came from long-term memory; value is **`payload[1] − 100`**.
- Code **1** is suppressed (it means "normal condition").
- Opcode **5** = no events (quiet). Some devices start/stop the CEL stream on request
  (the `CEL` command with `'O'`/`'-'`).

Code descriptions (as shipped in the vendor app — share and enjoy):

**Early set (1–14):** 2 "Air Flow Meter signal" · 3 "Ignition signal" · 4 "Engine
Coolant Temperature Sensor signal" · 5 "Oxygen Sensor" · 6 "RPM signal (Crank Angle
Pulse)" · 7 "Throttle Position Sensor signal" · 8 "Intake Air Temperature Sensor
signal" · 9 "Vehicle Speed Sensor signal" · 10 "Starter signal — circuit" · 11
"Switch signal — A/C switch ON during diagnosis" · 12 "Knock sensor (KS) — circuit" ·
13 "Knock control — malfunction" · 14 "Turbocharger (TC) pressure".

**Main set (11–85):** 11 "ECM power supply" · 12/13 "Engine speed (RPM) sensor" ·
14 "Ignition reference signal — no signal" · 16 "Transmission control signal" ·
21 "Heated oxygen sensor — front circuit" · 22 "ECT sensor circuit" · 23/24 "IAT
sensor circuit" · 25/26 "Mixture control — continuously lean/rich" · 27 "HO2S — rear
circuit" · 28 "No. 2 Oxygen Sensor signal" · 31 "MAP or VAF sensor circuit" ·
32 "Airflow meter" · 34/35 "Turbo wastegate pressure / PIM line" · 41 "Throttle
position sensor circuit" · 42 "VSS circuit" · 43 "Starter signal circuit" · 51
"Switch condition signal" · 52/55 "Knock sensor — front/rear circuit" · 53 "Knock
control — ECU malfunction" · 54 "Inter-cooler ECM signal" · 71 "EGR system
malfunction" · 72 "Fuel cut solenoid — open circuit" · 78 "Fuel pump control circuit" ·
81–85 "TCM communication".

---

## 11. Trip computer & fuel math

Turn injector pulse width + RPM + speed into a trip computer:

```
fuel per sample (cc) = PW_ms × (injSize_cc_per_min / 60000)
                       × cylinders × events × 0.5 × (RPM / 60) × Δt_seconds
```

- `PW_ms = raw × 0.125` (channel 101)
- `injSize` — your injector flow, cc/min (155 cc/min is a common 90s Toyota figure;
  the vendor app's presets are per-engine)
- `cylinders` — injector count (4)
- `events` — injection events per 2 revolutions (presets use 1)
- `0.5 × RPM/60` = injection events per second
- `Δt` — your sampling interval in seconds

**Worked example:** a 4-cylinder at 2500 rpm, PW 3.0 ms, 155 cc/min, 1 event, Δt 1 s:

```
cc = 3.0 × (155/60000) × 4 × 1 × 0.5 × (2500/60) × 1  ≈ 0.65 cc/s ≈ 2.3 L/h
```

Display conversions:

```
L/100km = cc_per_km × 0.1                    (cc/km → L/100km)
MPG(UK) = km/cc × 4546.092 × 0.6213712
MPG(US) = km/cc × 3785.412 × 0.6213712
km/L    = km/cc × 1000
L/h     = liters per second × 3600
```

Trip state: keep a running distance (`speed × Δt`) and fuel total; recompute
consumption; reset on demand. Sample at ~1 Hz — faster just adds noise.

> **Heads-up on the vendor app:** it mixes two different Δt values (1.335 s vs
> 2.5 s vs 4806 ms) in different code paths, producing inconsistent results, and has a
> L/h unit bug. Use **one consistent measured Δt** and you'll be more correct than the
> original.

---

## 12. Device variants: type-1 and ELM327 modes

The vendor app classifies adapters by MAC and runs one of several protocol readers:

| Family | Protocol | Notes |
|---|---|---|
| TOYOCOM / TOYOSRS (native) | §4–§11 of this guide | the main event; CRC-framed |
| "type 1" readers | **fixed 13-byte records**, no framing, no CRC, no commands | pure stream |
| ELM327-style (some newer boxes) | ASCII AT/PID commands | see below |

### Type-1: 13-byte raw records

```
[type, INJ, IGN, IAC, RPM*, VAF, ECT, TPS, SPD, OX1, OX2, BS1, BS2]
```

- A leading `0xFF` byte is a resync marker — skip it and re-read 13 bytes.
- If `type == 0x52` (`'R'`), RPM is two bytes: `RPM = (b1 × 200 + b2) / 25`.
  Otherwise RPM is the single byte at index 4.
- If the `type` byte changes between records, disconnect and reconnect (it means
  the adapter/vehicle pair changed — the app treats it as a hard error unless a
  "trash data" preference is set).
- Values map through the same math as §9.

### ELM327-style boxes

Some newer adapters present a classic ELM327 ASCII interface instead. The vendor app
runs this init sequence, then polls standard OBD-II PIDs:

```
AT Z  →  AT E0 (×2)  →  AT M0  →  ATH0  →  AT L0  →  AT ST 3e
      →  AT AT1  →  AT SP A<n>     (protocol: 0..9/A = auto/J1850 PWM/J1850 VPW/ISO9141/KWP...)
      →  01 00 (×2)  →  01 20  →  01 40  →  09 00
```

Poll loop: `01 0C` (RPM = (A×256+B)/4), `01 0D` (speed, km/h = A), `01 10`
(MAF = (A×256+B)/100 g/s), `01 05` (coolant = A − 40), `01 0B`/`01 33` (MAP/baro kPa),
`01 0E` (timing = A/2 − 64), `01 11` (TPS = A×100/255), `01 43`/`01 44` (AFR), and
responses parse as `41 <pid> <A> <B>`. Read until `'>'`; strip whitespace and
`BUS INIT` / `SEARCHING` chatter; a pure-hex response is data, anything else means
"no data this cycle".

---

## 13. CSV log format (interoperability)

The vendor app exports/imports CSV logs. If you write this format, your files import
into the original app (and vice versa). Structure:

- Every field double-quoted, comma delimiter, `\n` line endings.
- The machine-readable section sits between the markers `"raw_data_ahead"` and
  `"raw_data_ended"`, one row per sample, **20 columns**:

```
"obj_id","ecu","inj","ign","iac","rpm","vaf","ect","tps","spd","ox1","ox2","bs1","bs2",
"---","timestamp","---","desc","mac","epoch_s"
```

- All values are **raw bytes** (decode with §9); `timestamp` is
  `yyyy-MM-dd HH:mm:ss_SSS`; `epoch_s` is unix seconds. The importer is tolerant —
  it splits naively on `,`, accepts 19/20 columns, and parses floats after
  swapping `,` → `.`.

Our Rust tool writes exactly this section (plus a human-readable header), so logs
round-trip between implementations. If you build your own thing, consider emitting
the same block — interop is free.

---

## 14. Example code: minimal Python reader

A complete, runnable reference implementation ships at
[`examples/minimal_reader.py`](examples/minimal_reader.py). The heart of it:

```python
import socket, struct, zlib

def make_frame(payload: bytes) -> bytes:
    total = len(payload) + 6
    body = bytes([total, total]) + payload
    return body + zlib.crc32(body).to_bytes(4, "big")

def parse(buffer: bytearray):
    """Yield payloads from a rolling buffer. Drops resync/CRC-bad frames."""
    while len(buffer) >= 2:
        if buffer[0] != buffer[1]:      # length bytes must match
            del buffer[0]               # resync: drop ONE byte
            continue
        n = buffer[0]
        if not (6 <= n <= 2048):
            del buffer[0]
            continue
        if len(buffer) < n:
            return                       # need more bytes
        raw = bytes(buffer[:n])
        del buffer[:n]
        if zlib.crc32(raw[:-4]) != struct.unpack(">I", raw[-4:])[0]:
            continue                     # bad CRC — drop silently
        yield raw[2:-4]                  # the payload

sock = socket.socket(socket.AF_BLUETOOTH, socket.SOCK_STREAM,
                     socket.BTPROTO_RFCOMM)
sock.connect(("98:DA:60:XX:XX:XX", 1))   # your adapter's MAC, channel 1
sock.sendall(make_frame(b"PING"))

buf = bytearray()
while True:
    buf += sock.recv(4096)
    for payload in parse(buf):
        op = payload[0]
        if op == 12:
            print("ping ok")
        elif op == 69:                    # RPM
            raw = payload[1]
            print(f"RPM: {'0 (stopped)' if raw == 75 else raw * 25}")
        elif op == 71:                    # coolant — needs the lookup table
            print(f"ECT raw: {payload[1]}  (see tables.rs for the °C curve)")
```

The full script adds the coolant/ignition tables, a reconnect loop, and a
text dashboard. For a much more complete implementation (TUI, trip computer,
logging, fault codes — everything in this guide), read the Rust source in this
repository.

---

## 15. Gotchas and hard-won lessons

1. **CRC trouble is almost always framing trouble.** If every frame fails CRC,
   you're desynced — check that you drop exactly *one* byte on resync, not two.
2. **The length byte is duplicated.** Reading a single length byte will desync you
   on the first byte of the payload that happens to equal the length.
3. **Frames < 256 bytes only.** LEN is one byte. Never expect a frame ≥ 256 bytes;
   the largest command payload is ~66 bytes.
4. **`0xFFFF` means "absent"** in async-block fields — render as `—`, never as 65535.
5. **RPM has a sentinel:** raw 75 = 0 rpm, not 1875. Don't let your engine
   "idle" at 1875 rpm on the display.
6. **Ignition timing is inverted** relative to the raw table (`−table[raw] + offset`)
   and negative means BTDC. Get this wrong and your timing reads backwards.
7. **Ping every ~20 s**, or some firmware drops the link. And treat disconnects as
   routine: retry ~5 times with a few seconds between attempts.
8. **Poll `GETCFG` every ~400 ms after connect** until the config arrives if you
   need the thresholds — the box doesn't announce readiness.
9. **The adapter needs healthy voltage** — the vendor app flat-out refuses fault-code
   reads below 10 V ("Battery voltage must be > 10v"). Homeschool-grade advice: get
   the engine running before you trust a CEL readout.
10. **Reader differences are real:** earlier boxes wait up to ~6 s on a dead link
    before timing out; one later revision waits *forever* (we bounded it to 6 s in
    our implementation — you should too).
11. **Modelling the vendor app is optional.** Several vendor quirks are outright bugs
    (a broken supported-PID mask for PIDs above 0x20, the mixed fuel-computation
    timestep, a L/h unit slip). We documented them so you can recognize them — not
    so you can reproduce them. Be *more* correct than the original.
12. **The guessed "1KT-TE" engine in early notes is most likely 1KZ-TE** — pick the
    closest preset (the protocol layer doesn't care; the preset only changes
    metering/fuel math).

---

## 16. Where to go next

- **`PROTOCOL.md`** (repo root) — the fully-cited engineering reference: every claim
  in this guide carries a source annotation there, including line-level references
  from the decompiled vendor app for the brave.
- **`src/proto/`** — the Rust implementation: frame codec (`frame.rs`), opcode
  dispatch (`decode.rs`), the extracted lookup tables (`tables.rs`), and all the
  unit math (`gauges.rs`), each with unit tests you can crib vectors from.
- **`tools/analysis/`** — the raw reverse-engineering notes (framing, commands,
  gauges, trip/fuel/config) if you want the gritty detail.
- **`tools/gen_tables.py`** — regenerate the numeric tables from the decompiled
  sources if you set up your own toolchain.

**This protocol was recovered by observing a device we own and studying how its
companion app talks to it — for interoperability.** Protocol facts want to be free;
old cars want to be hacked on. If you build something cool with this — a rally
computer, a diesel HiAce glow-plug watcher, a CAN-bridge for your classic — put it
on GitHub so the next person with a 30-year-old Toyota finds it in five minutes
instead of five weeks.

*— the crew behind OpenTOYOBD1. Huge thanks to ZF-ScanTools — none of this exists without them.*
