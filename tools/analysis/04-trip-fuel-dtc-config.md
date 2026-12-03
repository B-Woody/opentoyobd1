# 04 — Trip computer, fuel math, DTC/CEL handling, data-log format, configuration

Source: jadx decompilation of `TOYOBD1_2026-08-21_APKPure.apk` (package `zfapps.toyobd1`, classes.dex, R8-obfuscated).
Paths below are relative to `/opt/data/projects/toyobd1-tui/decompiled/` (`sources/...` = jadx Java, `resources/res/...` = decoded resources).
Every claim is marked **CONFIRMED** (direct code quote) or **INFERRED** (derived reasoning). Decompiler artifacts are flagged.

Helper scripts written during this analysis (in `tools/analysis/`): `resolve_strings.py` (X/M.java field → R.string name → text) and `resolve_ids.py` (X/I.java field → view id name, via `resources/res/values/public.xml`).

---

## 1. TRIP COMPUTER & FUEL MATH

### 1.1 Data model overview

The app polls an OBD1-reader device over Bluetooth. Each incoming "OBD1 frame" is decoded into a `Z.n` sample object (one row of raw OBD1 bytes) wrapped in `Z.y`. Two parallel pipelines exist:

| Pipeline | Class | Sample classes | Used by |
|---|---|---|---|
| "old" realtime | `a0.f` (`a0/f.java`) | `a0.e` → `Z.p` (RPM), `Z.o` (INJ) | live dashboard fuel rate, TRIP_FUEL accumulation on every sample |
| "new" trip/interp | `a0.d` (`a0/d.java`) | `a0.b` → `Z.q` (RPM), `Z.m` (INJ) | trip-computer rows (`TDV_TRIP` view), per-interval consumption |

Both pipelines share the same static fuel formula and both write to the `TRIP` SQLite table via `X.C0068f.a0(...)`.

### 1.2 The instantaneous fuel consumption formula (CONFIRMED)

`a0/d.java:27-33` (identical in `a0/f.java:28-34`):

```java
protected static float f(float f2, float f3, float f4, float f5) {
    return f2 * (f3 / 60000.0f) * f4 * f5 * 0.5f;
}

protected static float g(float f2, float f3, float f4, float f5, float f6, float f7) {
    return f(f3, f4, f5, f6) * (f2 / 60.0f) * f7;
}
```

Call site, `a0/d.java:47-54`:

```java
public void c(int i2, int i3, int i4, t tVar, long j2) {
    float f2 = i2;
    float f3 = j2 / 1000.0f;
    this.f854d = g((int) this.f851a.f820t.u(tVar), this.f851a.f821u.u(tVar), i4, i3, f2, f3);
    ...
}
```

with the caller `TOYOBD1Activity.java:2268`:

```java
dVar2.c(this.f3850Z.f529I.f695l.d(), this.f3850Z.f529I.f695l.b(), this.f3850Z.f529I.f695l.m(), this.f3850Z.f529I, time2);
```

Substituting (arguments verified: `f820t` = `Z.q` RPM; `f821u` = `Z.m` injector; `X.Y.d()`=events, `X.Y.b()`=cylinders, `X.Y.m()`=injector size):

```
fuel_cc = PW_ms × (injSize_cc_per_min / 60000) × cylinders × events × 0.5 × (RPM / 60) × Δt_seconds
```

- `PW_ms` — injector pulse width in **milliseconds**. `Z/m.java:18-19,42-44`: `public void B(int i2) { this.f740h = i2 * 125; }` / `public float u(Y.t tVar) { return this.f740h / 1000.0f; }` → raw OBD1 byte × 0.125 ms. Old pipeline `Z/o.java:33,52-53`: `this.f740h = (int) ((i2 / 1000) * 8.0f);` / `return this.f740h / 8.0f;` → raw byte / 8 = ms (same 0.125 ms unit).
- `RPM` — `Z/q.java:17-19`: `this.f740h = i2 * 25;` raw byte × 25; special case `Z/p.java:49-53`: raw 3 (×25 = 75) → `0.0f` (engine off).
- `injSize_cc_per_min` — "size" field of EngineSpecConfig (`inj_size_preset`), e.g. 155 default, presets 176–550 cc.
- `cylinders` — `cyl_preset` (Number of injectors).
- `events` — `events_preset`; UI label `resources/res/values/strings.xml`: `enginespec_injector_event = "Number of injection events per 2 engine revolutions"`. All built-in presets use `events = 1`.
- `0.5 × (RPM/60)` = injection events per second for one cylinder (4-stroke: one firing per 2 revolutions).

The fuel value is **cc** (cubic centimetres) — confirmed by every downstream conversion (×0.001 → L, ×2.641721E-4 → US gal, etc., see §1.6).

The **injector duty cycle %** (dashboard "INJ" display when `inj_preset`=1) is `a0/b.java:43-52`:

```java
public float u(t tVar) {
    if (this.f820t.u(tVar) == 0.0f) {
        return 0.0f;
    }
    float fU = (this.f821u.u(tVar) / ((1.0f / (this.f820t.u(tVar) / 60.0f)) * 2000.0f)) * 100.0f;
    ...
}
```
i.e. `duty% = PW_ms / (120000/RPM) × 100` (PW relative to the 720° cycle period).

### 1.3 The realtime path (`a0/f`, per OBD1 frame) — the constant `1.335` and `4806.0f`

`TOYOBD1Activity.java:1916-1921` (inside the main message handler; every decoded `Z.n` sample):

```java
} else if (dVar instanceof Z.n) {
    e1();
    Z.n nVar = (Z.n) dVar;
    y0(nVar.f779w, this.f3850Z.f529I);
    nVar.f774C.b(this.f3850Z.f529I.f695l.d(), this.f3850Z.f529I.f695l.b(), this.f3850Z.f529I.f695l.m(), 1.335f, this.f3850Z.f529I);
    nVar.f774C.k(zfapps.toyobd1.a.f4094U, this.N0, this.f3852b0, nVar.f735c, this.f3850Z.f529I);
```

`a0/f.java:41-45` (fuel over a fixed nominal interval) and `93-98` (trip write):

```java
public void b(int i2, int i3, int i4, float f2, t tVar) {
    this.f862d = e((int) this.f859a.f857t.u(tVar), this.f859a.f858u.u(tVar), i4, i3, i2, f2);
    ...
}

public void k(Context context, long j2, String str, long j3, t tVar) {
    if (j2 != -1) {
        C0068f.S(context, "myDatabase.db", null, 84);
        C0068f.P().a0(j2, this.f860b.G(tVar, 4806.0f), g(), str, j3);
    }
}
```

- Fuel per sample = formula of §1.2 with `Δt = 1.335` (seconds).
- Distance per sample = `this.f860b.G(tVar, 4806.0f)` — 4806 **ms** of current VSS speed (see §1.4).
- **INFERRED anomaly:** `4806 = 3.6 × 1335`. Fuel is integrated over 1.335 s but distance over 4.806 s, i.e. a 3.6× inconsistency between fuel and distance in this realtime path (suspected app bug, or the fuel path is calibrated differently). `Y/i.java:155` corroborates the ~1333 ms sample cadence for strip charts: `(dVar.f738f.getTime() - dVar2.f738f.getTime()) / (this.f583c * 1333)` (f583c = 48 samples buffer). Flagged for the Rust port: pick ONE interval.

### 1.4 Trip distance from VSS (CONFIRMED)

`Z/s.java` (speed data type, `f739g = 108` "OBD1 SPEED"):

```java
26|    public float F(Y.t tVar, float f2) {
27|        return u(tVar) * (f2 / 3600000.0f);       // speed × ms/3.6e6 → km (or miles in mph mode)
28|    }
30|    public float G(Y.t tVar, float f2) {
31|        return this.f740h * tVar.f702s * (f2 / 3600000.0f);   // raw speed × speedo-correction × ms/3.6e6
32|    }
34|    public void H(int i2, Y.t tVar) {
35|        float f2 = i2;
36|        this.f740h = (int) (tVar.f704u != 0 ? (f2 / 0.6213712f) * tVar.f702s : f2 / tVar.f702s);
37|    }
75|    public float u(Y.t tVar) {
76|        return (tVar.f704u != 0 ? this.f740h * 0.6213712f : this.f740h) * tVar.f702s;
77|    }
```

- `tVar.f704u` = 1 when the `spdMPH` pref is on (mph display).
- `tVar.f702s` = speedometer correction factor (`SEEDOCORR_PRESET`, default 1.0, range 0.01–10.0, see §5.5).
- Distance delta is computed from the **current** speed sample × time since the previous speed sample (a0/d) or the fixed 4806 ms (a0/f). In the modern path `TOYOBD1Activity.java:2266-2268`:

```java
dVar2.f852b = (s) this.f3850Z.f541l.getFirst();
long time2 = dVar2.f852b.f738f.getTime() - ((s) this.f3850Z.f541l.get(1)).f738f.getTime();
dVar2.c(..., time2);
```

### 1.5 Writing to the TRIP table (CONFIRMED)

`X/C0068f.java:1830-1855` (this is `X.f`, the SQLiteOpenHelper; JADX note `renamed from: X.f`):

```java
public synchronized void a0(long j2, float f2, float f3, String str, long j3) {
    SQLiteDatabase sQLiteDatabaseD = d();
    try {
        StringBuilder sb = new StringBuilder();
        sb.append("UPDATE TRIP SET TRIP_DISTANCE=TRIP_DISTANCE + ");
        Boolean bool = Boolean.TRUE;
        sb.append(c0.a.t0(f2, 5, bool));
        sb.append(", ");
        sb.append("TRIP_FUEL");
        sb.append("=");
        sb.append("TRIP_FUEL");
        sb.append(" + ");
        sb.append(c0.a.t0(f3, 5, bool));
        sb.append(" , ");
        sb.append("TRIP_MAC");
        sb.append("='");
        sb.append(str);
        sb.append("' , ");
        sb.append("TRIP_ECU");
        sb.append("=");
        sb.append(Long.toString(j3));
        sb.append(" WHERE ");
        sb.append("TRIP_ID");
        sb.append(" = ");
        sb.append(Long.toString(j2));
        sQLiteDatabaseD.execSQL(sb.toString());
    } catch (Exception unused) {
    }
}
```

`c0/a.java:94-104` — `t0(f, 5, TRUE)` formats with `Locale.ROOT` and 5 decimals:

```java
public static String t0(float f2, int i2, Boolean bool) {
    ...
    return String.format(Locale.ROOT, "%." + Integer.toString(i2) + "f", Float.valueOf(f2));
```

DDL (`X/C0068f.java:2196`, identical at 2259):

```java
sQLiteDatabase.execSQL("CREATE TABLE TRIP(TRIP_ID INTEGER PRIMARY KEY autoincrement,TRIP_DISTANCE FLOAT,TRIP_FUEL FLOAT,TRIP_MAC STRING,TRIP_ECU INTEGER,TRIP_CREATION NOT NULL DEFAULT CURRENT_TIMESTAMP, TRIP_LASTUPDATE NOT NULL DEFAULT CURRENT_TIMESTAMP )");
```

Triggers maintain the timestamps (`X/C0068f.java:2198-2200`):

```java
sQLiteDatabase.execSQL("CREATE TRIGGER INSERT_TRIP_TRIGGER AFTER INSERT ON TRIP BEGIN UPDATE  TRIP SET TRIP_CREATION = datetime('now', 'localtime') WHERE TRIP_ID = NEW.TRIP_ID; END;");
sQLiteDatabase.execSQL("CREATE TRIGGER UPDATE_TRIP_TRIGGER AFTER UPDATE ON TRIP WHEN OLD.TRIP_ID = NEW.TRIP_ID BEGIN UPDATE  TRIP SET TRIP_LASTUPDATE = datetime('now', 'localtime') WHERE TRIP_ID = NEW.TRIP_ID; END;");
```

### 1.6 Trip lifecycle: auto-start, reset, paging (CONFIRMED)

- **New trip on connect.** `TOYOBD1Activity.java:1683-1684` (connection state 3):

```java
C0068f.S(zfapps.toyobd1.a.f4094U, "myDatabase.db", null, 84);
this.N0 = C0068f.P().o();
```

  `X/C0068f.java:2163-2175`:

```java
public synchronized long o() {
    ...
    contentValues.put("TRIP_DISTANCE", Float.valueOf(0.0f));
    contentValues.put("TRIP_FUEL", Float.valueOf(0.0f));
    jInsertOrThrow = sQLiteDatabaseD.insertOrThrow("TRIP", null, contentValues);
    ...
}
```

  On disconnect states (`g1(0/1/2)`) `this.N0 = -1L;` (`TOYOBD1Activity.java:1646,1661`) — samples then stop updating trips (`if (j2 != -1)` guards).
- **TRIP_RESET button** (trip-computer view `Y/r.java:172`, bit `288230376151711744L`=2^58, label "RESET") runs class `e` (`Y/r.java:108-121`):

```java
public void run() {
    if (r.this.Z0.booleanValue()) {
        return;
    }
    r.this.d0();
    r rVar = r.this;
    rVar.c0(((TOYOBD1Activity) rVar.f561F).f3850Z.f529I, Boolean.TRUE);
}
```

  `c0(tVar, bool)` starts a `b0.k` loader thread (`Y/r.java:227-231`); with `bool=TRUE` the loader first calls `X/C0068f.p(str, i2)` (`b0/k.java:34-37`):

```java
if (k.this.f3223c.booleanValue()) {
    this.f492c.p(str, i2);
}
```

  `X/C0068f.java:2271-2299` — `p()` **deletes every stored trip for (MAC, ECU) except the newest one** (`SELECT MAX(TRIP_ID) ...`, then `"DELETE FROM TRIP" + str3`). So "RESET" clears trip *history*, keeping only the current trip; it does **not** zero the current trip's distance/fuel (no `SET TRIP_DISTANCE=0` anywhere — CONFIRMED by exhaustive grep).
- **Trip list read** (`X/C0068f.java:753-785`, method `J`):

```java
String str2 = ("SELECT TRIP_ID,TRIP_CREATION,TRIP_DISTANCE,TRIP_FUEL,TRIP_LASTUPDATE FROM TRIP" + (" WHERE TRIP_ECU = " + Long.toString(i2) + " AND TRIP_MAC = '" + str + "'")) + " ORDER BY TRIP_ID DESC";
...
w2.f343a = cursorRawQuery.getInt(0);
SimpleDateFormat simpleDateFormat = new SimpleDateFormat("yyyy-MM-dd HH:mm");
java.util.Date date = simpleDateFormat.parse(cursorRawQuery.getString(1));
w2.f346d = new SimpleDateFormat("MM-dd HH:mm").format(date);
w2.f344b = cursorRawQuery.getFloat(2);      // TRIP_DISTANCE (km)
w2.f345c = cursorRawQuery.getFloat(3);      // TRIP_FUEL (cc)
w2.f347e = simpleDateFormat.parse(cursorRawQuery.getString(4)).getTime() - date.getTime();  // duration ms
```

  Rows are `X.W` records (`X/W.java`: f343a=id, f344b=distance, f345c=fuel, f346d=date label, f347e=duration ms).
- **Which MAC/ECU the trip computer uses:** every dashboard view receives `f587f`=sample `f736d` (MAC) and `f588g`=sample `f735c` (ECU) via `TOYOBD1Activity.java:1347,1449` (`uVar3.o(bool, dVar.f736d, dVar.f735c)` → `Y/u.java:727-737`). The trip view refreshes every 30 s (`Y/r.java:50-60`, `postDelayed(this, 30000L)`).
- The view pages with TRIP_LAST/TRIP_NEXT (bits 2^59/2^60) and the totals row "TOTAL" sums all listed trips (`Y/r.java:191-220`); duration is formatted `String.format("%dh %02dm", (j2 / 3600) % 24, (j2 / 60) % 60)` (`Y/r.java:187-189`).

### 1.7 MPG / L/100km / km/L / L/h conversions (CONFIRMED)

Consumption display class `Z/i.java` (`f739g = 212` "FUEL CONSUMPTION"; name from `Z/d.java:331`). Per-interval values are set in `a0/d.java:63-90`:

```java
protected float e(t tVar, long j2) {           // distance/fuel
    float F2 = this.f852b.F(tVar, j2);         // km over interval
    this.f855e = F2;
    return d(F2, l());                         // F2 / fuel_cc  → km per cc
}
protected float i(t tVar, long j2) {           // fuel/distance
    this.f855e = this.f852b.F(tVar, j2);
    return h(l(), this.f855e);                 // fuel_cc / km
}
protected float k(t tVar, float f2) {          // L/h
    return j(l() / 1000.0f, f2);               // (liters / s) × 3600
}
```

`Z/i.java:26-44` (display conversion; `f709z` = FuelMode setting, `f701r` = UK-gallon flag):

```java
private float E(Y.t tVar) {
    float f2;
    float f3 = (float) this.f746n;                       // km/cc
    if (tVar.f709z == 0) {
        f3 *= tVar.f701r.booleanValue() ? 4546.092f : 3785.412f;   // cc per UK / US gallon
        f2 = 0.6213712f;                                          // mi per km
    } else {
        f2 = 1000.0f;                                             // km per cc → km per L
    }
    return f3 * f2;
}
private float F(Y.t tVar) { return this.f743k * 100.0f * 0.001f; }   // cc/km → L/100km
private float G(Y.t tVar) { return (float) this.f745m; }             // L/h
```

and `Z/i.java:92-99`:

```java
public float u(Y.t tVar) {
    int i2 = tVar.f709z;
    if (i2 == 0 || i2 == 2) {
        return E(tVar);          // 0 → MPG (US/UK per gallon flag); 2 → km/L
    }
    return i2 != 3 ? F(tVar) : G(tVar);   // 1 → L/100km; 3 → L/h
}
```

`FuelMode` values (array `resources/res/values/arrays.xml`):

```xml
<array name="fuel_mode">
    <item>Miles per 1 gallon</item>
    <item>Liters per 100 kilometers</item>
    <item>Kilometers per 1 Liter</item>
    <item>Liter per hour</item>
</array>
```

Unit strings (`Z/d.java:260-271`, `X/M.java` resolved): 0→`M.e2`="MPG", 1→`M.Y1`="L/100", 2→`M.X1`="KM/L", 3→literal `"LPH"`.

**Trip-computer fuel/distance unit cycling** (`Y/r.java:384-441`): the "Used Fuel" button (bit 2^62, `TRIP_FUELMODE`) cycles `V0` 0→1→2 (class `c`, `Y/r.java:76-90`); constants in the draw code: liters = `fuel_cc × 0.001f + " L"`; US gallons = `fuel_cc × 2.641721E-4f + " Gal(US)"`; UK gallons = `fuel_cc × 2.199692E-4f + " Gal(UK)"`. The "Dist." button (bit 2^61 `TDV_SPD`) toggles `W0` 0→1: `" KM"` vs `" Miles"` (`c0.a.w0(f344b * 0.6213712f) + " Miles"`). (JADX mangled the nested if/else; constants are unambiguous.)

### 1.8 Where the fuel/mpg values are displayed

- Dashboard MPG cell: `Z.i` instances appended to `f533d` (`TOYOBD1Activity.java:2275`), rendered via `dVar.m(tVar)` (`Y/r.java:398`).
- The trip rows also recompute from stored W rows: `Y/r.java:463-469` calls `dVar2.b(w3.f345c, w3.f344b, this.f589h, w3.f347e)`; `a0/d.java:41-45` `b()`:

```java
public void b(float f2, float f3, t tVar, long j2) {
    this.f853c.f743k = h(f2, f3);            // fuel/distance → cc/km → L/100km
    this.f853c.f746n = d(f3, f2);            // distance/fuel → km/cc → MPG / km/L
    this.f853c.f745m = j(f2, j2 / 1000.0f);  // (cc / s) × 3600  →  cc/h  ← NOTE: NOT /1000 (liters)
}
```

  **INFERRED bug:** in `b()` the L/h term is cc/h (missing `/1000` vs `k()` in `c()`), so a stored-trip row shown in "LPH" mode would be 1000× too high. Flagged for the port.

### 1.9 Smoothing / averaging

None found in the fuel math (CONFIRMED by grep for `average|smooth`): values are per-sample/per-interval; history comes only from the strip-chart buffers (`Y/e`, `Y/i`). The `AVG_LOW_DATA4/AVG_HIGH_DATA5...` columns in the WRAPPER table are min/max fields for the map generator, not runtime smoothing (`X/C0068f.java:289-304`).

---

## 2. DTC / FAULT HANDLING (Check-Engine-Light codes)

The app **does** handle OBD1 fault codes, but only as "CEL codes" streamed by the OBD1-reader hardware — there is no OBD2-style `Mode 03`/PID logic (the car is OBD1).

### 2.1 Where codes come from (CONFIRMED)

Device protocol threads decode packet types 6/7 ("CEL_ASYNC_ID"). `X/C0074l.java:69-111` ("ConnectedTOYOSRSThread") and identically `X/C0073k.java:68-111` ("ConnectedTOYOCOM_v0_Thread"):

```java
case 6:
case 7:
    ...
    Z.y yVar = new Z.y();
    ...
    if (this.f438q[3] < Z.f.f754t) {
        Z.g gVar = new Z.g();
        ...
        gVar.f739g = 204;
        gVar.f740h = this.f438q[3];
        ...
    } else {
        Z.f fVar = new Z.f();
        ...
        fVar.f739g = 203;
        int i6 = this.f438q[3];
        fVar.f740h = i6;
        fVar.f740h = i6 - Z.f.f754t;
        ...
    }
    dVar.f748p = this.f460i;
    if (yVar.f815t[0].f740h == 1) {
        return iH;
    }
    messageObtainMessage = this.f457f.obtainMessage(this.f438q[2] == 7 ? 10007 : 10064, -1, -1, yVar);
```

`Z/f.java:11`: `public static int f754t = 100;`

Decode rule (CONFIRMED):
- payload byte `< 100` → data type **204** (`Z.g`), code = byte as-is (table of SAE-style two-digit codes, §2.2).
- payload byte `>= 100` → data type **203** (`Z.f`), code = byte − 100 (old Toyota "early" codes 1–14, §2.2). Code `1` (byte 101) means "Normal Condition" and is suppressed (`if (... == 1) return`).

There is no blink-code timing decode in the app — the reader device does that; the app receives the numeric code. The dashboard does animate a blinking indicator for the CEL window (`Y/a.java:62-95`: 300 green flashes, 100 ms steps — purely visual).

### 2.2 Description tables (CONFIRMED — full)

Type **203** (`Z/f.java:30-80`), codes 1–14 → `R.string.cel_early_err_N`:

| Code | String resource | Text |
|---|---|---|
| 1 | cel_early_err_1 | Normal Condition |
| 2 | cel_early_err_2 | Air Flow Meter signal |
| 3 | cel_early_err_3 | Ignition signal |
| 4 | cel_early_err_4 | Engine Coolant Temperature Sensor signal |
| 5 | cel_early_err_5 | Oxygen Sensor |
| 6 | cel_early_err_6 | RPM signal (Crank Angle Pulse) |
| 7 | cel_early_err_7 | Throttle Position Sensor signal |
| 8 | cel_early_err_8 | Intake Air Temperature Sensor signal |
| 9 | cel_early_err_9 | Vehicle Speed Sensor signal |
| 10 | cel_early_err_10 | Starter signal - circuit |
| 11 | cel_early_err_11 | Switch signal - A/C switch ON during diagnosis |
| 12 | cel_early_err_12 | Knock sensor (KS) -circuit |
| 13 | cel_early_err_13 | Knock control – malfunction |
| 14 | cel_early_err_14 | Turbocharger (TC) pressure |

Type **204** (`Z/g.java:27-140`), codes 11–85 → `R.string.cel_err_N` (two codes hard-coded in code, others via resources):

| Code | Text |
|---|---|
| 11 | Engine control module (ECM) power supply |
| 12 | Engine speed (RPM) sensor -circuit |
| 13 | Engine speed (RPM) sensor -above 1000 rpm |
| 14 | Ignition reference signal -no signal |
| 16 | Transmission control signal |
| 21 | Heated oxygen sensor (H02S) -front circuit |
| 22 | Engine coolant temperature (ECT) sensor circuit |
| 23, 24 | lntake air temperature (lAT) sensor-circuit *(shared string cel_err_24)* |
| 25 | Mixture control -continuously lean |
| 26 | Mixture control -continuously rich |
| 27 | Heated oxygen sensor (H02S) -rear circuit |
| 28 | "No. 2 Oxygen Sensor signal." *(hard-coded, `Z/g.java:80`)* |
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
| 54 | " Inter-cooler ECM signal." *(hard-coded, `Z/g.java:104`)* |
| 55 | Knock sensor (KS) -rear circuit |
| 71 | Exhaust gas recirculation (EGR) system - malfunction |
| 72 | Open circuit in fuel cut solenoid signal |
| 78 | Fuel pump control -circuit |
| 81–85 | TCM Communication *(same text for all five)* |

Any code not in the table falls back to `String.valueOf(i3)` (`Z/f.java:77`, `Z/g.java:126`).

### 2.3 Display & UI wiring (CONFIRMED)

- CEL window: class `Y/a` (view bit `144115188075855872L` = 2^57, toggle pref name "CEL"; `Y/a.java:118-120` buttons `cel_PULL` ("READY"), `cel_LAST`, `cel_NEXT`). Header labels: `this.n1 = "Code"; this.o1 = "Desc";` (`Y/a.java:745-746`), and a warning `"Battery voltage must be > 10v."` (`Y/a.java:737-738`). Rows render code + `F(context)` description (`Y/a.java:360-397`). A second CEL view class `Y/j` exists (for the second device type, `setCelState` at `Y/j.java:92`).
- `setCelState(int)`: 5 = stream ON ("PULLING...", clears code list, starts blink), 6 = OFF ("READY") — `Y/a.java:750-774`.
- Messages 10007/10064 handled at `TOYOBD1Activity.java:390-447`: updates `f718R`/`f719S` (CEL views), broadcasts `CELIntentResult` with `return_value` 5/6; `CELIntent` (state true/false) is broadcast to request/suppress CEL streaming (`TOYOBD1Activity.java:511-513`, `UI/b.java:63-70` — the 2K15 device "READY" button toggles CEL readout, guarded by `(f4079F.f329b & 2) == 2`).
- Fan-controller device feature: `resources/res/layout/fancontrol_features.xml` checkbox `checkBoxSevereFault` = **"initiate CEL readout on severe fault"** (a *device-side* setting — the fan-controller device itself starts CEL streaming). A "severe fault" flag (value 2) arrives in the measures packet (`X/C0073k.java:527-539`: bytes 14/15 → `yVar.f816u` ∈ {0,1,2}); the app stores it (`TOYOBD1Activity.java:1366 this.f4102T = yVar.f816u;`) and it triggers the audio alarm (§4.2) in addition to the over-temp condition.
- Device settings for the 2K15 family also expose "checkCEL" toggle (`resources/res/values/public.xml`: id checkCEL).

### 2.4 What is absent (CONFIRMED negative)

- No OBD2 DTC format (P0xxx/B/C/U codes), no freeze-frame, no DTC clear command.
- No diagnostic-jumper command logic (no `TE1` command; the only TE1 references are the *display* string `main_bs_te1e1 = "TE+E1 ON"` for BS1 bit 64 — `Z/b.java:30-32` and `X/D.java:330`).
- No code database beyond the two tables above; no timestamps or history of codes beyond the transient in-memory list (`this.T0` in `Y/a.java`).
- The codes are only available from specific OBD1-reader device firmware that streams CEL packets; nothing in the app parses blink codes itself.

---

## 3. DATA LOG FORMAT (CSV) — our import/export compatibility target

### 3.1 Overview

- The app's own store is SQLite `myDatabase.db` (tables `TOYOBD1LOG`, `WRAPPER`, `TRIP`, ... — DDL at `X/C0068f.java:2179-2200`).
- **CSV export** = dump of those tables via `X/D` thread (export modes at `ExtractDataActivity`). **CSV import** = `X/E` thread, which reads **only the raw machine section** and inserts into the DB.
- File extension: **`.csv`**; MIME type used for pickers: `"text/comma-separated-values"` (`ImportDataActivity.java:84`, `ExtractDataActivity.java:301`).
- Default file name: `<prefix><yy-MM-dd-HH-mm>.csv` where the date format comes from `zfapps/toyobd1/UI/c.java:26`:

```java
public SimpleDateFormat f4089B = new SimpleDateFormat("yy-MM-dd-HH-mm");
```

  and prefixes (`ExtractDataActivity.java:283-317`, strings resolved): mode 0 "my car data only" → `OBD1_`, mode 1 "ignition and fuel map" → `MAPS_`, mode 2 "whole database" → `WHOLE_` (e.g. `OBD1_24-05-13-18-30.csv`).

### 3.2 CSV dialect (CONFIRMED)

`X/C0067e.java` (the writer; every field is individually double-quoted, delimiter `,`, escape by doubling `"`, line terminator `\n`):

```java
public C0067e() {
    this(',', '\"', '\"', "\n");
}
```

So a line looks like: `"123","4","56",...` with **no header quoting exceptions** — including section marker lines, which appear as single-field rows `"raw_data_ahead"` etc. (`X/Z.java:7-16`):

```java
public String[] f374a = {"raw_data_ahead"};
public String[] f375b = {"raw_data_ended"};
public String[] f376c = {"raw_wrapper_data_ahead"};
public String[] f377d = {"raw_wrapper_data_ended"};
```

### 3.3 File layout (CONFIRMED)

One exported file contains up to **two sections** written by `X/D.run()`:

1. **Human-readable OBD1 sample section** (for modes 0 and 2) — `X/D.java:600-655`:
   - Header row (30 columns) — `X/D.java:601`, resolved strings:
     `"Frame #","ECU","INJ","","duty cycle","","IGN","","IAC","","RPM","","vaf/map/maf","","ECT","","TPS","","SPD","","STFT bank 1","","STFT bank 2","","Boolean States 1","Boolean States 2","MPG","","time","deltaT in MS"`
   - One row per sample via `f(Z.n, events, cyl, injSize, tVar)` (`X/D.java:318-486`), 30 columns:
     `[0]` frame/object id (`x()`=`f734b`) · `[1]` ECU id (+ flag suffixes "…|") · `[2]` injector ms (`K()`) · `[3]` "MS" + flags · `[4]` ignition timing · `[5]` "%" (duty cycle) · `[6]` IGN (`J()`=`f776t`) · `[7]` BTDC/ATDC + flags · `[8]` IAC (`I()`) · `[9]` "%" · `[10]` RPM int (`O()`) · `[11]` "RPM" · `[12]` VAF/MAP/MAF (`R()`) · `[13]` unit (V/kpa/gr/sec by metering mode) · `[14]` ECT (`H()`) · `[15]` "C"/"F" · `[16]` TPS (`Q()`, "---" if digital-TPS mode) · `[17]` "˚" · `[18]` speed (`P()`) · `[19]` "KMH"/"MPH" · `[20]` STFT1 (`M()`=`f781y`; the app appends the literal text `" Oxygen Sensor 1 "` here — mislabel) · `[21]` "% …|" · `[22]` STFT2 (`N()`) · `[23]` "% …|" · `[24]` boolean-state string (BIT2/BIT3/Ox-bank flags, invertible) · `[25]` boolean-state string (AC/NSW/BIT6) · `[26]` instantaneous fuel consumption (`nVar.f774C.h(tVar)` = `Z.i.u()`, MPG/L100/LPH per FuelMode) · `[27]` "" · `[28]` timestamp `yyyy-MM-dd HH:mm:ss_SSS` · `[29]` deltaT ms since previous row (`X/D.java:479-484`).
2. **Machine-readable raw section** — preceded by marker row `"raw_data_ahead"` and terminated by `"raw_data_ended"` (`X/D.java:623,653-655`). **20 columns, integers only** (`X/D.java:624-654`):

```
col  0: frame/object id (x() = f734b)
col  1: ECU id (w() = f735c)
col  2: INJ raw byte  (X() = f774C.f859a.f858u.E())
col  3: IGN raw byte  (W() = f776t.E())
col  4: IAC raw byte  (V() = f777u.E())
col  5: RPM raw byte  (a0() = f774C.f859a.f857t.E())
col  6: VAF raw byte  (d0() = f778v.E())
col  7: ECT raw byte  (U() = f779w.F())
col  8: TPS raw byte  (c0() = f780x.E())
col  9: SPD raw byte  (b0() = f774C.f860b.E())
col 10: O2/STFT1 raw  (Y() = f781y.E())
col 11: O2/STFT2 raw  (Z() = f782z.E())
col 12: BS1 raw byte  (S() = f772A.P())
col 13: BS2 raw byte  (T() = f773B.S())
col 14: "---"
col 15: timestamp "yyyy-MM-dd HH:mm:ss_SSS"
col 16: "---"
col 17: DESCMAC/desc (l(); fallback name_preset)
col 18: MAC (p(); fallback device_MAC pref)
col 19: epoch seconds (getTime()/1000)
```

3. **Wrapper sections** (same file, `X/D.java:713-782`):
   - Human wrapper section: fixed 39-column header row (`X/D.java:748`): `"object id","ecu id","desc","MAC","time","deltaT in MS"` followed by 11 × `"Type","data","unit"`; then one row per wrapper via `e(Z.y,…)` (`X/D.java:244-316`): fixed `[0]`obj id, `[1]`ecu id, `[2]`desc, `[3]`MAC, `[4]`timestamp, `[5]`epoch seconds, `[6]`severity (`f816u`), then **12 slots × up to 6 columns** (3 columns `[Type-text][value][unit]` per data object, ×2 when the slot also has a chart binding; `strArr` is `new String[78]` = 6 + 12×6).
   - Machine wrapper section: marker `"raw_wrapper_data_ahead"` (`X/D.java:757`), then rows (`X/D.java:758-781`) of `new String[(Z.y.f814z * 8) + 7]` — 7 fixed columns `[obj id, ecu id, desc, MAC, timestamp, epoch seconds, severity f816u]` + **12 slots × 8 columns** written by `c()` (`X/D.java:214-242`): `[x()=f734b][f739g type][f740h data][f743k float][f744l int][f745m double][f746n double][f742j string]` (empty slot = 8 empty strings), terminated by `"raw_wrapper_data_ended"` (`X/D.java:782`).
   - The import (`X/E.java:159-381`) reads **only this machine section**: fields `[1]`ecu, `[2]`desc, `[3]`MAC, `[4]`timestamp, `[6]`severity; slots stride 8 from index 7 (presence test on the slot's first column), floats parsed after `,`→`.` replacement.

### 3.4 Import reader (CONFIRMED — `X/E.java`)

The importer ignores everything until it sees a line **containing** `"raw_data_ahead"` (quotes included, `line.contains`, not equality — `X/E.java:79`), then reads lines until `"raw_data_ended"` (`X/E.java:81`):

```java
String[] strArrSplit = line.split(",");
if (strArrSplit.length == 20 || strArrSplit.length == 19) {
```

It then strips `"` from fields `[0..13]`, `[15]`, `[17]`, `[18]` and builds a `Z.n` (`X/E.java:84-132`), mapping:
`[1]`→ECU, `[2]`→INJ raw, `[3]`→IGN raw, `[4]`→IAC raw, `[5]`→RPM raw, `[6]`→VAF raw, `[7]`→ECT raw, `[8]`→TPS raw, `[9]`→SPD raw, `[10]`→STFT1 raw, `[11]`→STFT2 raw, `[12]`→BS1, `[13]`→BS2, `[15]`→timestamp (parsed `yyyy-MM-dd HH:mm:ss_SSS`), `[17]`→desc (fallback ""), `[18]`→MAC (fallback `"unknown MAC"`). Then inserts via `this.f147m.i(list)`.
The wrapper section is parsed the same way from `"raw_wrapper_data_ahead"` (`X/E.java:168-381`): fields `[1]`ecu, `[2]`desc, `[3]`MAC, `[4]`timestamp, `[6]`severity; slots stride 8 from index 7; **floats are parsed after `replaceAll(",", ".")`** on columns 10/12/13 of each slot (`X/E.java:216-230`) — i.e. the importer explicitly tolerates comma decimal separators.

Quirks to mirror in the Rust port:
- Fields are split naively on `,` (not a real CSV parser) — a field containing a comma breaks alignment; the format is only safe because numbers are written with `.` decimals in most paths (but `c0.a.u0()` uses the default locale in the human section — `c0/a.java:106-113` — so comma-decimal locales can produce ambiguous human rows; the raw section is integers only and is what import reads).
- Timestamps use `_` between seconds and milliseconds.
- The human section is **not** read back; only the raw sections matter for round-tripping.

### 3.5 DB insert targets (context)

- `Z.n` samples → `TOYOBD1LOG` (`X/C0068f.java:2179`): `ID, ECU, INJ, IGN, IAC, RPM, VAF, ECT, TPS, SPD, OX1, OX2, BS1, BS2, TIMESTAMP, DESCMAC, MAC` (all raw bytes).
- `Z.y` wrappers → `WRAPPER` (`X/C0068f.java:2186`), flushed in batches of 40 (`TOYOBD1Activity.java:2407-2417`).

---

## 4. CONFIGURATION (everything a config.toml must mirror)

All settings live in the default SharedPreferences file **`"TOYOBD1"`** (`Y/t.java:493` `context.getSharedPreferences("TOYOBD1", 0)`). Most settings screens use `getSharedPreferences(getString(M.f291a), 0)`; `M.f291a` resolves (via public.xml + strings.xml) to `R.string.app_name` = `"TOYOBD1"` — same file.

### 4.1 Units — `UnitConfiguration` (`zfapps/toyobd1/UI/UnitConfiguration.java`)

| Pref key | Type | Default | UI label | Meaning |
|---|---|---|---|---|
| `FuelMode` | int 0–3 | 0 | spinner `fuel_mode` | 0=MPG, 1=L/100km, 2=km/L, 3=L/h (array text in §1.7) |
| `spdMPH` | bool | false | "Mph" | display speed in mph (`Z.s.u()` ×0.6213712) and default distance display to miles (`Y/r.java:169-171`); stored speed/dist remain km-based |
| `gallon` | bool | false | "UK gal 4.54L" | true = imperial gallon for MPG (4546.092 cc vs US 3785.412 cc) |
| `fahrenheit` | bool | false | "Fahrenheit" | temperature display + alarm threshold unit |

Code: `v0()` reads (`UnitConfiguration.java:18-26`), `u0()` writes (`57-65`).

### 4.2 Alarm — `AlarmConfig` (`AlarmConfig.java`)

| Pref key | Type | Default | Range | Meaning |
|---|---|---|---|---|
| `ECT_AUDIO_ALARM` | int (°C stored) | **100** | max clamp 120 (°C) / 248 °F | coolant-temp audio alarm threshold; UI shows converted value when `fahrenheit` on (`v0()` 14-23, `u0()` 46-62) |

Alarm logic `zfapps/toyobd1/a.java:122-132`:

```java
protected void y0(h hVar, t tVar) {
    int iQ0 = this.f4098P;
    if (tVar.f705v == 1) {
        iQ0 = (int) c0.a.q0(iQ0);
    }
    if (this.f4102T == y.f813y || hVar.u(tVar) > iQ0) {
        this.f4100R = D0(f4094U, f4097X);
    } else {
        C0(this.f4100R);
    }
}
```

Sounds a looping audio alarm when ECT > threshold **or** the device reported severity `2` (`y.f813y = 2` in `Z/y.java:22`, "severe fault" per the fan-controller checkbox text "initiate CEL readout on severe fault"). `f4102T` is loaded from the wrapper severity field (`TOYOBD1Activity.java:1366`).

### 4.3 Engine specs / fuel math — `EngineSpecConfig` (`EngineSpecConfig.java`)

Pref keys and defaults (`EngineSpecConfig.java:26-83`):

| Pref key | Static default | UI control | Meaning |
|---|---|---|---|
| `engine_preset` | 0 (custom) | spinner `spinEngine` | index into preset table below |
| `metering_preset` | 0 | spinner `spinMetering` | air metering system: 0=VAF(flap) 0-5v, 1=MAP NA 0-166kpa, 2=MAP turbo 0-247kpa, 3=MAF 0-510gr/sec, 4=Other 0-5v, 5=3VZ-FE AFM CFM, 6=ST205 MAP, 7=MAF 0-100 g/s |
| `cyl_preset` | **4** | `editCyl` ("Number of injectors") | cylinder/injector count — **used in fuel formula** |
| `inj_size_preset` | **155** | `editCC` ("size", cc) | injector size cc/min — **used in fuel formula** |
| `events_preset` | **1** | `editEvent` ("Number of injection events per 2 engine revolutions") | **used in fuel formula** |
| `tps_preset` | 0 | spinner `spinnerTPS` | 0="Analog signal (0-vc)", 1="Digital switches" |
| `inj_preset` | 0 | spinner `spinnerINJ` | 0="Injector duration in Msec", 1="Injector duty cycle %" (display mode) |
| `flags_preset` | 0 | 7 checkboxes (bitmask below) | invert boolean channels |
| `name_preset` | "" | `editTextDescription` ("Your car description") | free-text name stored with logs |
| `distr_offset` | 0 | `editDistrOffset` ("Ignition distributor offset") | −15..15, added to ignition advance display (`Z/l.java:63`) |
| `SHOW_TS2` | true | `checkOXY2` ("Show ox2 data") | show second O2 sensor |

Flags bitmask (`EngineSpecConfig.java:125-144` checks, `u0()` builds): bit 1 = "Invert Coolant readings" (`Y.f353n`), 4 = "Invert B112", 8 = "Invert B113", 128 = "Invert Ox sensor feedback", 1024 = "Invert AC", 2048 = "Invert NSW", 16384 = "Invert B126".

Preset table (`EngineSpecConfig.java:212`) — tuple `Y(engineId, name, metering, cyl, injSize_cc, events, showOx2, tps, injDisplay, flags)`; the table (names resolved from strings.xml; engineId is a numeric code used in saved data):

| id | name | metering | cyl | injSize | events | ox2 | tps | inj |
|---|---|---|---|---|---|---|---|---|
| 0 | Custom config | 4 | 0 | 0 | 1 | true | 0 | 0 |
| 12 | 4E-FE (EE101) MT | 1 | 4 | 225 | 1 | false | 1 | 0 |
| 22 | 5E-FHE EL54 JDM 89661-16450 AT | 1 | 4 | 225 | 1 | false | 0 | 0 |
| 31 | 5A-FE 95 JDM 89661-1A430 (AE100) | 1 | 4 | 176 | 1 | false | 0 | 0 |
| 6 | 4A-FE 93 (AE101) | 1 | 4 | 176 | 1 | false | 0 | 0 |
| 16 | 7A-FE (AE102) | 1 | 4 | 192 | 1 | false | 0 | 0 |
| 15 | 4A-GE Silvertop (AE101) | 0 | 4 | 270 | 1 | false | 0 | 0 |
| 5 | 4A-GE Blacktop 89661-1A860 (AE111) | 1 | 4 | 270 | 1 | false | 0 | 0 |
| 25 | 3S-GE REV2 89661-17370 (SW20) | 1 | 4 | 330 | 1 | false | 0 | 0 |
| 11 | 3S-GE REV3 (ST202) | 1 | 4 | 365 | 1 | false | 0 | 0 |
| 4 | 5S-FE 92-93 89661-2B161 (ST184) | 1 | 4 | 213 | 1 | false | 0 | 0 |
| 18 | 5S-FE 94-9? 89661-2B670 (ST204) | 1 | 4 | 213 | 1 | false | 0 | 0 |
| 27 | 3S-FE RAV4 JDM,AUSTRALIA 94-9? (SXA10) | 1 | 4 | 250 | 1 | false | 0 | 0 |
| 28 | 2TZ-FE MAP sensor JDM | 1 | 4 | 290 | 1 | false | 0 | 0 |
| 10 | 3S-GTE REV3 89661-2B840 (ST205) | 6 | 4 | 540 | 1 | false | 0 | 0 |
| 7 | 4E-FTE 89661-10100 (EP82, EP91) | 2 | 4 | 295 | 1 | false | 1 | 0 |
| 17 | 4E-FTE AT (Analog TPS) | 2 | 4 | 295 | 1 | false | 0 | 0 |
| 8 | 1JZ-GTE 89661-22480 (JZX90) and JZA70,JZZ30 | 2 | 6 | 370 | 1 | false | 0 | 0 |
| 9 | 2JZ-GTE JDM 89661-14490 (JZA80) | 2 | 6 | 440 | 1 | false | 0 | 0 |
| 14 | 22R-E 94-95 89661-3D060 | 0 | 4 | 200 | 1 | false | 0 | 0 |
| 19 | 2TZ-FE 92-9? AFM JDM | 0 | 4 | 290 | 1 | false | 0 | 0 |
| 2 | 2VZ-FE 89661-32590 88-91 | 0 | 4 | 440 | 1 | false | 0 | 0 |
| 26 | 3VZ-E 93-95 | 0 | 6 | 200 | 1 | false | 0 | 0 |
| 13 | 3VZ-FE 89661-33120 (VCV10) | 0 | 6 | 200 | 1 | true | 0 | 0 |
| 1 | 3VZ-FE 89661-33120 (VCV10) | 0 | 6 | 245 | 1 | true | 0 | 0 |
| 25 | 7M-GE AT MX83 | 0 | 6 | 310 | 1 | false | 0 | 0 (flags=1) |
| 24 | 1JZ-GTE Single turbo VVTi 89661-22790 (JZX100) | 4 | 6 | 370 | 1 | false | 0 | 0 |
| 20 | 2JZ-GE USDM (JZA80) | 4 | 6 | 310 | 1 | true | 0 | 0 |
| 21 | 2JZ-GTE USDM (JZA80) | 4 | 6 | 550 | 1 | false | 0 | 0 |
| 3 | 1UZ-FE 89661-24240 (UZZ30) | 4 | 8 | 251 | 1 | true | 0 | 0 |
| 23 | 1FZ-FE 89661-60310 AT | 4 | 6 | 250 | 1 | true | 0 | 0 |
| 31 | 3RZ-FE Hilux Surf | 4 | 4 | 300 | 1 | false | 0 | 0 |
| 29 | 2C-E CE10X corolla | 1 | 1 | 1 | 1 | false | 0 | 0 |
| 30 | 1KZ-TE 95-9X Landruiser | 1 | 1 | 1 | 1 | false | 0 | 0 |

(duplicate ids 25 and 31 in the original table — decompiler-faithful; `x0()` picks the last matching index.)

### 4.4 Gear detection — `GearSetConfig` + `a0/c.java`

| Pref key | Type | Default | Range/Clamp | Meaning |
|---|---|---|---|---|
| `MT_TRANSMISSION` | bool | false | — | "Enable gear detection" |
| `REVERSE_IS_1ST` | bool | false | — | "Reverse is almost like 1st gear" |
| `DETECTOR_REPETITION` | int | 4 | 4–8 (some device types) / 8–16 others; see `c.h()` | "repetition for detection" (consecutive samples averaged before a gear ratio is learned) |
| `SLIP_ALLOWANCE` | float | 0.02 | 0.01–0.04 | "Slip Ratio Allowance" |
| `MAX_GEAR_COUNT` | int | 5 | clamp 1–6 (`a0/c.h():268-274`) | "number of forward gears" |
| `GEAR_COUNT` (learned) | int | 0 | — | count of learned ratios (`a0/c.java:141,252-256`) |
| `GEARSET_<n>` | float | 0 | — | learned ratio n (metres per engine revolution; `a0/c.java:166-171` `((i3/60)*1000)/i2` = m/rev) |

`GearSetConfig` buttons: `buttonReset` "Reset gear set memory" (`a0/c.g()` clears). Detection math in `a0/c.java:314-332` (`i()`, `j()`), tolerance `b(f2,f3)` = ±`SLIP_ALLOWANCE`. Displayed gear = `Z.v` (type 213 "M/T GEAR"), `-1` → "Neutral".

### 4.5 Display / dashboard — `DisplayConfiguration` + `Y/t.java`

- Gauge visibility: pref keys `SHOW_<NAME>` (graph cells: `SHOW_G_<NAME>` when `SPECIFY_GRAPH`=true), names & defaults from `Y/t.java:258-325` (`C0083v(bit, name, defaultVisible, color, color2, …)`):

| Name | Bit | Default visible |
|---|---|---|
| INJ | 1 | true |
| IGN | 2 | true |
| IAC | 4 | true |
| RPM | 8 | true |
| VAF | 16 | true |
| ECT | 32 | true |
| TPS | 64 | true |
| SDPDATA (SFT) | 128 | true |
| MPG | 1024 | false |
| MISC | 2048 | true |
| SFT | 4096 | true |
| SFT2 | 8192 | false |
| GRAPH | 16384 | true |
| TRIPCOMP | 32768 | false |
| MAPEXTR | 2147483648 | false |
| GEAR | 65536 | false |
| GPSDATA | 131072 | false |
| CEL | 524288 | false |
| BATT | 262144 | false |
| TS | 1048576 | false |
| TS2 | 268435456 | false |
| TT | 4194304 | false |
| VF2 | 2097152 | false |
| VF22 | 134217728 | false |
| AB | 8388608 | false |
| TC | 33554432 | false |
| TC2 | 67108864 | false |
| VF1 | 16777216 | false |

  (UI labels from `resources/res/layout/display_config.xml`: checkINJ "INJ", checkTRIP "Trip computer", checkCEL "CEL", checkMPG "MPG", checkGRAPH "Use Graph cell", checkMAPEXTR "Fuel/Ignition Maps", etc.)
- `SPECIFY_GRAPH` (bool, default false) — "Specify graph cell fields" (separate graph-cell selection).
- `textROWcnt` (int, default 4, clamp 1–4) — "landscape row count" (`DisplayConfiguration.java:117,269-276`).
- `SEEDOCORR_PRESET` (float, default 1.0, clamp 0.01–10.0) — "Speedometer correction factor"; applied to speed display and distance integration (`X/Y.java:119`, `Y/t.java:588`, `Z/s.java:31,36,76`).

### 4.6 Application behavior — `AppConfiguration` (`AppConfiguration.java`)

| Pref key | Type | Default | UI label | Meaning |
|---|---|---|---|---|
| `Heartbeat` | bool | false | "Communication heartBeat" | periodic keep-alive (`TOYOBD1Activity.java:1533-1538`; 100 ms or 10 ms tick by device type, `1550-1560`) |
| `AUTO_CONNECTION_STARTUP` | bool | false | "Connect to device at startup" | |
| `CARPUTER_MODE` | bool | false | "Carputer Mode" | auto power-on behavior |
| `TRASH_DATA_DISCONNECT` | bool | false | "Allow corrupt data acquisition" | accept frames failing CRC/rigor checks |
| `FULLSCREEN` | bool | true | "Run in full screen" | |
| `ASK_CONFIRMATION` | bool | true | "Ask for confirmation when closing" | |
| `AUTO_ROLLOVER` | bool | false | "Automatic Backlight rollover" | auto day/night theme rollover by GPS time (`TOYOBD1Activity.java:1122-1145` + `2557`) |
| `GPS_HARD` | bool | false | "Hardcoded GPS location" | use manual lat/long |
| `AUTO_ROTATE` | bool | false | "Auto screen rotation" | |
| `LONGITUDE` | float | 0.0 | editLongitude | clamp −180..180 (`AppConfiguration.java:169-174`) |
| `LATITUDE` | float | 0.0 | editatitude | clamp −90..90 (`169-174`) |
| `SLAVE_MODE` | bool | false | (no visible checkbox found) | read-only, `AppConfiguration.java:75` |

### 4.7 Other internal prefs encountered (relevant to a port)

| Key | Where | Meaning |
|---|---|---|
| `device_MAC` | everywhere | selected device MAC (also used as log MAC fallback) |
| `device_desc` | `TOYOBD1Activity.java:2299-2316` | device description |
| `LOGStreeUri` | `ExtractDataActivity.java:320-322,378-380` | SAF tree URI for exports (shared prefs file, not TOYOBD1 prefs: `getPreferences(0)`) |
| `LIGHTING` | `TOYOBD1Activity.java:1563,2429` | lighting scheme (0=day,1=night) |
| `spdMPH`, `fahrenheit`, `gallon`, `FuelMode` | §4.1 | units |
| `TS_FILE_PATH`, `TS2_FILE_PATH`, `VF2_FILE_PATH`, `VF22_FILE_PATH`, `TT_FILE_PATH`, `AB_FILE_PATH`, `VF1_FILE_PATH`, `TC_FILE_PATH`, `TC2_FILE_PATH` | `Y/t.java:123-141`, `TOYOBD1Activity.java:1581-1598` | saved curve file paths per channel (loaded/used with curve ids `TDV_TS`, `TDV_TS2`, `TDV_VF2`, `TDV_VF22`, `TDV_TT`, `TDV_AB`, `TDV_VF1`, `TDV_TC`, `TDV_TC2` via `X.C.e(...)`) |
| `RPM_MAP_PATH`, `SPD_MAP_PATH`, `INJ_MAP_PATH`, `ECT_MAP_PATH`, `OIL_MAP_PATH` | `Y/t.java:25-51`, `535-539,571-575` | saved map file paths |

### 4.8 Device-specific config screens (2K15 fan controller etc.)

`Cfg_obd1read` is only a menu hub (`Cfg_obd1read.java:40-98`) linking to Display / EngineSpec / Alarm / GearSet / Units / AppConfiguration. The 2K15 device family has additional device-side settings (`Base2K15DeviceSettings`, fan controller: `checkBoxSevereFault` "initiate CEL readout on severe fault", `checkCEL`, etc.) — device EEPROM config, not host preferences.

---

## 5. Notes / open items for the Rust TUI port

1. **Fuel integration constant mismatch** (§1.3): realtime path uses Δt=1.335 s for fuel but 4806 ms for distance; pick one (I'd standardise on the a0/d approach: both from the measured inter-sample interval, `time2`).
2. **`a0.d.b()` L/h bug** (§1.8): cc/h vs L/h when rendering stored trips in LPH mode.
3. **CSV**: to be byte-compatible for import, emit the raw 20-col section between `"raw_data_ahead"`/`"raw_data_ended"` with per-field double quotes; keep `yy-MM-dd-HH-mm` file naming; read floats after `,`→`.` replacement; tolerate 19- or 20-column rows.
4. **CEL codes**: implement the two description tables verbatim (including the hard-coded "No. 2 Oxygen Sensor signal." and " Inter-cooler ECM signal." strings and the 23/24 and 81–85 shared labels).
5. **TRIP semantics**: new trip row per connection; RESET deletes all but newest; trips keyed by (MAC, ECU); timestamps maintained by SQLite triggers using `datetime('now','localtime')`.
6. **Decompiler artifacts to distrust**: `X/C0068f.java` giant MAC whitelist arrays (f422f/f423g) are obfuscation noise; nested if/else chains from JADX (e.g. `Y/r.java` fuel-unit branches, `Z/g.java` switch tables) — verified against constants; `Y/t.java` shows the same object built with slightly different literals in duplicated blocks.
