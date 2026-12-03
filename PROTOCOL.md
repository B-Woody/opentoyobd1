# TOYOBD1 Adapter Protocol — Reverse-Engineering Notes

**Source:** `zfapps.toyobd1` (TOYOBD1 by ZF-Scantools), versionName `2026-08-21`, versionCode 222,
decompiled from `classes.dex` with jadx 1.5.7 into `decompiled/sources/`.
All file references below are relative to `decompiled/sources/`. This is the implementation
contract for `toyobd1-tui`.

Target vehicle: 1998 Toyota HiAce (engine given as "1KT-TE" — verify; protocol layer is
engine-agnostic, the adapter streams whatever its firmware supports).

---

## 1. Transport layer

* **Classic Bluetooth SPP (RFCOMM)** — NOT BLE. `X/C0064b.java` (a modified Android
  BluetoothChat service).
  * Service UUID: `00001101-0000-1000-8000-00805F9B34FB` (standard SPP).
  * Secondary UUID used for special devices (`type == -2`): `00001201-0000-1000-8000-00805F9B34FB`
    (`X/C0064b.java:21-24`, connect at `:432`).
  * Service record name `"BluetoothChatSecure"`; app can also listen (slave/display mode)
    and names the peer `"SLAVE_DISPLAY"` when unknown.
  * No baud rate setting — RFCOMM is a virtual serial port; timing comes from app-side polling
    (see §2.3).
* **Auto-reconnect:** 5 attempts per disconnect (`f396h = 5`; `X/C0064b.java:234-240, 548-554`).
* Message protocol between service and UI: Android `Handler` messages
  (1 = state change, 4 = connected, 5 = toast/error, 1007 = connection lost,
  data messages 10000–11502 — see tables).

## 2. Protocol A — native framed protocol (TOYOCOM / OBD1READ / TOYOSRS family)

Used by device types 1, 3, 4 (see §4). Three reader variants:
`C0072j` ("type 1", raw 13-byte packets — §2.8), `C0073k` ("ConnectedTOYOCOM_v0_Thread",
type 3), `C0074l` ("ConnectedTOYOSRSThread", type 4).

### 2.1 Frame format (types 3 & 4; both directions)

```
[LEN] [LEN] [payload ...] [CRC32_0] [CRC32_1] [CRC32_2] [CRC32_3]
```

* `LEN` = **total frame length** (payload_len + 6: two length bytes + 4 CRC bytes), sent as
  **two identical bytes**.
* `payload[0]` (frame byte 2) = **opcode**; `payload[1]` (frame byte 3) = first argument.
* **CRC** = standard `java.util.zip.CRC32` (IEEE 802.3 / zlib: poly 0xEDB88320 reflected,
  init 0xFFFFFFFF, init xor + final xor 0xFFFFFFFF — i.e. `crc32fast` in Rust), computed over
  **all bytes except the trailing 4 CRC bytes**, appended **big-endian**.
  (`X/C0077o.java` — `e()` extracts the low 32 bits of the 64-bit value as 4 BE bytes;
  `b()` splits received frames into data + 4 CRC bytes and compares.)
* TX construction (`X/AbstractC0069g.java:68-97`): caller passes `[0,0,..payload..]`;
  the two leading zeros are overwritten with `LEN = len+4`, then 4 CRC bytes appended.
  * Example — PING: wire = `0A 0A 50 49 4E 47 <crc32("\\x0A\\x0APING" as 4×BE)>`.
* **Unsecured/raw mode** (`f(bArr,false)`): unframed raw bytes — used for legacy flows.
* RX parsing (`X/AbstractC0071i.java:24-80`):
  * Read 2 bytes; if **not equal** → out of sync; if `f462k` panic-flag, skip 1 byte and
    return (the code calls this "PanicShifted alignement").
  * `LEN = byte & 0xFF`; read `LEN-2` more bytes into `frame[0..LEN-1]`.
  * CRC over `frame[0..LEN-5]`, compare with `frame[LEN-4..LEN-1]`.
* **Reader loop** (`X/AbstractC0071i.java:184-215`, `X/C0074l.java:155-188`):
  1. Wait until ≥3 then ≥4 bytes are available (20 ms sleep steps; 300-step ≈ 6 s timeout,
     then error msg 10000).
  2. If a frame took >200 ms to arrive, `skip(3)` ("skipped 3 bytes because they're too old")
     and resync.
  3. Parse frame, verify CRC ("CRC Validation failed" logged otherwise), dispatch opcode.

### 2.2 Commands (TX) — ASCII mnemonics (`X/U.java`)

Built as `[0,0] + ASCII`, wrapped per §2.1. `O` = 0x4F (`(byte) 79`) = "on";
off is `0x00` in most commands, `-` (0x2D) in `CEL`/`SETCFG` context (`l()` returns `O`/`-`,
`X/AbstractC0071i.java:180-182`). The 32-byte `[pw]` field = PBKDF-free **SHA-256** of the
password; default password is `"admin"` (stored Base64 if changed) (`X/U.java:57-67,105-116`).

| Command | Bytes (after the `00 00` prefix) | Meaning / reply |
|---|---|---|
| `PING` | `50 49 4E 47` | keep-alive; reply opcode 12 (=PING ACK) |
| `RPWR` | `52 50 57 52` | request password change? → reply opcode 2 (PWD_REQUEST) |
| `RPWC` | `52 50 57 43` + `[pw]` (32B) | password confirm → reply opcode 3 (PWD_CONFIRMATION) |
| `GETCFG` | `47 45 54 43 46 47` | read config → reply opcode 4, payload layout §2.4 |
| `GETTMP` | `47 45 54 54 4D 50` | read device temperature → reply opcode 14 |
| `GETVCC` | `47 45 54 56 43 43` | read supply voltage → reply opcode 15 |
| `SETASS` | `53 45 54 41 53 53` + `[pw]` + cfg fields | assembly-test config write |
| `CEL` | `43 45 4C` + `[pw]` + `O`/`-` | check-engine-lamp control |
| `SETCFG` | `53 45 54 43 46 47` + `[pw]` + cfg fields | write config (§2.4) |
| `SETFAN` | `53 45 54 46 41 4E` + `[pw]` + `O`/`0x00` | fan control |
| `SETOBD` | `53 45 54 4F 42 44` + `[pw]` + bit | OBD mode flag |
| `SETTC` | `53 45 54 54 43` + `[pw]` + bit | TC flag |
| `SETTS` | `53 45 54 54 53` + `[pw]` + bit | TS flag |
| `SETVF2` | `53 45 54 56 46 32` + `[pw]` + bit | VF2 flag |
| `SETWRN` | `53 45 54 57 52 4E` + `[pw]` + bit | warning enable |

All in `X/U.java:69-261`. SET* config payloads carry 16-bit fields **little-endian**
(e.g. `bArrArray[3], bArrArray[2]` order).

### 2.3 RX opcodes (types 3 & 4) — `X/C0073k.java`, `X/C0074l.java`

| Opcode | Log tag | Meaning | App message |
|---|---|---|---|
| 0 | UNKNOWN_COMMAND | unknown | 10000 |
| 2 | PWD_REQUEST | password stage | 10002 |
| 3 | PWD_CONFIRMATION | password stage | 10003 |
| 4 | DEV_CONFIG | config reply (§2.4) | 10004 |
| 5 | NO_CEL_ASYNC_ID | no CEL events | 10005 |
| 6 / 7 | CEL_ASYNC_ID | **CEL async events** (see below) | 10064 / 10007 |
| 8–11 | — | ACKs w/ value `frame[3]` | 10008–10011 |
| 12 | PING ACK | PING reply | (logged) |
| 13, 32, 34, 35 | — | **multi-field stats frames** (§2.5) | 10064 (13/6), or ACK-style |
| 14 | GET_TEMP | device temp = `frame[6]` (1 byte) | 10014 |
| 15 | GET_VCC | supply = u32 **big-endian** `frame[3..6]` | 10015 |
| 33 | FANDATA_ASYNC_ID | fan data array | 10033 |
| 65 | ECU_DATA | ECU id byte | 10064 (gauge 113) |
| 66 | INJ_DATA | injector opening duration | gauge 101 |
| 67 | IGN_DATA | ignition timing | gauge 102 |
| 68 | IAC_DATA | IAC valve | gauge 103 |
| 69 | RPM_DATA | RPM | gauge 104 |
| 70 | VAF_DATA | vane air flow | gauge 105 |
| 71 | ECT_DATA | engine coolant temp | gauge 106 |
| 72 | TPS_DATA | throttle position | gauge 107 |
| 73 | SPEED_DATA | vehicle speed | gauge 108 |
| 74 | OX1_DATA | O2 sensor 1 | gauge 109 |
| 75 | OX2_DATA | O2 sensor 2 | gauge 110 |
| 76 | BS1_DATA | BS1 | gauge 111 |
| 77 | BS2_DATA | BS2 | gauge 112 |
| 83 ('S') | EMPTY_DATA | nothing new | — |

*Single-value frames* (65–77): value = `frame[3]` (1 byte) → gauge class (see §3).
*CEL events* (6/7): `value = frame[3]`; if `< Z.f.f754t` → record type `Z.g` (gauge code 204,
value as-is) else `Z.f` (code 203, value − `f754t`). `f740h == 1` events are suppressed.
(`X/C0073k.java:68-111`.)

### 2.4 Config reply (opcode 4) — `U` data class, `X/U.java:288-335`

Payload = `frame[3 .. LEN-5]` (59 bytes), parsed as:

| Offset | Field |
|---|---|
| 0–3 | `code_version[4]` |
| 4–7 | `eeprom_boolean_states_word` (u32 LE) — bit flags: 0x10 light? 0x08 ?, 0x200 TC?, 0x400 TS?, 0x100 OBD?, 0x800 TS?, 0x80 VF2?, 0x40 OBD (see `SET*` bit tests) |
| 8–39 | `system_password[32]` |
| 40–41 | high_temp_threshold (u16 LE) |
| 42–43 | low_temp_threshold (u16 LE) |
| 44 | pre_emptive_fan_on_duration (u8) |
| 45–46 | low_speed_threshold (u16 LE) |
| 47–48 | high_speed_threshold (u16 LE) |
| 49–50 | operating_temp (u16 LE) |
| 51–52 | overheating_temp (u16 LE) |
| 53–54 | low_batt_threshold (u16 LE) |
| 55–58 | `ram_boolean_state_word` (u32 LE) — bit0 fan-on, bit1 ?, bit5 warning |

(`U(int[])` ctor; the Bundle in `U.u()` names every field.)

### 2.5 Multi-field stats frames (opcodes 13/32/34/35) — `X/C0073k.java:446-570`

All u16 fields **big-endian**, `0xFFFF` = absent (skip).

| Frame offset | Gauge code | Class |
|---|---|---|
| 4–5 | 201 | `Z.e` |
| 6–7 | 205 | `Z.w` |
| 8–9 | 206 | `Z.t` (links to the `Z.e`) |
| 10–11 | 207 | `Z.w` |
| 12–13 | 208 | `Z.w` |
| 14–15 | — (flag) | `y.f816u` = one of `Z.y.f811w/812x/813y` by which byte ≠ 0 |
| 16–17 | 209 | `Z.w` |
| 18–19 | 210 | `Z.w` |
| 21, 28, 35 | 3 × block | `n()` — see below |

Trip block (`n()`, 7 bytes at offset `o`): `type = frame[o]` (0→gauge 205, 1→210, 2→207);
`a = u16(frame[o+1..o+2])`, `div = frame[o+3]`, `c = u16(frame[o+4..o+5])`;
then: `f2 = c/10`, `f4 = a/10`, and stored on the record:

* `f745m = f2 / div`
* `f746n = (f4 − f2) / div`
* `f743k = (div / f4) * 1000  (if f4≠0)`
* `f744l = (int) f4`

These look like **fuel-economy blocks** (distance/consumption/divisor); exact semantics TBD —
see analysis notes 04.

### 2.6 Passwords

* `RPWR` / `RPWC` stages, opcodes 2/3 (flag in `frame[3]`; `h()` handles, `X/AbstractC0071i.java:98-144`).
* Default password constant `"admin"`; stored password = Base64(SHA-256) in app prefs
  (`U.b()`, `U.t()`).

### 2.7 Timing / keep-alive

* Reader loops poll at 20 ms steps; reconnect up to 5×; PING/GETVCC/GETCFG are the
  keep-alive/config verbs; opcode 83 = device idle.
* Data flows **asynchronously** — the adapter decides what to stream; the app mostly
  listens and sorts opcodes. (Streaming starts implicitly after connect; `SETOBD` and
  related flags configure behavior.)

### 2.8 Type-1 devices — raw 13-byte packet protocol (`X/C0072j.java`)

No framing, no CRC. Loop reads **13 bytes** per packet:
`[type, INJ, IGN, IAC, RPM*, VAF, ECT, TPS, SPD, OX1, OX2, BS1, BS2]`.

* `type` (`frame[0]`): packet type/flavor; `0xFF` = idle — the reader treats a leading 0xFF
  as sync and re-reads the packet starting from the next byte; if type changes between
  consecutive packets → force reconnect (`X/C0072j.java:36-40,64-66`).
* `'R' (0x52)` special: RPM = `(b1*200 + b2) / 25.0` (two bytes); otherwise RPM = `b4`.
  (Formula start bit low — needs live capture to double-check scaling; see TODO.)
* All other fields = single raw bytes → per-gauge math in §3.
* App message: `obtainMessage(2, 13, -1, Z.n record)`; DB row = exactly these 13 columns
  (`X/C0068f.java:239-255`).

## 3. Gauge value classes (`Z/*`) — display math (types share these)

| Code | Class | Meaning | Raw → value | Display |
|---|---|---|---|---|
| 101 | `Z.m` | Injector opening duration | `µs = raw*125` (`B()`, `Z/m.java:21-23`) | ms = `µs/1000` (`u()`) |
| 102 | `Z.l` | Ignition timing | table `f767t[raw]` ∈ [−30.0 … +89.4]° (`Z/l.java:16`) | `+x.x`° |
| 103 | `Z.k` | IAC valve | `% = raw/2.55` (`u()`) | `%` |
| 104 | `Z.q` | RPM | `rpm = raw*25` (`Z/q.java:21-23`); display `75 → 0` sentinel | RPM |
| 105 | `Z.x` | VAF | TBD (analysis notes) | V |
| 106 | `Z.h` | Coolant temp | table `f759v[255 - raw]` °C (256-pt thermistor curve, `Z/h.java:29`); invert option; °F via `c0.a.q0` | °C/°F |
| 107 | `Z.u` | TPS | piecewise curve `f794t` (9 pts) via `d.n()` (`Z/u.java:34`) | % |
| 108 | `Z.s` | Vehicle speed | `km/h = raw`; tire/gear scale `Y.t.f702s`; mph = ×0.6213712 | km/h / mph |
| 109/110 | `Z.r` | O2 sensors 1/2 | curve {0:20, 64:10, 128:0, 192:−10, 255:−20} (`Z/r.java:10`) | mV/% TBD |
| 111 | `Z.b` | BS1 | TBD | |
| 112 | `Z.c` | BS2 | TBD | |
| 113 | `Z.d` | ECU id | raw byte | — |
| 201 | `Z.e` | stats value | u16 | — |
| 203/204 | `Z.f`/`Z.g` | CEL event / counter | u16 | — |
| 205/207–210 | `Z.w` | stats values | u16 | — |
| 206 | `Z.t` | fuel block | see §2.5 | — |

* `Z.n` = full 13-field record (type-1 packets); `Z.y` = frame record wrapping multiple
  values (`f815t[]` array + flag `f816u`).
* Unit/display config: `Y.t` (speed scale `f702s`, unit flags `f703t/f704u/f705v`, warning
  flags `f706w`).

## 4. Device classification

`X/B.java` + `X/C0068f.java`: the app matches the **adapter's MAC address** against three
lists (and a downloaded update list) to pick the protocol:

* Hardcoded lists in `X/C0068f.java:23`, `:26`, `:30` — **mapping confirmed** via seeder
  `U()` at `:1786-1796`: `e()` → `f422f` → **type 1**; `g()` → `f423g` → **type 3**;
  `f()` → `f424h` → **type 4**.
* Downloaded update list: parse of `https://chidoken.blogspot.com/2023/12/or.html`
  (comma-separated MACs between markers; `X/B.java:97-162`), stored in local SQLite
  (`myDatabase.db`).
* Type → reader: `0 → C0070h` (ELM327), `1 → C0072j`, `3 → C0073k`, `4 → C0074l`
  (`X/C0064b.java:441-472, 447-465`). Unknown devices fall back to ELM327 mode.
* Observed OUIs: `98:D3:31:…`, `98:D3:51:…`, `98:DA:60:…`, `20:16:08:04:…`, `20:17:01:…`,
  `00:13:EF:10:…`, `00:21:13:00:…`, `02:11:23:34:…`, `AB:xx:xx:57:34:02`, `30:14:11:…`.
  (HC-05/HC-06-style modules and knock-offs.) → for the TUI: try name-first, allow manual
  protocol selection.

## 5. Protocol B — ELM327-compatible mode (fallback / type 0, `X/C0070h.java`)

Transport: ASCII line protocol over SPP. Command = `"<cmd>\\r"`; response = bytes until `'>'`
prompt; whitespace, `.`, `BUS INIT`/`SEARCHING` stripped; remaining hex chars → byte list
(`O/a.java:78-114,138-167`). App serializes all requests (`synchronized (a.class)`).

**Init sequence (`X/C0070h.java:220-232`):**
`AT Z` (reset) → `AT E0` ×2 (echo off) → `AT M0` (memory off) → `ATH0` (headers off) →
`AT L0` (linefeeds off) → `AT ST 3E` (timeout 62 → 0x3E = 62 units ≈ 1.28 s) → `AT AT 1`
(adaptive timing on).

**Protocol set:** `AT SP A<n>` (auto-set protocol n: 1 SAE J1850 PWM, 2 VPW, 3 ISO 9141-2,
4 ISO 14230-4 KWP, 5 KWP fast, 6–9 ISO 15765-4 CAN variants, 10 J1939) — `T/m.java`, enum `V.b`.
Startup probes: `01 00`, `01 20`, `01 40` (supported PID pages), `09 00` (VIN).

**PID command table (all via `O/Q/R/S/U/T` classes):**

| Class | Request | ID | Value math | Unit |
|---|---|---|---|---|
| `U.c` | `01 05` | 5 | `b2 − 40` | °C / °F (`U/d.java:16`) |
| `U.a` | `01 0F` | 15 | `b2 − 40` | °C/°F (intake) |
| `U.b` | `01 46` | 70 | `b2 − 40` | °C/°F (ambient) |
| `Q.b` | `01 04` | 4 | `b2*100/255` | % (load) |
| `Q.a` | `01 43` | 67 | `(b2*256+b3)*100/255` | % (abs load) |
| `Q.d` | `01 0C` | 12 | `(b2*256+b3)/4` | RPM |
| `Q.e` | `01 11` | 17 | `b2*100/255` (poller ×0.9) | % (TPS) |
| `Q.c` | `01 10` | 16 | `(b2*256+b3)/100` | g/s (MAF) |
| `O.d` | `01 0D` | 13 | `b2` | km/h (×0.6213712 → mph opt.) |
| `P.a` | `01 0E` | 14 | `b2/2 − 64` | ° (timing) |
| `R.a` | `01 44` | 68 | `((b2*256+b3)/32768)*14.7` | AFR :1 |
| `R.b` | trims | 666 | `(b2 − 128) * 0.78125` | % (ST/LT bank 1/2) |
| `R.c` | `01 34` | 52 | `((b2*256+b3)/32768)*14.7` | AFR :1 (O2 λ) |
| `S.a` | `01 33` | 51 | TBD (baro) | — |
| `S.b` | `01 0B` | 11 | TBD (MAP) | — |

Bytes indexed from response payload start (`f56b[2]`, `f56b[3]` = message bytes 2/3 after
the echoed request bytes are stripped). Display strings/units in each class.

**Default dashboard poll loop** (`X/C0064b.java:379-410`, poller `X/C0085x.java`;
device must be type 0): `U.c`, then 8 rounds of
`Q.d, (Q.e, O.d), Q.c, S.b, (P.a every other round)`. Poller maps ids → records:
5→coolant `Z.h`, 11→`Z.x`, 12→RPM `Z.q` (value/25), 13→speed `Z.s`, 14→timing `Z.l`,
16→`Z.x`, 17→TPS `Z.u` (×0.9). Other ids polled when configured.

## 6. Trip computer & logging (app side)

* SQLite `myDatabase.db`: tables `TRIP` (distance + fuel accumulation),
  `TOYOBD1LOG` (13 raw columns: INJ, IGN, IAC, RPM, VAF, ECT, TPS, SPD, OX1, OX2, BS1, BS2),
  `WRAPPER` (rich records: ENTRY_TYPE1..7 with INTEGER/FLOAT/AVG/SAMPLE fields + FAN_DATA),
  `MEASURE`/`CURVE` (gauge definitions), license tables.
* Trip = per (MAC, ECU) rows; `TRIP_DISTANCE`, `TRIP_FUEL` floats; updates from frame
  blocks (§2.5) — exact formulas in analysis notes 04.

## 7. Open questions / TODO

- [ ] `Z.x` (VAF), `Z.b`/`Z.c` (BS1/BS2), `Z.r` O2 mV scale, `S.a`/`S.b` conversions.
- [ ] Trip-block semantics (§2.5) — confirm L/100km vs MPG derivation.
- [ ] DTC / blink-code support: NOT YET LOCATED (maybe CEL events only). If the app lacks it,
      implement standard Toyota OBD1 blink-code decoding as an enhancement.
- [x] List→type mapping confirmed (`X/C0068f.java:330-340, 1786-1796`).
- [ ] Live capture recommended for: type-1 'R' RPM formula; GETTMP units; SET* bit meanings.

---
*v0.1 — working draft compiled from decompiled sources; to be reconciled with per-area
analysis notes (tools/analysis/*.md) before finalizing.*
