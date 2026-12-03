# TOYOBD1 gauge catalog — exact value math (from decompiled classes.dex)

Source: `/opt/data/projects/toyobd1-tui/decompiled/sources` (jadx output of `zfapps.toyobd1` APK, R8-obfuscated).
Every formula below is quoted from the decompiled Java with `File.java:line`. Items are tagged **CONFIRMED**
(code read directly, arithmetic unambiguous) or **INFERRED** (physical meaning/units deduced from context,
resource strings, or downstream usage — flagged so the Rust port can revisit).

Obfuscated→original name notes: `Z.*` = value/data objects, `Y.*` = gauge views, `X.*` = plumbing,
`a0.*` = fuel/gear computations. `Z.d` is the base "data point" record (NOT a gauge); gauge math lives in
its subclasses.

---

## 0. Pipeline overview

```
Bluetooth device ──frames──> X.C0072j / X.C0073k (protocol threads)
        │                        └─ create Z.* value objects (raw byte stored in f740h)
        │
        └─> Z.y wrapper (up to 17 Z.d entries) ──> Y.u dashboard (gauges Y.k, Y.j, ... )
                                                      └─ display value = Z.*.u(tVar) / .j(tVar)
Config: Y.t (tVar) — unit mode, calibrations, per-engine flags (bitmask f706w)
```

* `Z.d.f740h` = raw integer value; `f743k/f745m/f746n/f744l` = float/avg-low/avg-high/sample fields (used by
  curve channels); `f739g` = entry type id; `f733a` = linked "battery" object (`Z.e`) for ratiometric ADC.
* `Z.d.u(Y.t)` = engineering value (float); `Z.d.j(Y.t)` = display string; `Z.d.s(Context,Y.t)` = unit string.
* Display strings formatted via `c0.a.u0(v, false)` → `"%d"` if integral else `"%.1f"` (`c0/a.java:106-115`).

Entry-type ids (from `Z/d.java:276-337` `r()` and `Z/d.java:195-274` `o()`):

| id | internal name (`Z.d.r`) | unit string (`Z.d.o`) |
|----|--------------------------|------------------------|
| 101 | `OBD1 INJECTOR` | MS (`M.V1`) |
| 102 | `OBD1 IGNITION` | BTDC (`M.Q1`) |
| 103 | `OBD1 IAC` | % (`M.O1`) |
| 104 | `OBD1 RPM` | RPM (`M.i2`) |
| 105 | `OBD1 VAF/MAF/MAP` | V/kpa/kpa/gr-sec/CFM by sub-type |
| 106 | `OBD1 COOLANT` | C/F (`M.I1`/`M.K1`) |
| 107 | `OBD1 TPS` | `˚` (`M.m2`) |
| 108 | `OBD1 SPEED` | KMH/MPH (`M.W1`/`M.f2`) |
| 109 | `OBD1 STFT1` | % (`M.g2`) |
| 110 | `OBD1 STFT2` | % (`M.g2`) |
| 111 | `OBD1 BOOLEAN STATE 1` | — |
| 112 | `OBD1 BOOLEAN STATE 2` | — |
| 113 | `OBD1 ECU` | — |
| 119 | `OBD1 EMPTY DATA` | — |
| 201 | `BATTERY` | V (`M.n2`) |
| 202 | `FAN CONTROL` | — |
| 203/204 | `CEL` | — |
| 205 | `(TS)` | — |
| 206 | `(TT)` | — |
| 207 | `(VF2)` | — |
| 208 | `(AB)` | — |
| 209 | `(VF1)` | — |
| 210 | `(TC)` | — |
| 211 | `GPS SPEED` | KMH/MPH |
| 212 | `FUEL CONSUMPTION` | MPG/L100/KML/LPH (`M.e2/Y1/X1/Z1`) |
| 213 | `M/T GEAR` | — |

Unit strings resolved from `resources/res/values/strings.xml`: `MS`, `%`, `RPM`, `BTDC`/`ATDC`,
`V`, `kpa`, `gr/sec`, `CFM`, `C`/`F`, `KMH`/`MPH`, `MPG`/`L/100`/`KM/L`/`LPH` (see §4).

---

## 1. Device generations & protocols

Device type decided by Bluetooth MAC against server lists (`X/B.java:36-44` → `B.b()`; licence rows seeded in
`X/C0068f.java:168-195` from `f422f`/`f423g`/`f424h` MAC arrays, inserted into `OBD1LICENSE`):

```java
public static int b(Context context, String str) {          // X/B.java:36
    if (g(str, context).booleanValue()) return 3;           // type 3
    if (f(str, context).booleanValue()) return 4;           // type 4
    return e(str, context).booleanValue() ? 1 : 0;          // type 1, else 0
}
```

Thread selection (`X/C0064b.java:441-472`):

| device type | thread | protocol |
|---|---|---|
| 1 | `X.C0072j` | fixed 13-byte frames (OBD1 "v1" device) |
| 3 | `X.C0073k` | `ConnectedTOYOCOM_v0_Thread` command protocol (OBD1READ v2) |
| 4 | `X.C0074l` | `ConnectedTOYOSRSThread` (SRS variant of command protocol) |
| 0 | `X.C0070h` | ELM327 OBD2 (not OBD1; different gauge path) |

### 1a. TOYOCOM v0 frame format (type 3/4) — CONFIRMED

`X/AbstractC0071i.java:24-79` (inner class `a.run()`): reads 2 equal sync bytes, length `d(b2)`, then
`len-2` payload bytes into `int[] f438q` (`f438q[0]`=length, `[1]`=?, `[2]`=command id, `[3..]`=data);
CRC verified by `X.C0077o`. Frame dispatch in `X/C0073k.java:21-439` (`a()`).

Command→gauge mapping (`X/C0073k.java` cases, raw value = `f438q[3]` single byte unless noted):

| cmd | log name | target class | setter | entry id |
|-----|----------|--------------|--------|----------|
| 65 | `ECU_DATA` | `Z.d` (id 113) + `m()` extra words | `m(yVar,date)` | 113 + 201..210 |
| 66 | `INJ_DATA` | `Z.m` | `.B(f438q[3])` | 101 |
| 67 | `IGN_DATA` | `Z.l` | `.B(...)` | 102 |
| 68 | `IAC_DATA` | `Z.k` | `.B(...)` | 103 |
| 69 | `RPM_DATA` | `Z.q` | `.B(...)` | 104 |
| 70 | `VAF_DATA` | `Z.x` | `.B(...)` | 105 |
| 71 | `ECT_DATA` | `Z.h` | `.B(...)` | 106 |
| 72 | `TPS_DATA` | `Z.u` | `.B(...)` | 107 |
| 73 | `SPEED_DATA` | `Z.s` | `.B(...)` | 108 |
| 74 | `OX1_DATA` | `Z.r` | `.B(...)` | 109 |
| 75 | `OX2_DATA` | `Z.r` | `.B(...)` | 110 |
| 76 | `BS1_DATA` | `Z.b` | `.Q(...)` | 111 |
| 77 | `BS2_DATA` | `Z.c` | `.U(...)` | 112 |
| 83 | `EMPTY_DATA` | `Z.y` + `m()` | `m(yVar,date)` | 201..210 |
| 6/7 | `CEL_ASYNC` | `Z.g` (raw<100) or `Z.f` (raw−100) | `.f740h=` | 204 / 203 |

### 1b. Extra 16-bit words (`X/C0073k.m()`, `X/C0073k.java:446-570`) — CONFIRMED

Big-endian words `(q[i]<<8)+q[i+1]`; sentinel `65535` = not present:

| bytes | class | entry id | gauge |
|-------|-------|----------|-------|
| q[4],q[5] | `Z.e` | 201 | battery |
| q[6],q[7] | `Z.w` | 205 | TS |
| q[8],q[9] | `Z.t` | 206 | TT |
| q[10],q[11] | `Z.w` | 207 | VF2 |
| q[12],q[13] | `Z.w` | 208 | AB |
| q[14],q[15] | — | — | fan status `f816u` (0 off / 1 activated / 2 malfunction) |
| q[16],q[17] | `Z.w` | 209 | VF1 |
| q[18],q[19] | `Z.w` | 210 | TC |

Three "curve channel" triplets at offsets 21/28/35 (`X/C0073k.n()`, `X/C0073k.java:572-613`):
`[type][low_hi][low_lo][count][high_hi][high_lo]`, type 0→entry 205 (TS), 1→210 (TC), 2→207 (VF2).
Math:

```java
int i5 = (iArr[i3 + 1] << 8) + iArr[i3 + 2];      // low  (16-bit)
int i6 = (iArr2[i3 + 4] << 8) + iArr2[i3 + 5];    // high (16-bit)
float f2 = i6 / 10.0f;                            // high/10
float f3 = i5;        float f4 = f3 / 10.0f;      // low/10
float f5 = iArr2[i3 + 3];                         // sample count
dVar.f745m = f2 / f5;              // avg_low  = (high/10)/count
dVar.f746n = (f4 - f2) / f5;       // avg_high = (low/10 - high/10)/count
dVar2.f743k = (f5 / f4) * 1000.0f; // frequency Hz = count*1000/(low/10)
dVar2.f744l = (int) f4;            // sample = (int)(low/10)
dVar2.B(i6);                       // raw = high
```

### 1c. 13-byte frame protocol (type 1, `X/C0072j.java:35-59`) — CONFIRMED

Byte index → setter (no sync/CRC, first byte = address; if address==82, RPM = `(b1*200+b2)/25`):

| byte | target |
|------|--------|
| 0 | address (ECU id) |
| 1 | `Z.o` (injector, id 101) |
| 2 | `Z.l` (ignition, 102) |
| 3 | `Z.k` (IAC, 103) |
| 4 (or 1+2 if addr 82) | `Z.p` (RPM, 104) |
| 5 | `Z.x` (VAF, 105) |
| 6 | `Z.h` (ECT, 106) |
| 7 | `Z.u` (TPS, 107) |
| 8 | `Z.s` (SPD, 108) |
| 9 | `Z.r` (OX1, 109) |
| 10 | `Z.r` (OX2, 110) |
| 11 | `Z.b` (BS1, 111) |
| 12 | `Z.c` (BS2, 112) |

---

## 2. Core OBD1 ECU gauges — raw byte → displayed value

### 2.1 INJ — injector opening duration (`Z.m`, entry 101, TDV_INJ)
* Source: cmd 66 byte, or 13-byte protocol `Z.o` byte 1.
* Math (CONFIRMED) — `Z/m.java:17-44`:

```java
public void B(int i2) { this.f740h = i2 * 125; }          // raw byte × 125 µs
public void E(float f2, Y.t tVar) { this.f740h = (int) (f2 * 1000.0f); }  // replay from ms
public float u(Y.t tVar) { return this.f740h / 1000.0f; } // displayed ms = raw × 0.125
public String j(Y.t tVar) { return String.format("%.1f", u(tVar)); }
```

* Unit: `MS` (`M.V1`), display `%.1f`. Range 0–31.9 ms for raw 0–255.
* 13-byte variant `Z.o` (`Z/o.java:28-54`): `u() = f740h / 8.0f` (= raw × 0.125 ms, same quantity);
  `H(i2)` back-conversion `f740h = (int)((i2/1000)*8.0f)` (note: integer division, `Z/o.java:32-34`).
* Duty-cycle variant: `a0.b.u()` (`a0/b.java:43-52`) — shown when inj preset = "Injector duty cycle %"
  (`Y/u.java:814-824`):

```java
if (this.f820t.u(tVar) == 0.0f) return 0.0f;              // rpm
float fU = (this.f821u.u(tVar) / ((1.0f / (this.f820t.u(tVar) / 60.0f)) * 2000.0f)) * 100.0f;
```

  i.e. `duty% = inj_ms / (120000/rpm) × 100`; unit `%` (`M.T1`). [INFERRED physical reading of formula]

### 2.2 IGN — ignition timing (`Z.l`, entry 102, TDV_IGN)
* Source: cmd 67 byte.
* Math (CONFIRMED) — `Z/l.java:20-63`:

```java
public void B(int i2) { this.f740h = i2; if (i2 > 255) this.f740h = 255; if (this.f740h < 0) this.f740h = 0; }
public float u(Y.t tVar) { return (f767t[this.f740h] * (-1.0f)) + tVar.f680B; }
```

* `f767t` = **257-entry** lookup table (`Z/l.java:11`), index 0 = −30.0, index 255 = 89.4, index 256 = −30.0
  (sentinel; array monotonic +0.4…0.5/step). **Displayed = −table[raw] + distr_offset** (`f680B`, user setting
  −15…+15, default 0 — §4).
  Examples (computed from table): raw 0 → +30.0; raw 50 → +6.5; raw 128 → −29.7; raw 254 → −88.9.
* Unit: `˚` (`M.S1`) on gauge; CSV export labels the value `BTDC` if negative else `ATDC`
  (`X/D.java:344-348`, resources `main_ign_btdc`/`main_ign_atdc`). Display `"+"` prefix if > 0 (`Z/l.java:46-49`).
* Replay setter `F(float)` scans table descending (`Z/l.java:35-43`).

### 2.3 IAC — ISC/IAC valve position (`Z.k`, entry 103, TDV_IAC)
* Math (CONFIRMED) — `Z/k.java:17-44`: `B(i2): f740h = i2;  u() = f740h / 2.55f` → 0–100 % for 0–255. Unit `%` (`M.O1`), display `%d`.

### 2.4 RPM (`Z.q`, entry 104, TDV_RPM)
* Math (CONFIRMED) — `Z/q.java:16-51`:

```java
public void B(int i2) { this.f740h = i2 * 25; }
public float u(Y.t tVar) { int i2 = this.f740h; if (i2 == 75) return 0.0f; return i2; }
```

* raw × 25, with sentinel **75 → 0** (engine-stopped quirk). Display `%d`. Unit `RPM`.
* 13-byte variant `Z.p` (`Z/p.java:16-54`): `B(i2): f740h = i2;  u() = (i2*25 == 75) ? 0 : i2*25`.

### 2.5 VAF/MAF/MAP (`Z.x`, entry 105, TDV_VAF)
* Source: cmd 70 byte; meaning depends on engine preset "metering" spinner (`tVar.f708y`, 0–7).
* Math (CONFIRMED) — `Z/x.java:168-201` (`u()`; static `F()` identical at `Z/x.java:38-64`):

| f708y | preset label (resource) | formula | unit |
|---|---|---|---|
| 0 | `VAF (flapping AFM) 0-5v` | `raw × 0.01953125` | V |
| 1 | `MAP (NA Map sensor 0-166kpa)` | `raw × 0.6509804` (=166/255) | kpa |
| 2 | `MAP (Turbo Map sensor 0-247kpa)` | `raw × 0.96862745` (=247/255) | kpa |
| 3 | `MAF 0-510gr/sec max` | `raw × 2.0` | gr/sec |
| 4 | `Other system 0-5v` | `raw × 0.01953125` | V |
| 5 | `3VZ-FE AFM CFM` | `d.t(f802t, raw) × 8.30495E-4 × 35.3147 × 60` | CFM |
| 6 | `ST205 MAP sensor` | `raw × 1.0901961` (=278/255) | kpa |
| 7 | `MAF 0-100 g/s` | `raw × 2.0` | gr/sec |

* Case 5 uses curve table `f802t` (`Z/x.java:11`): `(26,160) (28,155) (30,100) (32,88) (36,73) (37,67) (43,57) (48,40) (51,37.7) (57,30.5) (61,27.5) (63,25.2) (65,23) (75,18) (78,16.9) (84,14.2) (87,12.9) (96,11.2) (99,10.5) (103,9.4) (114,7.8) (125,6.4) (198,2.4)` — piecewise-linear x→y (`Z.d.t`), then `× 8.30495E-4 × 35.3147 × 60` (≈ ×1.75968 CFM).
* Graph ranges (`q()`): 0–5 (type 0), 0–167, 0–248, 0–511, 0–300, 0–300, 0–100.
* Back-conversions from float: `H()` for gr/sec (`f2/2`), `I()` for ST205 (`f2/1.0901961`) (`Z/x.java:79-87`).

### 2.6 ECT — engine coolant temperature (`Z.h`, entry 106, TDV_ECT)
* Math (CONFIRMED) — `Z/h.java:27-136`. `f759v` = **256-entry table** (`Z/h.java:18`), index 0 = 240.0 °C down to index 255 = −70.0 °C (monotonic descending; 0.0 at index 169).
* Default direction **reversed**; engine-flag bit `Y.f353n` (=1) flips direction (`Z/h.java:126-136`):

```java
int i2 = tVar.f706w;  int i3 = Y.f353n;  boolean z2 = (i2 & i3) == i3;   // flag set?
if (tVar.f705v != 0) {                       // Fahrenheit mode
    float[] fArr = f759v;
    return !z2 ? c0.a.q0(fArr[255 - this.f740h]) : c0.a.q0(fArr[this.f740h]);
}
float[] fArr2 = f759v;
return !z2 ? fArr2[255 - this.f740h] : fArr2[this.f740h];
```

* `c0.a.q0(f) = f*1.8 + 32` (`c0/a.java:75-77`). Display `%.0f` (`Z/h.java:91-93`); unit `C` or `F`.
* Alternate accessors `G()`/`E()` (`Z/h.java:38-48`) always use `f759v[255-f740h]` (ignore the direction flag);
  no live call sites found in app code (dead path — noted for parity only).
* Examples (default direction): raw 0 → −70 °C; raw 128 → 16.0 °C; raw 255 → 240 °C.
* Back-conversion `H(f2, tVar)` scans the table (`Z/h.java:50-88`).

### 2.7 TPS — throttle position (`Z.u`, entry 107, TDV_TPS)
* Math (CONFIRMED) — `Z/u.java:20-59`:

```java
public float u(Y.t tVar) { if (tVar.f703t == 0) return d.t(f794t, this.f740h); return 0.0f; }
```

* Curve `f794t` (`Z/u.java:11`): `(0,0) (17,10) (51,30) (77,40) (104,55) (142,75) (169,90) (195,100) (210,110)` — piecewise-linear, clamped at both ends (`Z.d.t`, `Z/d.java:340-370`).
* `tVar.f703t` = TPS preset: 0 = `Analog signal (0-vc)` (curve applies), 1 = `Digital switches` → gauge shows `---` (`Y/u.java:1006-1012`).
* Unit `˚`; display `%.1f`. Inverse `F()` via `d.n(f794t, f2)` (`Z/d.java:165-190`).

### 2.8 SPD — vehicle speed (`Z.s`, entry 108, TDV_SPD)
* Math (CONFIRMED) — `Z/s.java:74-77`:

```java
public float u(Y.t tVar) { return (tVar.f704u != 0 ? this.f740h * 0.6213712f : this.f740h) * tVar.f702s; }
```

* `f704u` = 1 when MPH mode; `f702s` = speed calibration multiplier (user "SEEDOCORR_PRESET", default 1.0).
* Distance integration: `F(tVar, ms) = u(tVar) × ms/3600000` (km) — `Z/s.java:26-28`; `G(tVar, ms) = f740h × f702s × ms/3600000` (raw-based, ignores MPH) — `Z/s.java:30-32`.
* Back-conversion from MPH/kmh value `H()` (`Z/s.java:34-37`). Display `%.0f`; unit KMH/MPH.

### 2.9 OX1/OX2 — O2 feedback / "STFT" (`Z.r`, entries 109/110, TDV_OX1/OX2)
* Math (CONFIRMED) — `Z/r.java:24-59`. Curve `f786t`: `(0,+20) (64,+10) (128,0) (192,−10) (255,−20)` (piecewise-linear interp) → displayed ±20.0 %.
* Display `"+"` prefix when > 0; unit `%` (`M.g2`). Graph range −25…+25.
* Lean/Rich flags (BS2 bits, §2.10): sensor 1 from BS2 bit4, sensor 2 from BS2 bit5.
  `Z.c.F(i2)` (`Z/c.java:42-44`, `Z/c.java:116-122`): `G(T(i2))`, `T(0)`→bit16, `T(1)`→bit32,
  `G(b) = !b ? "RICH" : "LEAN"` ⇒ **bit set = RICH, bit clear = LEAN** for both sensors.
  ⚠ Dashboard path (`Y/u.java:1059-1111` + `Y/p.java:181`) derives the same flag from `cVar.L()`/`cVar.M()`
  with the *opposite* polarity for sensor 1 (bit16 clear ⇒ "RICH") and `f604w&2` drives the RICH/LEAN text.
  The two paths contradict each other in the decompiled code — reproduce one path and verify against the APK
  on-device. (Also note `X/D.f()` CSV export calls `F(0)` for *both* sensors — `X/D.java:420-424` — and
  `Z/c.R()` also calls `F(0)` twice, `Z/c.java:91`; flagged as likely original bug or jadx artifact.)
* Background mixing uses `Z.a` samples: `Z.a.j() = c.G(f740h != 0)` (1→"LEAN", 0→"RICH"), `u()=f740h` (`Z/a.java:27-45`).

### 2.10 BS1 / BS2 — ECU status bits (`Z.b`/`Z.c`, entries 111/112, TDV_MISC panel)
Raw byte bit decoding (CONFIRMED, `Z/b.java`, `Z/c.java`). Labels resolved from resources:

**BS1** (`Z/b.java:30-79`):

| bit | test | label |
|-----|------|-------|
| 0 (1) | `(raw&1)==1` | `After start Enrichment ON` (ASE) |
| 1 (2) | `(raw&2)==2` | `Warm up Enrichment ON` (WU) |
| 2 (4) | `(raw&4)==4` | `BIT2 ON` (flag-invertable, `Y.f354o`) |
| 3 (8) | `(raw&8)==8` | `BIT3 ON` (flag-invertable, `Y.f355p`) |
| 4 (16) | `(raw&16)==16` | `Engine Knocking NOW` (KNK) |
| 5 (32) | `(raw&32)!=32` | `M()`: bit clear = **Open Loop mode**; export also tags `Ox sensors BANK 1 feedback ON` (`X/D.java:339`, `X/D.java:447`, `Y.f356q` flag controls inversion) |
| 6 (64) | `(raw&64)==64` | `Acceleration Enrichment ON` (AE) |
| 7 (128) | `(raw&128)==128` | `Ox sensors BANK 2 feedback ON` (`J()`; inverse test `L()` = `!=128` used by export) |

**BS2** (`Z/c.java:46-122`):

| bit | test | label |
|-----|------|-------|
| 0 (1) | `(raw&1)==1` | `Starter ON` (STA) |
| 1 (2) | `(raw&2)==2` | `Idle switch ON` (IDL) |
| 2 (4) | `(raw&4)!=4` | `Air conditioner ON` (AC; `Y.f357r` flag inverts) |
| 3 (8) | `(raw&8)==8` | `Neutral start switch ON` (NSW; `Y.f358s` flag inverts) |
| 4 (16) | `(raw&16)==16` | O2 sensor 1 flag (`T(0)`; see §2.9) |
| 5 (32) | `(raw&32)==32` | O2 sensor 2 flag (`T(1)`) |
| 6 (64) | `(raw&64)==64` | `BIT6 ON` (`Y.f359t` flag inverts) |
| 7 (128) | `(raw&128)==128` | `TE+E1 ON` |

Extra export label: BS1 bit5 (`M()` true, i.e. `(raw&32)!=32`) ⇒ `Open Loop mode` (`X/D.java:339`, string
`main_bs_ol`); the SQL replay filters use `BS1&32 = 0` for "OPEN LOOP VALUES ONLY" (`X/C0068f.java:2013-2020`).
"Fuel pump" appears only as CEL code 78 (`Fuel pump control -circuit`), not as a live bit (§2.12).

### 2.11 BAT — battery voltage (`Z.e`, entry 201, TDV_BATT)
* Math (CONFIRMED) — `Z/e.java:20-134`. Calibration constant `f753t = 1.0246913f`; table `f751u` points
  (x = battery ADC raw, y = `f753t × value`):

```
(0, 0.0) (435, 9.27) (529, 12.1) (619, 12.2) (633, 12.4) (645, 12.62) (661, 12.9) (667, 13.05)
(674, 13.2) (680, 13.35) (687, 13.5) (735, 14.6) (1024, 20.0)      // y values all × f753t
```

  (points quoted in insertion order from `Z/e.java:28-79`; x values ascending.)
  `u(tVar) = E(f740h)` — piecewise-linear interpolation over that table (`Z/e.java:83-109`).
  Display `%.2f`, unit `V`. Gauge hides value below 8.5 V (`Y/u.java:1193-1203`: `< 8.5f` → `---`).
* The same `Z.e` object doubles as the **ADC reference** for ratiometric curves (§3.2) and is used as a
  synthetic reference object in the fan-controller UI (`DeviceFeature_FanControler.java:972`).

### 2.12 CEL — fault codes (`Z.f`/`Z.g`, entries 203/204, TDV_CEL)
* Source: async commands 6/7; `raw<100` → `Z.g` (2-digit codes), `raw>=100` → `Z.f` (early codes, `f740h = raw−100`), threshold `Z.f.f754t = 100` (`Z/f.java:11`, `X/C0073k.java:78-104`).
* `Z.f` (early 1–14) → strings `cel_early_err_1..14`; `Z.g` (2-digit) → `cel_err_NN` (`Z/f.java:30-79`, `Z/g.java:27-139`). Full tables:

| early code | meaning |
|---|---|
| 1 | Normal Condition |
| 2 | Air Flow Meter signal |
| 3 | Ignition signal |
| 4 | Engine Coolant Temperature Sensor signal |
| 5 | Oxygen Sensor |
| 6 | RPM signal (Crank Angle Pulse) |
| 7 | Throttle Position Sensor signal |
| 8 | Intake Air Temperature Sensor signal |
| 9 | Vehicle Speed Sensor signal |
| 10 | Starter signal - circuit |
| 11 | Switch signal - A/C switch ON during diagnosis |
| 12 | Knock sensor (KS) -circuit |
| 13 | Knock control – malfunction |
| 14 | Turbocharger (TC) pressure |

| code | meaning |
|---|---|
| 11 | Engine control module (ECM) power supply |
| 12 | Engine speed (RPM) sensor -circuit |
| 13 | Engine speed (RPM) sensor -above 1000 rpm |
| 14 | Ignition reference signal -no signal |
| 16 | Transmission control signal |
| 21 | Heated oxygen sensor (H02S) -front circuit |
| 22 | Engine coolant temperature (ECT) sensor circuit |
| 23/24 | Intake air temperature (IAT) sensor-circuit (both map to same string) |
| 25 | Mixture control -continuously lean |
| 26 | Mixture control -continuously rich |
| 27 | Heated oxygen sensor (H02S) -rear circuit |
| 28 | No. 2 Oxygen Sensor signal. |
| 31 | MAP or VAF sensor-circuit |
| 32 | Airflow meter |
| 34 | Turbocharger (TC) wastegate pressure sensor high pressure |
| 35 | Turbocharger (TC) Open or short on (PIM) line |
| 41 | Throttle position (TP) sensor-circuit |
| 42 | Vehicle speed sensor (VSS) -circuit |
| 43 | Starter signal (STA) - circuit |
| 51 | Switch condition signal |
| 52 | Knock sensor (KS)- front circuit open or short |
| 53 | Knock control - ECU malfunction |
| 54 | Inter-cooler ECM signal. |
| 55 | Knock sensor (KS) -rear circuit |
| 71 | Exhaust gas recirculation (EGR) system - malfunction |
| 72 | Open circuit in fuel cut solenoid signal |
| 78 | Fuel pump control -circuit |
| 81–85 | TCM Communication |

### 2.13 Analog channels TS/TT/VF2/AB/VF1/TC (+TS2/TC2/VF22)
* `Z.w` (entries 205/207/208/209/210) — CONFIRMED `Z/w.java:13-38`:

```java
float f800t = 0.0048828125f;          // 5/1024 V per LSB
public float u(Y.t tVar) { return this.f740h * this.f800t; }
```

  Display `%.2f`; graph range 0–5 V. [INFERRED: 10-bit ADC with 5 V ref]
* `Z.t` (entry 206 "TT") — CONFIRMED `Z/t.java:13-42`: `f793t = 0.23255815f` (≈ 1/4.3); `u() = f740h * f793t`; display `%.2f`; graph range 0–21.5. [INFERRED: 12-bit temp-domain value ÷4.3]
* These raw values are also inputs to the **user-curve** system (§3) when a TDV measure is bound (VF1 etc.).

### 2.14 GPS speed (`Z.j`, 211) / Gear (`Z.v`+`a0.c`, 213) / Fuel consumption (`Z.i`, 212)
* GPS: `u() = mph ? f743k*0.6213712 : f743k` (`Z/j.java:57-60`) — value pushed in from Android location.
* Gear (`TDV_TRDATA`, bit 65536): ratio `a0.c.c(i2,i3) = (speed_kmh/60*1000)/rpm` (`a0/c.java:166-171`),
  matched against learned gear ratios within slop `f823B` (default 0.02, `a0/c.java:161-164`),
  `Z.v.f740h` = gear index (−1 unknown), `Z.v.f798t = |ratio − lastRatio|` (`a0/c.java:112-159`).
  Display: `"N :" + %.2f delta`; unknown → `"? : ---"` (`Y/u.java:1173-1186`).
* Fuel consumption `Z.i` (`Z/i.java:26-98`), mode `tVar.f709z`:
  * 0 (MPG): `f746n × (gallon?4546.092:3785.412) × 0.6213712`
  * 1 (L/100): `f743k × 100 × 0.001`
  * 2 (KM/L): `f746n × 1000`
  * 3 (LPH): `f745m`
* Live fuel flow (`a0.f.b()`, `a0/f.java:28-44`): `f862d = e(rpm, inj_ms, inj_size, cyl, events, 1.335f)` where
  `e = d(f3,f4,f5,f6) × (f2/60) × f7`, `d = f2×(f3/60000)×f4×f5×0.5` ⇒
  `fuel = inj_ms × (inj_size/60000) × cyl × events × 0.5 × (rpm/60) × 1.335` [INFERRED: cc/min].
  Then `f746n = distance/fuel` (over 4806 ms window), `f743k = fuel/distance` (`a0/f.java:47-65`).
* Trip accumulation: `TRIP_DISTANCE += Z.s.G(tVar, dt_ms)`, `TRIP_FUEL += fuel` (`X/C0068f.a0()`, `X/C0068f.java:1830-1860`).

---

## 3. User-curve system (device analog measures, TDV channels)

### 3.1 Seeded gauge DB (`X/C0068f.T()`, `X/C0068f.java:891-1785`) — CONFIRMED points

Each measure = name + curves (unit, x→y points). Used for external signals wired to the TOYOBD1 device:

| # | identifier | desc | unit | curve points (x→y) | flags |
|---|---|---|---|---|---|
| 1 | `Toyota SPD sensor` | Speed | KMH | (0→0),(210→300); graphs 0/140/180/220/280; also MPH variant (210→187.5), graphs 80/120/180 | FIELD=1 (freq) |
| 2 | `Nippon Denso dashboard coolant thermistor` | Water temp | °C | (666→160),(1833→80),(2281→25) | BATTVREF=true, DCOLOR −318778 |
|   |  |  | °F | (666→320),(1833→176),(2281→77) | |
| 3 | `Oxygen sensor (Narrow band)` | V | O2 | (0→0),(102→0.635),(204→1.0) | boolean switchpoint 102: RICH/LEAN |
| 4 | `ADC raw value` | ADC | ADC | (0→0),(4404→4404) | hide unit from graph |
| 5 | `ADC batt relative` | ADC | ADC | (0→0),(4404→4404) | BATTVREF=true |
| 6 | `Frequency raw values` | FREQ | HZ / MS low / % low / MS high / % high | (0→0),(1000→1000) each; % 0→0..100→100 | FIELD 1/2/4/3/5 |
| 7 | `Toyota IGF single coil(RPM)` | IGF | RPM | (0→0),(515→9000); alt (0→0),(668→13300); MS (0→0),(10→10) | DCOLOR −16718080 |
| 8 | `Injector opening duration` | INJ | MS | (0→0),(64→64); RPM4 (160→9600); RPM6 (111→13300); RPM8 (111→9975) | FIELD=2 |
| 9 | `Toyota obd1 fuel trim` | fuel trim | % | (10→−20),(255→−10),(512→0),(767→10),(1014→20) | |
| 10 | `Toyota EFI thermistor` | temp | °C | (31→161),(66→103),(110→79),(199→56),(437→23),(488→17),(509→15),(562→10),(623→4),(674→−1),(712→−6),(762→−12) | BATTVREF, DCOLOR −318778 |
|   |  |  | °F | same x, y=321,217,174,132,73,62,59,50,39,30,21,10.4 | |
| 11 | `0-5V` | 0-5V | V | (1→0),(945→5.0) | |
| 12 | `Analog TPS` | TPS | % | (85→0),(600→100) | |
| 13 | `Wideband_O2_Spartan 2` | (blank) | A/Fr | (0→10),(945→20) | |
|   |  |  | Λ | (0→0.68),(945→1.36) | |
| 14 | `ACIS & TVIS solenoid` | T-VIS | T-VIS | (0→1),(1023→0) | switchpoint 768, ON/OFF |
| 15 | `General purpose Solenoid` | OFF/ON | Solenoid | (0→1),(1023→0) | switchpoint 768, ON/OFF |
| 16 | `Oil pressure ( 0-5v \| 0-100psi )` | OIL | PSI | (103→0),(1023→100) | DCOLOR −327680 |
| 17 | `Fuel pressure ( 0-5v \| 0-100psi )` | FUEL | PSI | (103→0),(1023→100) | DCOLOR −16386053 |

*(Measure #17 = the "FUEL" gauge from the task. There is no fuel-pressure value on the OBD1 bus — it is a
0–5 V external sensor input; `Fuel pressure ( 0-5v | 0-100psi )` curve converts ADC 103→1023 to 0→100 PSI.)*

### 3.2 Curve math (`X/C0078p.java`) — CONFIRMED

* `c(x)`: piecewise-linear x→y over `f481n` points, clamped (`X/C0078p.java:66-92`).
* `f(y)`: inverse y→x, handles ascending/descending (`X/C0078p.java:173-236`).
* `g(Z.e batt, x, battvref)`: **ratiometric** interpolation (`X/C0078p.java:238-269`):

```java
float f3 = eVar.f740h / 1024.0f;          // battery ADC as reference scale
// interpolate with all curve x values multiplied by f3
```

  (When `battvref==false` or batt==null → plain `c(x)`.)
* Display field selection `Z.d.m(i2)` (`Z/d.java:434-462`): 1→`f743k`, 2→`f745m`, 3→`f746n`,
  4→`f745m/(f745m+f746n)*100`, 5→`f746n/(sum)*100`, 6→`f741i`, else→`f740h` (raw).
* Display conversion for logged Z.y entries: `c0078p.g(dVar.f733a, dVar.m(selectedCurve.field), battvref)`
  (`X/D.java:152-165`). Selected curve index = `C.f112i.f628c` (user selection, `Y/l.java`).
* TDV code ↔ file path prefs (`Y/t.java:126-141`): `TDV_TS`=`TS_FILE_PATH`, `TDV_VF2`=`VF2_FILE_PATH`,
  `TDV_TT`=`TT_FILE_PATH`, `TDV_AB`=`AB_FILE_PATH`, `TDV_VF1`=`VF1_FILE_PATH`, `TDV_TC`=`TC_FILE_PATH`,
  `TDV_TC2`=`TC2_FILE_PATH`, `TDV_TS2`=`TS2_FILE_PATH`, `TDV_VF22`=`VF22_FILE_PATH`; lookup by file or DB
  identifier in `X/C.e()`/`X/C.f()` (`X/C.java:36-84`).

---

## 4. Configuration, flags and calibrations (`Y.t`, `Y/u.java`, `EngineSpecConfig`)

* `Y.t` fields (`Y/t.java:203-249`): `f702s` speed cal (default 1.0), `f703t` TPS mode (0 analog / 1 switches),
  `f704u` MPH (0 kmh / 1 mph), `f705v` °F, `f706w` **engine flags bitmask**, `f708y` metering preset (0–7),
  `f709z` fuel mode (0 MPG / 1 L/100 / 2 KM/L / 3 LPH), `f679A` injector display mode (0 ms / 1 duty %),
  `f680B` distributor offset (−15…+15, added in IGN formula).
* Flags bitmask bits (`X/Y.java:14-32`, `X/C0068f.java` UI wiring):
  * `f353n=1` → ECT table direction invert (§2.6)
  * `f354o=4` → invert BS1 bit2 label; `f355p=8` → invert BS1 bit3 label
  * `f356q=128` → BS1 bit5 / O2 bank-1 flag handling
  * `f357r=1024` → invert AC (BS2 bit2); `f358s=2048` → invert NSW (BS2 bit3)
  * `f359t=16384` → invert BS2 bit6 label
* Engine presets (`EngineSpecConfig.onCreate`, `EngineSpecConfig.java:212`): 35 entries
  `Y(engineCode, name, metering, cyl, inj_size, events, ?, tps, inj, flags)`; names include
  `4E-FE (EE101)`, `5E-FHE`, `5A-FE`, `4A-FE (AE101)`, `7A-FE (AE102)`, `4A-GE Silvertop/Blacktop`,
  `3S-GE REV2/REV3`, `5S-FE ST184/ST204`, `3S-FE RAV4`, `2TZ-FE (MAP/AFM)`, `3S-GTE REV2/REV3`,
  `4E-FTE`, `1JZ-GTE`, `2JZ-GTE`, `22R-E`, `2VZ-FE`, `3VZ-E`, `3VZ-FE`, `7M-GE`, `1JZ-GTE VVTi`,
  `2JZ-GE USDM`, `2JZ-GTE USDM`, `1UZ-FE`, `1FZ-FE`, `3RZ-FE Hilux Surf`, `2C-E`, `1KZ-TE 95-9X Landcruiser`.
  Metering preset index (0–7) maps to §2.5 table; inj preset (0/1) to §2.1 (ms vs duty %); tps preset to §2.7.
  (No HiAce-specific preset — 1998 HiAce (2RZ-E/1KZ-TE) must be configured manually or via closest preset.)
* Unit/formatting: `c0.a.q0(C→F) = C*1.8+32`; `c0.a.r0(F→C) = F*0.555556−17.77778`; `u0()` `%d`/`%.1f`.

---

## 5. Gauge TDV bit assignments (`Y/u.java:186-465`) — CONFIRMED

| TDV code | bit (long) | label/unit | value source |
|---|---|---|---|
| TDV_INJ | 1 | INJ MS | Z.m / a0.b |
| TDV_IGN | 2 | IGN ˚ | Z.l |
| TDV_IAC | 4 | IAC % | Z.k |
| TDV_RPM | 8 | RPM | Z.q |
| TDV_VAF | 16 | V/kpa/gr-sec/CFM | Z.x |
| TDV_ECT | 32 | C/F | Z.h |
| TDV_TPS | 64 | ˚ | Z.u |
| TDV_SPD | 128 | KMH/MPH | Z.s |
| TDV_MPG | 1024 | MPG | a0.b/d fuel |
| TDV_MISC | 2048 | status bits | Z.b/Z.c |
| TDV_OX1 (SFT) | 4096 | % + RICH/LEAN | Z.r + Z.c |
| TDV_OX2 (SFT2) | 8192 | % + RICH/LEAN | Z.r + Z.c |
| TDV_GVIEW | 16384 | graph | — |
| TDV_TRIP | 32768 | trip comp. | Y/r + a0.d (distance/fuel accumulators) |
| TDV_TRDATA | 65536 | M/T gear | Z.v + a0.c |
| TDV_GPS_SPD | 131072 | GPS KMH/MPH | Z.j |
| TDV_BATT | 262144 | BAT V | Z.e |
| TDV_CEL | 524288 | fault codes | Z.f/Z.g |
| TDV_TS | 1048576 | (TS) | Z.w + curve |
| TDV_VF2 | 2097152 | (VF2) | Z.w + curve |
| TDV_TT | 4194304 | (TT) | Z.t + curve |
| TDV_AB | 8388608 | (AB) | Z.w + curve |
| TDV_VF1 | 16777216 | (VF1) | Z.w + curve |
| TDV_TC | 33554432 | (TC) | Z.w + curve |
| TDV_TC2 | 67108864 | (TC-2) | Z.w + curve |
| TDV_VF22 | 134217728 | (VF2-2) | Z.w + curve |
| TDV_TS2 | 268435456 | (TS-2) | Z.w + curve |
| TDV_MAPEXTR | 2147483648 | MAP graph (RPM vs VAF scatter) | Z.q+Z.x |
| TDV_IGNITION_LOCK | 18014398509481984 | button LOCK | — |
| TDV_FAN_CONTROL | 9007199254740992 | button | — |
| TDV_BRAIN_BUTTON | 1 | button | — |

---

## 6. Notes / open items

1. **O2 polarity discrepancy** (§2.9): string path (`Z.c.F`) vs dashboard path (`Y/u`+`Y/p`) disagree on
   RICH/LEAN polarity for sensor 1; `F(0)` is passed for both sensors in `Z/c.R()` and `X/D.f()`.
   Verify on hardware before porting.
2. **ECT dead accessors**: gauge path `u()` honours `f353n` inversion; `G()`/`E()` ignore it and have no live
   call sites (dead code).
3. **Ignition sign convention**: displayed = offset − table[raw]; negative values are labelled BTDC in the
   CSV export (`X/D.java:344-348`). Cross-check against a known vehicle before trusting sign for the TUI.
4. **Decompiler artifacts**: `Z.l.f767t` has a trailing `-30.0f` sentinel at index 256; loops only use 0–254.
   `Y/s.java` TPS study strings ("The TPS does not work…") are UI copy, not protocol.
5. All raw single-byte values are 0–255; 16-bit words are big-endian with 65535 = absent; multi-byte
   curve-channel triplets use `low/high` = ×0.1 engineering units and a separate sample count.
6. Watch out in Rust port: Java int division in `Z.o.H()` (`(i2/1000)*8.0f`) truncates before scaling.
7. **Intake air temp (IAT)**: no live IAT gauge exists in the app — IAT appears only as CEL codes 8 / 23 / 24
   (`Intake air temperature sensor signal/circuit`) and via the external "Toyota EFI thermistor" curve (§3.1 #10)
   for a probe wired to the device's analog input. Same for **MAP pressure**: MAP is derived from the VAF/MAF
   byte via the §2.5 metering presets, and the `MAPEXTR` gauge is an RPM-vs-VAF scatter (no direct MAP channel).
