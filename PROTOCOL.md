# TOYOBD1 Adapter Protocol — Complete Reference (v1.0)

Reverse-engineered from **TOYOBD1** (`zfapps.toyobd1` by ZF-Scantools, versionName `2026-08-21`, versionCode 222), decompiled from the APK's `classes.dex` with jadx 1.5.7. Selected findings were additionally verified against raw DEX bytecode with androguard. This is the implementation reference for **OpenTOYOBD1**. Unless a section says otherwise, it describes the Android app, not a hardware measurement or a feature of the Rust port. The Rust TUI reads the native CRC-framed telemetry **and** the type-1 13-byte stream (`--protocol type1`); ELM327 remains a documented vendor path only.

* Full detail with per-claim code quotes: `tools/analysis/01-frame-codec.md` (framing & readers), `02-commands.md` (command catalog), `03-gauges-formulas.md` (value math), `04-trip-fuel-dtc-config.md` (trip, fuel, CEL/DTC, log format, configuration).
* Decompiled sources: `decompiled/sources/` (gitignored); all `file:line` refs below point there.
* Target vehicle for this project: 1998 Toyota HiAce Super Custom — KZH100G chassis, 1KZ-TE engine (early notes said "1KT-TE"; resolved). The protocol is engine-agnostic; the closest app engine preset is "1KZ-TE 95-9X Landcruiser".
* Hardware status: first real capture 2026-12-03 — an OBD1READ (type 1) reader on the 1998 HiAce, engine idling and parked; that session's first frame is a test vector in `src/proto/type1.rs`. No driving has been verified; native-path readers have had no hardware capture at all.

---

## 1. Transport, connection lifecycle, timings

### 1.1 Bluetooth
* **Classic Bluetooth SPP (RFCOMM)** — not BLE. Standard SPP UUID `00001101-0000-1000-8000-00805F9B34FB`; special devices use `00001201-0000-1000-8000-00805F9B34FB` (`X/C0064b.java:21-24,432`).
* Service record name `"BluetoothChatSecure"`; peer name fallback `"OBD1READ"` / `"SLAVE_DISPLAY"`.
* No baud/parity settings — RFCOMM virtual serial; pacing is app/protocol driven.
* Auto-reconnect budget: **5 attempts** (`X/C0064b.java:54,234-244`).

### 1.2 Device classification (which protocol a device speaks)
`X/B.b(ctx, mac)` → type via MAC lookup in SQLite table `OBD1LICENSE` (`SELECT KEYL,TYPE FROM OBD1LICENSE`), seeded from three hardcoded MAC lists in `X/C0068f.java:23,26,30` (`e()→type 1`, `g()→type 3`, `f()→type 4` at `:330-340, :1786-1796`) and refreshed online from `https://chidoken.blogspot.com/2023/12/or.html` (inserted as **type 1**) (`X/B.java:97-162`).

| type | reader | protocol |
|---|---|---|
| 0 (unknown) | `C0070h` "ConnectedELM327Thread" | ASCII ELM327 (OBD2-style) |
| 1 | `C0072j` | fixed 13-byte raw frames |
| 3 | `C0073k` "ConnectedTOYOCOM_v0_Thread" | binary framed + CRC |
| 4 / −2 | `C0074l` "ConnectedTOYOSRSThread" | binary framed + CRC (reduced opcode set) |

Connect modes (`X/C0064b.java:441-498`): `-1` = auto (`B.b`); `-2` = special UUID → `C0074l`; `1|2` → `C0072j`; `3|4` → `C0073k`. (Modes 1..4 and assembly mode 0 are effectively unreachable in this build — see 01 §10.)

### 1.3 Keep-alive / polling / timings
* **Binary devices (3/4):** after connect, `GETCFG` is polled every **400 ms** (starting +5 s) until the device replies with config; `PING` keep-alive every **20 s** (first at +30 s). Devices stream data asynchronously; PING ack = opcode 12 (`TOYOBD1Activity.java:207-221,313-322,1226,1686-1688`).
* **ELM327 (type 0):** init sequence (below) then a continuous poll loop, no delay (`X/C0085x.java:56-190`).
* **Type 1:** pure stream, no commands, no keep-alive.

| constant | value | where |
|---|---|---|
| RX buffer | 2048 ints | `X/AbstractC0071i.java:186` |
| wait-loop sleep | 20 ms | `run()` |
| wait-loop cap | 300 iters ≈ 6 s (C0073k) / **unbounded** (C0074l) | `X/AbstractC0069g.java:104`, `X/C0074l.java:138-142` |
| stale-frame skip | 200 ms → `skip(3)` | `X/AbstractC0071i.java:193-198` |
| per-frame read wait | 20×50 ms = 1 s | `X/AbstractC0071i.java:150-162` |
| reconnect budget | 5 | `X/C0064b.java:54` |

### 1.4 Reader→UI message protocol (condensed from 01 §8)
`1` state change · `2` 13-byte frame · `4` connected · `5` toast · `1007` connection lost · `10000` comms failure · `10002/10003` password stages · `10004` EEPROM config · `10005` no CEL · `10007` CEL (op 7) · `10008-10011`, `10013/32/34/35` acks · `10014` temp · `10015` VCC · `10033` fan data · `10064` generic async frame · `11002` ELM init done · `11502` ELM poll result.

---

## 2. Native framed protocol (device types 3 & 4)

### 2.1 Frame format (both directions)
```
[LEN] [LEN] [opcode] [payload …] [CRC32_0..3]      total = LEN bytes
```
* `LEN` = total frame length = template_len + 4, **sent as two identical bytes**.
* Requests are templates `[0,0] + body`; the two zeros are overwritten with LEN (`X/AbstractC0069g.java:76-79`).
* **CRC32** = standard IEEE/zlib (`java.util.zip.CRC32`: poly 0xEDB88320 reflected, init/xorout 0xFFFFFFFF — `crc32fast` in Rust) over bytes `[0 .. LEN-5]` (everything except the 4-byte trailer), appended **big-endian** (`X/C0077o.java`).
* Frames < 256 bytes (LEN is one byte; largest template ≈ 66).

**Reference wire vectors** (also in `src/proto/frame.rs` tests):
```
PING   : 0A 0A 50 49 4E 47 68 ED 95 31
GETCFG : 0C 0C 47 45 54 43 46 47 0F 4B DA 63
GETTMP : 0C 0C 47 45 54 54 4D 50 76 05 33 9A
GETVCC : 0C 0C 47 45 54 56 43 43 6F BC 8B A4
RPWR   : 0A 0A 52 50 57 52 27 CE 88 B6
```

### 2.2 RX algorithm
1. Read 2 bytes; they must be equal (LEN duplicated). If not: resync (panic flag consumes 1 extra byte — "PanicShifted alignement"; otherwise drop).
2. Read `LEN-2` more bytes → `frame[2..LEN]`; CRC check `frame[0..LEN-4]` vs last 4 bytes BE.
3. Invalid CRC → frame silently dropped (log "CRC Validation failed"). Stale partial frames (>200 ms) → `skip(3)` resync. IO failure → disconnect + message 1007 + auto-reconnect.

### 2.3 Command templates (TX, ASCII inside frames) — `X/U.java`
| command | bytes after LEN×2 | password | args |
|---|---|---|---|
| `PING` | `50 49 4E 47` | — | — (reply opcode 12) |
| `RPWR` | `52 50 57 52` | — | — (reply opcode 2 PWD_REQUEST) |
| `RPWC` | `52 50 57 43` | +32B | — (reply opcode 3 PWD_CONFIRMATION) |
| `GETCFG` | `47 45 54 43 46 47` | — | — (reply opcode 4) |
| `GETTMP` | `47 45 54 54 4D 50` | — | — (reply opcode 14) |
| `GETVCC` | `47 45 54 56 43 43` | — | — (reply opcode 15) |
| `SETASS` | `53 45 54 41 53 53` | +32B | 16-bit LE config values, constant byte `0x05`, 8 flag bytes, 1 on/off |
| `CEL` | `43 45 4C` | +32B | 1 byte `'O'`(0x4F)/`'-'`(0x2D) |
| `SETCFG` | `53 45 54 43 46 47` | +32B | 3×16-bit LE, 1 byte, 4×16-bit LE, 4 flag bytes |
| `SETFAN` | `53 45 54 46 41 4E` | +32B | 1 flag (`'O'`/0x00) |
| `SETOBD` | `53 45 54 4F 42 44` | +32B | 1 flag |
| `SETTC` | `53 45 54 54 43` | +32B | 1 flag |
| `SETTS` | `53 45 54 54 53` | +32B | 1 flag |
| `SETVF2` | `53 45 54 56 46 32` | +32B | 1 flag |
| `SETWRN` | `53 45 54 57 52 4E` | +32B | 1 flag |

* Password field = 32 bytes: default `SHA-256("admin")`; else Base64-decoded stored password (`X/U.java:105-116`).
* 16-bit config values are emitted **little-endian** (`[3],[2]` of a BE int — `X/U.java:197`).
* On/off via `l()` = `'O'`(79) / `'-'`(45) (`X/AbstractC0071i.java:180-182`); some commands use `'O'`/0x00.

### 2.4 Config reply (opcode 4) — 59-byte payload (`U(int[])`, `X/U.java:288-335`)
| offset | field |
|---|---|
| 0-3 | code_version[4] |
| 4-7 | eeprom_boolean_states_word (u32 **LE**) |
| 8-39 | system_password[32] |
| 40-41 | high_temp_threshold (u16 LE) |
| 42-43 | low_temp_threshold |
| 44 | pre_emptive_fan_on_duration (u8) |
| 45-46 | low_speed_threshold |
| 47-48 | high_speed_threshold |
| 49-50 | operating_temp |
| 51-52 | overheating_temp |
| 53-54 | low_batt_threshold |
| 55-58 | ram_boolean_state_word (u32 LE) |

### 2.5 RX opcodes — `C0073k` / `C0074l`
| opcode | meaning | notes |
|---|---|---|
| 0 | UNKNOWN_COMMAND | msg 10000 |
| 2 / 3 | PWD_REQUEST / PWD_CONFIRMATION | msgs 10002/10003 |
| 4 | DEV_CONFIG | §2.4, msg 10004 |
| 5 | no CEL events | msg 10005 |
| 6 / 7 | CEL async (§2.7) | msgs 10064 / 10007 |
| 8-11 | acks (value = frame[3]) | msgs 10008-10011 |
| 12 | PING ACK | — |
| 13, 32, 34, 35 | simple acks (value = frame[3]) | msgs 10013/10032/10034/10035 |
| 14 | device temp = frame[6] | msg 10014 |
| 15 | supply = u32 BE frame[3..6] | msg 10015 |
| 33 | fan data array | msg 10033 |
| 65 | ECU id → gauge 113 | + async block |
| 66-77 | INJ/IGN/IAC/RPM/VAF/ECT/TPS/SPD/OX1/OX2/BS1/BS2 → gauges 101-112 | + async block |
| 83 (`'S'`) | empty — nothing new | + async block |

ASCII coincidence: 65-77 = `'A'..'M'` (per-channel frames).

### 2.6 Async block — rides on channel frames 65-77 and 83 (`m()`, `X/C0073k.java:446-570`)

*(DEX-verified: opcodes 13/32/34/35 are plain acks; the extra words below are parsed for opcodes 65-77 and 83. This identifies the carrier opcodes, not a guarantee that every field is present.)* u16 **big-endian**, `0xFFFF` = absent:

| frame offset | gauge code | class | channel |
|---|---|---|---|
| 4-5 | 201 | `Z.e` | **battery** |
| 6-7 | 205 | `Z.w` | **TS** |
| 8-9 | 206 | `Z.t` | **TT** |
| 10-11 | 207 | `Z.w` | **VF2** |
| 12-13 | 208 | `Z.w` | **AB** |
| 14-15 | — | flag `f816u` | 0 off / 1 activated (`f812x`) / 2 malfunction (`f813y`, "severe fault") |
| 16-17 | 209 | `Z.w` | **VF1** |
| 18-19 | 210 | `Z.w` | **TC** |
| 21, 28, 35 | 3 × 7-byte blocks | `n()` | curve channels: type byte 0→TS(205), 1→TC(210), 2→VF2(207); `a=BE16@+1` (skip slot when `0xFFFF`), `div=byte@+3`, `c=BE16@+4`; stored: `f745m=(c/10)/div`, `f746n=((a/10)-(c/10))/div`, `f743k=div/(a/10)*1000`, `f744l=(int)(a/10)` |

### 2.7 CEL (fault codes) decode — opcodes 6/7
* For either opcode, `raw = frame[3]`: `raw < 100` → standard table (`Z.g`, gauge 204, code = raw).
* `raw >= 100` → early table (`Z.f`, gauge 203, code = raw − 100). `Z.f.f754t = 100`. `X/C0073k.java:78–109` chooses the table before using opcode 7 to select a UI message; neither opcode by itself is a stored/live indicator.
* Code value **1 is suppressed** (normal condition). Full description tables: see §5.5 / notes 04 §2.2.

---

## 3. Type-1 protocol — fixed 13-byte frames (`C0072j`)
No framing, no CRC, no commands. 13 bytes per frame; a leading `0xFF` is a resync marker (skip, re-read 13). If the type byte changes between frames → disconnect+reconnect (unless `TRASH_DATA_DISCONNECT` pref).
```
[type, INJ, IGN, IAC, RPM*, VAF, ECT, TPS, SPD, OX1, OX2, BS1, BS2]
```
* If `type == 82 ('R')`: RPM = `(b1*200 + b2) / 25.0` (two bytes); otherwise RPM = `b4`.
* Same gauge math as §5; records are also relayed raw to a "slave display" connection (`C0064b.t()` → raw write, no CRC).

---

## 4. ELM327 mode (device type 0)

### 4.1 Wire format
ASCII command + `\r`; response read until `'>'`; strip whitespace, `BUS INIT|BUSINIT|.`, `SEARCHING`; remaining chars must be pure hex, split into bytes. `41 0D 3C` → `[41,0D,3C]`; data bytes A=`[2]`, B=`[3]`. Writes globally serialized; response cache per command class (`O/c.java`). Non-hex (NODATA/ERROR) → "no data this cycle".

### 4.2 Init sequence (`X/C0070h.java:220-262`)
`AT Z` → `AT E0` ×2 → `AT M0` → `ATH0` → `AT L0` → `AT ST 3e` → `AT AT1` → `AT SP A<n>` (protocol, `<n>`=0..9,A — auto/J1850 PWM/VPW/ISO9141/KWP/KWP-fast/CAN×4/J1939; skipped if unknown) → `01 00` ×2 → `01 20` → `01 40` → `09 00`.

### 4.3 PID commands & math
| class | request | id | value | unit |
|---|---|---|---|---|
| `U.c` | `01 05` | 5 | `A − 40` | °C/°F |
| `Q.b` | `01 04` | 4 | `A*100/255` | % |
| `S.b` | `01 0B` | 11 | `A` | kPa (psi = ×0.14503774) |
| `Q.d` | `01 0C` | 12 | `(A*256+B)/4` | RPM |
| `O.d` | `01 0D` | 13 | `A` (×0.6213712 → mph) | km/h |
| `P.a` | `01 0E` | 14 | `A/2 − 64` | ° (routed to IGN gauge) |
| `U.a` | `01 0F` | 15 | `A − 40` | °C/°F |
| `Q.c` | `01 10` | 16 | `(A*256+B)/100` | g/s |
| `Q.e` | `01 11` | 17 | `A*100/255` (poller ×0.9) | % TPS |
| `T.c/d/e` | `01 00/20/40` | 0/32/64 | supported-PID masks (init only) | — |
| `S.a` | `01 33` | 51 | `A` | kPa (baro) |
| `R.c` | `01 34` | 52 | `((A*256+B)/32768)*14.7` | AFR :1 |
| `Q.a` | `01 43` | 67 | `(A*256+B)*100/255` | % |
| `R.a` | `01 44` | 68 | `((A*256+B)/32768)*14.7` | AFR :1 |
| `U.b` | `01 46` | 70 | `A − 40` | °C/°F |
| `R.b` | `01 06..09` | 666 | `(A−128)*0.78125` | % (fuel trims; id never matches → dead) |

**Poll loop** (type 0 only): `U.c`, then 8 rounds of `Q.d, (Q.e, O.d), Q.c, S.b, (P.a every other round)` → per cycle RPM/MAF/MAP ×8, TPS/SPD/IGN ×4, ECT ×1. Records → message 11502.

**Supported-PID gate:** app's check is buggy for PIDs >0x20 (DEX-verified `j4 <<= 1`); implement the standard rule `mask = 1 << (31 − ((id−1) & 31))` per 32-bit word, and note the divergence.

---

## 5. Value math (gauge conversions)

### 5.1 Core channels (single raw byte)
| code | channel | formula | notes |
|---|---|---|---|
| 101 | Injector duration | `ms = raw × 0.125` | `Z.m`; duty% = `ms / (120000/rpm) × 100` |
| 102 | Ignition timing | `deg = −table[raw] + distr_offset` | `Z.l`; 257-entry table; offset −15..+15; negative = BTDC |
| 103 | IAC/ISC | `% = raw / 2.55` | `Z.k` |
| 104 | RPM | `raw × 25`; raw 3 → 0, raw 75 → 1875 | `Z/q.java:17–19,45–50` tests the *scaled* value against 75 |
| 105 | VAF/MAF/MAP | per metering preset, §5.2 | `Z.x` |
| 106 | Coolant (ECT) | `table[255 − raw]` °C; flag bit1 inverts; °F = C×1.8+32 | `Z.h`; 256-entry NTC table |
| 107 | TPS | curve: (0→0)(17→10)(51→30)(77→40)(104→55)(142→75)(169→90)(195→100)(210→110) % | `Z.u`; analog mode only |
| 108 | Speed | `raw` km/h × cal; mph = ×0.6213712 | `Z.s`; cal default 1.0 |
| 109/110 | O2 feedback (STFT1/2) | curve: (0→+20)(64→+10)(128→0)(192→−10)(255→−20) % | `Z.r`; RICH/LEAN via BS2 bit4/bit5 (polarity caveat, notes 03 §2.9) |
| 111 | BS1 flags | see §5.3 | `Z.b` |
| 112 | BS2 flags | see §5.3 | `Z.c` |
| 113 | ECU id | raw byte | `Z.d` |

### 5.2 Metering presets (`Y.t.f708y`, `Z.x.u()`)
| # | label | formula | unit |
|---|---|---|---|
| 0 | VAF flapping AFM 0-5V | `raw × 5/256` | V |
| 1 | MAP NA 0-166 kPa | `raw × 166/255` | kPa |
| 2 | MAP turbo 0-247 kPa | `raw × 247/255` | kPa |
| 3 | MAF 0-510 g/s | `raw × 2` | g/s |
| 4 | Other 0-5V | `raw × 5/256` | V |
| 5 | 3VZ-FE AFM CFM | curve (26→160 … 198→2.4) `× 8.30495e-4 × 35.3147 × 60` | CFM |
| 6 | ST205 MAP | `raw × 278/255` | kPa |
| 7 | MAF 0-100 g/s | `raw × 2` | g/s |

### 5.3 Status bits (`Z.b` / `Z.c`)
**BS1:** bit0 ASE ON · bit1 warm-up enrichment ON · bit4 engine knocking · bit5 clear = open loop · bit6 acceleration enrichment · bit7 O2 bank-2 feedback ON. **BS2:** bit0 starter ON · bit1 idle switch (IDL) · bit2 clear = A/C ON · bit3 neutral start (NSW) · bit4 O2-1 flag · bit5 O2-2 flag · bit7 TE+E1. Bits 2/3/6 labels invertible via engine flags.

### 5.4 Analog/stat channels (16-bit)
* 201 battery: ADC curve `(0,0)(435,9.27)(529,12.1)(619,12.2)(633,12.4)(645,12.62)(661,12.9)(667,13.05)(674,13.2)(680,13.35)(687,13.5)(735,14.6)(1024,20)` × `1.0246913` → V (hide < 8.5 V).
* 205/207/208/209/210 TS/VF2/AB/VF1/TC: `raw × 5/1024` → V.
* 206 TT: `raw × 0.23255815`.

### 5.5 CEL/DTC description tables
Two tables (verbatim from `Z/f.java` / `Z/g.java`, committed in `tools/analysis/04-…md §2.2`): early codes 1–14 (e.g. 2 = "Air Flow Meter signal", 4 = "Engine Coolant Temperature Sensor signal", 6 = "RPM signal (Crank Angle Pulse)") and two-digit codes 11–85 (e.g. 12 = "Engine speed (RPM) sensor -circuit", 21 = "Heated oxygen sensor (H02S) -front circuit", 25/26 = mixture continuously lean/rich, 78 = "Fuel pump control -circuit", 81–85 = TCM communication). No blink-code timing decode in the app (device-side); no DTC clear; codes are transient. → Our TUI implements these tables in the Diagnostics tab (spec parity + enhancement).

---

## 6. Trip computer & fuel math

**Instantaneous fuel** (cc) — `a0/d.java:27-33`, confirmed arguments:
```
fuel_cc = PW_ms × (injSize_cc_per_min / 60000) × cylinders × events × 0.5 × (RPM / 60) × Δt_s
```
* `PW_ms = raw × 0.125`; `events` = injection events per 2 revs (presets use 1); `0.5 × RPM/60` = events/s; Δt = inter-sample seconds (app's realtime path uses 1.335 s; distance path uses 4806 ms — a 3.6× inconsistency in the app, suspected bug; **our port uses one measured Δt for both**).
* **Display conversions** (`Z/i`): MPG = (km/cc) × (4546.092 UK | 3785.412 US) × 0.6213712; L/100km = (cc/km) × 0.1; km/L = (km/cc) × 1000; L/h = liters/s × 3600. (App has a cc/h bug in the stored-trip LPH path — don't replicate.)
* **Trip lifecycle:** new TRIP row per connection, keyed (MAC, ECU); accumulates distance (`speed × dt`) and fuel each sample; RESET deletes all but newest; strip-chart sample cadence ≈1333 ms; trip view refresh 30 s.

## 7. Data-log format (CSV) — import/export compatibility target

* Extension `.csv`; fields individually double-quoted, delimiter `,`, `\n` lines; file name `<PREFIX><yy-MM-dd-HH-mm>.csv` (prefixes: `OBD1_`, `MAPS_`, `WHOLE_`).
* Sections: human sample section (30 cols) → marker `"raw_data_ahead"` … `"raw_data_ended"` (**20 columns, integers** — what import reads) → wrapper human + `"raw_wrapper_data_ahead"` … `"raw_wrapper_data_ended"` machine section (7 fixed + 12×8 slot columns).
* Raw 20-col column order: `obj id, ECU, INJ, IGN, IAC, RPM, VAF, ECT, TPS, SPD, OX1, OX2, BS1, BS2, "---", timestamp (yyyy-MM-dd HH:mm:ss_SSS), "---", desc, MAC, epoch_s`.
* Import tolerates 19/20-col rows; floats parsed after `,`→`.` replacement; naive `,` split.
* OpenTOYOBD1: same-minute name collisions append `_001`, `_002`, … rather than truncating a previous recording. Commas/quotes/line breaks in free text become semicolons/apostrophes/spaces for the vendor’s simple splitter. See the [CSV guide](docs/PROTOCOL-GUIDE.md#13-csv-log-format-interoperability) for missing values, millisecond timestamps, and the three-second integration limit. Tested against local fixtures, not the Android importer.
* Full detail: `tools/analysis/04-trip-fuel-dtc-config.md` §3.

## 8. Android configuration reference
Android settings in SharedPreferences file `"TOYOBD1"`. Complete enumeration (units, alarm, engine specs incl. the 33-entry preset table, gear detection, display bits, app behaviour): `tools/analysis/04-trip-fuel-dtc-config.md` §4. These are **Android preference names**, not Rust TOML keys. For this TUI use the [README configuration example](README.md#configuration). Highlights: `FuelMode` (0=MPG/1=L100/2=KML/3=LPH), `spdMPH`, `gallon` (UK), `fahrenheit`, `ECT_AUDIO_ALARM` (°C, default 100), engine: `metering_preset`, `cyl_preset` (default 4), `inj_size_preset` (default 155 cc/min), `events_preset` (1), `tps_preset`, `inj_preset`, `flags_preset` (bitmask), `distr_offset` (−15..+15), `SEEDOCORR_PRESET` (1.0), gear: `MT_TRANSMISSION`, `SLIP_ALLOWANCE` (0.02), `MAX_GEAR_COUNT` (5), display `SHOW_*` bits.

## 9. Implemented scope and differences
- The Rust TUI reads the native framed path and the type-1 13-byte stream (`--protocol type1`). Sections 3 and 4 explain other vendor readers for reference; this port has no ELM327 poll loop.
- Trip estimates use elapsed seconds, injector calibration and speed; report L/h in **litres** per hour. They are estimates, not measured fuel use.
- The diagnostics view records received CEL events. It does not initiate actuator tests, alter the reader’s thresholds, or clear ECU faults. O2 polarity, pressure and temperature calibration still need vehicle-specific confirmation.

## 10. Open questions
- [ ] Confirm GETTMP units (raw byte at frame[6]) on hardware.
- [ ] Which SET-command maps to which ack opcode (8-11/13/32/34/35) — capture on hardware.
- [ ] Adapter-side streaming trigger for type-3 devices (stream seems fully async; verify).
- [x] Engine code — resolved: 1KZ-TE (1998 HiAce Super Custom, KZH100G); "1KT-TE" in the brief was a typo.
- [ ] Verify O2 polarity + ignition sign on a real vehicle.

---
*v1.0 — consolidated from tools/analysis/01-04 (all claims carry file:line there). Generated during the reverse-engineering phase; keep in sync with the Rust implementation.*
