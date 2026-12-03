# 02 — TOYOBD1 adapter command/request catalog

Status: DRAFT v1 (comprehensive; every claim carries file:line). Companion doc: `01-frame-codec.md` (frame framing/CRC).
All paths relative to `/opt/data/projects/toyobd1-tui/decompiled/sources/` (jadx output of classes.dex, R8-obfuscated).
Markers: **CONFIRMED** = directly visible in quoted code; **INFERRED** = reasoned from context; **ARTIFACT** = decompiler artifact, do not trust literally.

---

## 0. TL;DR — two distinct command families in this app

The app speaks **two completely different protocols**, selected by adapter device generation
(`X/B.java:b()` returns 0/1/3/4; `X/C0064b.java:k()` maps that to a transport class):

| Family | Used by transport | Direction | Commands |
|---|---|---|---|
| **A. ASCII "ELM327-style" channel protocol** | `X/C0070h.java` ("ConnectedELM327Thread", device class 0 / explicit `-1`) | app→adapter, synchronous request/response, terminated by `>` | `O.*/Q.*/R.*/S.*/U.*/T.*` command classes — request strings like `01 0D` (ASCII hex + `\r`) |
| **B. Binary framed protocol** (len,len,…,CRC32) | `X/C0073k.java` ("ConnectedTOYOCOM_v0_Thread", class 3), `X/C0074l.java` ("ConnectedTOYOSRSThread", class 4 / explicit `-2`), `X/C0072j.java` (13-byte stream, class 1 / slave display) | adapter→app async push + few app→adapter config writes | config commands in `X/U.java` (ASCII mnemonics inside binary frames: `GETCFG`, `SETCFG`, `SETFAN`, …); live data arrives unsolicited (type bytes 65–77 etc.) |

- The **poll loop only exists for family A** (see §3): `X/C0085x.java` iterates a channel-id list and calls `X/C0070h.java:f(int)`.
- **`f58d` is the channel/PID id** of an `O.a` command object (**CONFIRMED**, §1.1); it is the poll-list element, the dispatch key, and the basis of the data-record type code (`id+300`).
- Family B devices are *never polled*; they stream data frames whose byte[2] is a data-type code (4–83, §6.1).

---

## 1. Command framework (`O/a.java`, `O/b.java`, `O/c.java`)

> **Naming caution (verified):** the tiny command classes `U/a…U/c`, `Q/a…Q/e`, `R/a…R/c`, `S/a…S/b`, `P/a`, `O/d`
> **extend `O.a` / `O.b` / `O.c`** (package `O`), *not* package `T`. Package `T/` is a separate group: ELM327 AT
> commands (`T/a,f,g,h,i,l,m,n`) and mode-01/09 PID-support queries (`T/c,d,e,j`) — documented in §4.1/§5.1.
> Also note two distinct "U" namespaces: package `U` (U/a,b,c = temperature channels) vs class `X/U.java`
> (adapter configuration protocol, §6.1).

### 1.1 Base class `O.a` — request string, id, send/receive, response parse

Fields (quotes from `O/a.java`):

```java
/* O/a.java:29-42 */
protected ArrayList f56b;        // parsed response bytes (Integer list)
protected String f57c;           // request string, e.g. "01 0D"
public int f58d;                 // <-- numeric command id (see below)
private long f62h;               // send timestamp (ms)
private long f63i;               // response timestamp (ms)
protected boolean f59e = false;  // "use imperial units" flag (set by UI/engine spec)
protected String f60f = null;    // last raw response text
protected Long f61g = null;      // optional post-write sleep (ms) -- never assigned anywhere in app code
```

Constructor (**CONFIRMED**, `O/a.java:55-60`):

```java
public a(String str, int i2) {
    this.f56b = null;
    this.f57c = str;      // request string
    this.f58d = i2;       // command id
    this.f56b = new ArrayList();
}
```

**`f58d` meaning — CONFIRMED:** for every OBD-style command the second constructor argument is the
**decimal value of the PID/channel byte in the request string**:
`O/d.java:10` `super("01 0D", 13)` (0x0D=13), `Q/d.java:10` `super("01 0C", 12)`, `Q/a.java:6` `super("01 43", 67)`,
`U/b.java:6` `super("01 46", 70)`, `S/a.java:6` `super("01 33", 51)`, `T/d.java:6` `super("01 20", 32)`.
Exceptions: **AT / pseudo commands use id `666`** (`T/k.java:9-11`: `super(str, 666)`; `R/b.java:29`: `super(aVar.b(), 666)`),
and `T/c.java` ("01 00") / `T/j.java` ("09 00") both use id `0` (their request strings differ).
So `f58d` = *channel id used for dispatch*, which for mode-01 requests equals the PID number (**CONFIRMED**; the task's "likely the wire command id" hypothesis holds, with the 666/0 caveats).

### 1.2 Wire write and response read (`O/a.java`)

Send (**CONFIRMED**, `O/a.java:156-167`):

```java
protected void i(OutputStream outputStream) throws InterruptedException, IOException {
    outputStream.write((this.f57c + "\r").getBytes());   // ASCII request + CR
    outputStream.flush();
    Long l2 = this.f61g;
    if (l2 == null || l2.longValue() <= 0) { return; }    // no sleep unless f61g set
    Thread.sleep(this.f61g.longValue());
}
```

Receive (**CONFIRMED**, `O/a.java:96-99`): reads bytes from the socket InputStream **until the byte `'>'`** (ELM327 prompt):

```java
protected void e(InputStream inputStream) {
    ...
    byte b2 = (byte) inputStream.read();
    if (b2 <= -1 || (c2 = (char) b2) == '>') { break; }
    ...
}
```

Response parse pipeline (**CONFIRMED**, `O/a.java:79-94`), invoked via `f()` (`O/a.java:134-138`: `e(); a(); b(); d();`):

```java
protected void b() {
    String strG = g(f51j, this.f60f);      // f51j = "\s"  -> strip ALL whitespace
    this.f60f = strG;
    String strG2 = g(f52k, strG);          // f52k = "(BUS INIT)|(BUSINIT)|(\\.)" -> strip
    this.f60f = strG2;
    if (!f54m.matcher(strG2).matches()) {  // f54m = "([0-9A-F])+" -> must be pure hex
        throw new W.d(this.f60f);          // non-hex (e.g. NODATA/ERROR) => exception
    }
    this.f56b.clear();
    int i2 = 0;
    for (int i3 = 2; i3 <= this.f60f.length(); i3 += 2) {
        this.f56b.add(Integer.decode("0x" + this.f60f.substring(i2, i3)));  // byte pairs
        i2 = i3;
    }
}
```

So for a response like `41 0D 3C` → `f56b = [0x41, 0x0D, 0x3C]`. **Byte layout used by all getters:**
`f56b[0]` = mode echo (0x41), `f56b[1]` = PID echo, `f56b[2]` = data byte **A**, `f56b[3]` = **B** (two-byte PIDs),
`f56b.get(2)`/`get(3)` quoted below in every formula. A non-hex response throws `W.d`, which the poller
catches and treats as "no data this cycle" (`X/C0070h.java:214-216`: `catch (Exception unused) { return null; }`).

Send/receive are **globally synchronized** (**CONFIRMED**, `O/a.java:140-152`):

```java
public void h(InputStream inputStream, OutputStream outputStream) {
    synchronized (a.class) {              // one command at a time, process-wide
        this.f62h = System.currentTimeMillis();
        i(outputStream);
        f(inputStream);
        this.f63i = System.currentTimeMillis();
    }
}
```

`f62h`/`f63i` record send/response times (used for logging only). **No timeout inside O.a** — the blocking read
relies on the adapter's own prompt (adapter-side timeout set by `AT ST 3e`, §4.1).

### 1.3 Value getters (`j()`, `k()`, `l()`/`m()`/`n()`) and unit classes

- `c()` returns the raw response string (`O/a.java:84-86`).
- Each subclass implements `d()` (parse), and exposes display strings `j()` (bare value), `k()` (value+unit) and a
  numeric getter (`l()`/`m()`/`n()`). The poller only consumes the **numeric** one (`objArr[3]`, §3.2).
- `O.b` = percent base (**CONFIRMED**, `O/b.java:14-16`): `f64n = A*100/255`; unit `"%"` (`O/b.java:26-28`).
- `O.c` = **response cache** (**CONFIRMED**, `O/c.java:25-40`): after first `h()` the raw response and byte list are
  cached in static maps keyed by class simple name; subsequent `h()` calls return the cache and just re-run `d()`
  — no wire traffic. Used by the PID-support queries (`T.b` subclasses, §5.2).
- `O.d` = speed (**CONFIRMED**, `O/d.java:9-24`): `"01 0D"` id 13; `f67n = A`; `l()` = `A*0.6213712` (mph);
  `n()` returns unit `"mph"`/`"km/h"`.

### 1.4 Temperature base `U.d` (extended by U.a/U.b/U.c)

```java
/* U/d.java:17-22 */
protected void d() {
    this.f77n = ((Integer) this.f56b.get(2)).intValue() - 40;   // A - 40 (standard OBD2 temp)
}
public float l() { return (this.f77n * 1.8f) + 32.0f; }          // Fahrenheit
public String m() { return this.f59e ? "F" : "C"; }
```
`n()` returns Celsius (`U/d.java:36-38`). `U/a` = `"01 0F"` id 15, `U/b` = `"01 46"` id 70, `U/c` = `"01 05"` id 5.

---

## 2. The default poll loop — `X/C0064b.java:b(int)` lines 379–410 (full quote)

```java
/* X/C0064b.java:379-410 */
public void b(int i2) {
    if (this.f394f != null) {
        C0085x c0085x = this.f395g;
        if (c0085x != null) {
            c0085x.b();
            this.f395g = null;
        }
        if (i2 == -1) {
            Y.t tVar = new Y.t();
            tVar.j(this.f398j);
            this.f395g = new C0085x(this.f398j, this.f391c, this, (C0070h) this.f394f, tVar);
            ArrayList arrayList = new ArrayList();
            this.f402n = arrayList;
            arrayList.add(Integer.valueOf(new U.c().f58d));
            for (int i3 = 0; i3 < 8; i3++) {
                this.f402n.add(Integer.valueOf(new Q.d().f58d));
                int i4 = i3 % 2;
                if (i4 == 0) {
                    this.f402n.add(Integer.valueOf(new Q.e().f58d));
                    this.f402n.add(Integer.valueOf(new O.d().f58d));
                }
                this.f402n.add(Integer.valueOf(new Q.c().f58d));
                this.f402n.add(Integer.valueOf(new S.b().f58d));
                if (i4 == 0) {
                    this.f402n.add(Integer.valueOf(new P.a().f58d));
                }
            }
            this.f395g.a(this.f402n);
            this.f395g.start();
        }
    }
}
```

**Decode (CONFIRMED):** the list `f402n` (public `List`, `X/C0064b.java:51`) is built only when `i2 == -1`
(the "direct/ELM327 connect" path; `b(-1)` is called from `TOYOBD1Activity` message 11002, sent at the end of
`C0070h.run()`, `zfapps/toyobd1/TOYOBD1Activity.java:528`), and the poller is only started when the active transport
is a `C0070h` (`X/C0085x.java:57` checks `instanceof C0070h`).

Element-by-element:

| # | class | f58d | request | meaning | record class / f739g (§7) |
|---|---|---|---|---|---|
| 1 | `U.c` | 5 | `01 05` | coolant temp | `Z.h` / 106 |
| loop i3=0..7 | `Q.d` | 12 | `01 0C` | RPM | `Z.q` / 104 |
| only even i3 | `Q.e` | 17 | `01 11` | throttle | `Z.u` / 107 |
| only even i3 | `O.d` | 13 | `01 0D` | speed | `Z.s` / 108 |
| every i3 | `Q.c` | 16 | `01 10` | MAF | `Z.x` / 105 |
| every i3 | `S.b` | 11 | `01 0B` | MAP | `Z.x` / 105 |
| only even i3 | `P.a` | 14 | `01 0E` | ignition channel | `Z.l` / 102 |

**Expanded order** (37 entries): `[5, 12,17,13,16,11,14, 12,16,11, 12,17,13,16,11,14, 12,16,11, 12,17,13,16,11,14, 12,16,11, 12,17,13,16,11,14, 12,16,11]`
(1 + 4×6 + 4×3 = 37). The `i%2` alternation is exactly the `i4 == 0` guards: on odd iterations
TPS(17), speed(13) and IGN(14) are skipped, giving those three **half rate** and coolant **1/8 rate**
relative to RPM/MAF/MAP. The loop then repeats (while-loop in `C0085x.run()`), so per full cycle:
RPM/MAF/MAP ×8, TPS/SPD/IGN ×4, ECT ×1.

**Timing constants:** none in the loop itself — `X/C0085x.java:54-192` has no `sleep`; pacing is set by the
blocking per-command I/O (`O/a.java:h()` reads until `'>'`). The only loop controls are:
`while (!Thread.interrupted() && this.f506c.q() != 0 && this.f507d instanceof C0070h)` (`X/C0085x.java:57`),
i.e. exit when disconnected. The optional `f61g` post-write sleep is **never set anywhere** (grep: only
`O/a.java` references it) → no artificial inter-command delay. Adapter-side timeout is configured by
`T.n(62)` → `"AT ST 3e"` (§5.1).

---

## 3. Poller consumer — `X/C0085x.java`

Constructor (`X/C0085x.java:40-47`) receives `(context, handler, C0064b, C0070h, Y.t)`. `a(List)` stores the list
(`X/C0085x.java:49-51`).

### 3.1 Loop body

```java
/* X/C0085x.java:57-62 (condensed) */
while (!Thread.interrupted() && this.f506c.q() != 0 && (c0070h = this.f507d) != null && (c0070h instanceof C0070h)) {
    Iterator it = this.f510g.iterator();
    while (it.hasNext()) {
        int iIntValue = ((Integer) it.next()).intValue();      // channel id (= f58d)
        Object[] objArrF = this.f507d.f(iIntValue);            // X/C0070h.f() -> dispatch + wire I/O
        if (objArrF != null) { ... build Z.y record ... this.f504a.obtainMessage(11502, 1, -1, yVar).sendToTarget(); }
```

`f(iIntValue)` returns `null` when the channel is unsupported/silent (see §4.2 gating) → record skipped.

### 3.2 Channel-id → record mapping (ELM327 path, CONFIRMED `X/C0085x.java:69-187`)

Common prelude for every record: `yVar.y(date); yVar.z("carName"); yVar.A(f442o /*device MAC*/); yVar.C(f441n /*ECU id*/);
yVar.f739g = iIntValue + 300` (then overridden per case); `dVar.f748p = this.f508e` (device index);
the float value is `objArrF[3]`.

| id | case | record class created | f739g | float setter (record math) | quote |
|---|---|---|---|---|---|
| 5 | `if (iIntValue == 5)` | `Z.h` | 106 | `.H(f, Y.t)` (temp-curve lookup) | `X/C0085x.java:71-83` |
| 16 | `else if (iIntValue == 16)` | `Z.x` | 105 | `.H(f)` → `f740h = f/2.0` | `X/C0085x.java:84-96` |
| 17 | `else if (iIntValue != 17) …else` | `Z.u` | 107 | `.F(f)` → curve lookup | `X/C0085x.java:174-186` |
| 11 | `switch case 11` | `Z.x` | 105 | `.I(f)` → `f740h = f/1.0901961` | `X/C0085x.java:99-112` |
| 12 | `case 12` | `Z.q` | 104 | `.B((int)(f/25))` → `f740h = (f/25)*25` (25-RPM quantize) | `X/C0085x.java:113-126` |
| 13 | `case 13` | `Z.s` | 108 | `.B((int)f)` | `X/C0085x.java:127-140` |
| 14 | `case 14` | `Z.l` | 102 | `.F(f)` → curve lookup (IGN) | `X/C0085x.java:141-154` |
| other | `default` | `Z.d` | `id+300` | `f743k = f; f740h = (int)f` (inside try) | `X/C0085x.java:155-172` |

Example quotes:

```java
/* X/C0085x.java:113-125 */
case 12:
    yVar.f815t[0] = new Z.q();
    ...
    dVar4.f739g = 104;
    Object obj4 = objArrF[3];
    if (obj4 instanceof Float) {
        ((Z.q) yVar.f815t[0]).B((int) (((Float) obj4).floatValue() / 25.0f));
    }
```

```java
/* X/C0085x.java:156-168, default */
yVar.f815t[0] = new Z.d();
...
dVar7.f739g = i2;            // i2 = iIntValue + 300  (X/C0085x.java:69)
try {
    Object obj7 = objArrF[3];
    if (obj7 instanceof Float) {
        dVar7.f743k = ((Float) obj7).floatValue();
        yVar.f815t[0].f740h = ((Float) objArrF[3]).intValue();
    }
} catch (Exception unused) { }
```

The record is delivered as message **11502** → `TOYOBD1Activity` handler `c()` (`zfapps/toyobd1/TOYOBD1Activity.java:534-541`;
note debug artifact: `if (yVar.f815t[0].f739g > 300) Toast(...f740h)` — **CONFIRMED** code, clearly a leftover debug print)
→ `K2(yVar)` (`:1359`) → `j1/y0/i1` distribute into per-gauge ring buffers (§7).

---

## 4. Dispatch — `X/C0070h.java` (`f(int)`), and the per-ECU supported-PID gate

### 4.1 Connection init sequence (exact order, `X/C0070h.java:220-262`)

`run()` sends these in order, each via `T.*.h(input, output)` (ASCII + `\r`, wait for `>`):

| # | call | wire string | purpose |
|---|---|---|---|
| 1 | `new T.l()` | `AT Z` | adapter reset |
| 2 | `new T.f()` ×2 | `AT E0` (sent twice) | echo off |
| 3 | `new T.i()` | `AT M0` | memory off |
| 4 | `new T.g()` | `ATH0` | headers off |
| 5 | `new T.h()` | `AT L0` | linefeeds off |
| 6 | `new T.n(62)` | `AT ST 3e` | set timeout, 62 (0x3e); ELM327 standard: 62×4 ms = 248 ms (**INFERRED** from ELM327 spec — app just sends the string) |
| 7 | `new T.a(1)` | `AT AT1` | adaptive timing mode 1 |
| 8 | `c(protocol)` → `new T.m(e(i2))` | `AT SP A<1-9,A>` | set protocol from `LAST_KNOWN_OBD2_PROTOCOL` pref; skipped (NPE caught) when pref=0 |
| 9 | `T.c` ×3 total | `01 00` | supported PIDs 0x01-0x20 (2× inside the `c()` protocol probe, 3rd kept as `f443p`) |
| 10 | `new T.d()` | `01 20` | supported PIDs 0x21-0x40 → `f444q` |
| 11 | `new T.e()` | `01 40` | supported PIDs 0x41-0x60 → `f445r` |
| 12 | `new T.j()` | `09 00` | mode 9 supported PIDs (VIN etc.) → `f446s` |

Then message `11002` is posted (`X/C0070h.java:261`), which makes `TOYOBD1Activity` call `f0.b(-1)` → poll loop starts.
Quotes: `X/C0070h.java:222-230` (items 1-7), `:241-259` (items 9-12), `:234-239` (item 8 + pref save).
`e(int)` protocol map (**CONFIRMED** `X/C0070h.java:100-132`): 1..10 → `V.b.SAE_J1850_PWM … SAE_J1939_CAN`;
`V/b.java:5-17` maps enum→char (`AUTO='0'`, …, `SAE_J1939_CAN='A'`, `USER1_CAN='B'`, `USER2_CAN='C'`).

### 4.2 Supported-PID gating — `X/C0070h.java:67-98` (full quote)

```java
private Boolean d(int i2, long j2) {
    if (i2 != j2) { return Boolean.FALSE; }          // id match required
    long j4 = j2 - 1;
    if (j4 <= 64 || j4 >= 96) { j3 = 0; }
    else {
        String strK2 = this.f445r.k();               // cached "01 40" response
        if (strK2.equals("NODATA")) { j3 = 0; }
        else { j3 = Long.parseLong(strK2, 16); j4 <<= 1; }
    }
    if (j4 > 32 && j4 < 64) {
        strK = this.f444q.k();                       // cached "01 20" response
        if (!strK.equals("NODATA")) { j3 = Long.parseLong(strK, 16); }
    } else if (j4 < 32) {
        strK = this.f443p.k();                       // cached "01 00" response
        if (!strK.equals("NODATA")) { j3 = Long.parseLong(strK, 16); }
    }
    long j5 = 1 << ((int) (31 - j4));
    return (j3 & j5) == j5 ? Boolean.TRUE : Boolean.FALSE;
}
```

**Decoded (CONFIRMED code, INFERRED intent):** bit index = `31 - (id-1)` of the 32-bit mask from the matching
supported-PID query (`01 00` for ids ≤32, `01 20` for 33..64, `01 40` for 65..96, with `j4<<=1` before the
`01 40` check). Ids outside 1..96 are always reported unsupported (j3=0). Edge quirk: id 33 (`0x21`, the MSB
slot of the `01 20` mask) fails the strict `j4 > 32` test and is therefore always treated unsupported — note this
if re-implementing. Consequence: **each channel is skipped per-ECU when the ECU's PID-support bitmask doesn't
advertise it** (`f()` returns `null` → no record). The masks are queried once per connection and cached by `O.c`.

### 4.3 `f(int i2)` dispatch table — `X/C0070h.java:139-217`

The dispatch is a chain of id comparisons `d(i2, new Cmd().f58d)`; matching command is instantiated, sent
(`h()`), and the result packed as `Object[] {c(), j(), k(), Float.valueOf(<numeric>)}` (`objArr[3]` = numeric).
Order checked: `Q.a(67) → Q.b(4) → Q.c(16) → Q.d(12) → Q.e(17)` ‖ `R.a(68) → R.b(666) → R.c(52)` ‖
`S.a(51) → S.b(11)` ‖ `U.a(15) → U.b(70) → U.c(5)` ‖ `O.d(13) → P.a(14)`. If nothing matches, returns `null`
(or the earlier chain's result; `O.d`/`P.a` results are returned directly — `X/C0070h.java:201-213`).
Note the chain is built from **separate `if` blocks** (`:143-165`, `:166-178`, `:179-187`, `:188-200`, `:201-213`),
each overwriting `objArr`/`objArr2` — harmless because ids are disjoint. **ARTIFACT risk:** for id 12/13/16/17/11/14/5
the record setter differs between the *poll-loop* mapping (§3.2, `C0085x`) and the *dispatch* return value here —
the numeric float is the same object in both.

---

## 5. Command catalog

### 5.1 Full table (all classes, all fields, formulas quoted from `d()`)

| class | id (f58d) | request | wire bytes (ASCII) | formula / value (from `d()` unless noted) | unit | feeds (record) | polled by default? |
|---|---|---|---|---|---|---|---|
| `U.a` | 15 | `01 0F` | `30 31 20 30 46 0D` | `A - 40` (`U/d.java:19`) | °C/°F | id+300 → 315 (default branch) | no (dispatch only) |
| `U.b` | 70 | `01 46` | `30 31 20 34 36 0D` | `A - 40` | °C/°F | 370 | no |
| `U.c` | 5 | `01 05` | `30 31 20 30 35 0D` | `A - 40` | °C/°F | `Z.h`/106 coolant | **yes (×1/cycle)** |
| `Q.a` | 67 | `01 43` | `30 31 20 34 33 0D` | `((A*256+B)*100)/255` (int math, `Q/a.java:10-12`) | % | 367 | no |
| `Q.b` | 4 | `01 04` | `30 31 20 30 34 0D` | `A*100/255` (`O/b.java:14-16`) | % | 304 | no |
| `Q.c` | 16 | `01 10` | `30 31 20 31 30 0D` | `((A*256)+B)/100.0f` (`Q/c.java:14-16`) | g/s | `Z.x`/105 MAF | **yes (×8)** |
| `Q.d` | 12 | `01 0C` | `30 31 20 30 43 0D` | `((A*256)+B)/4` (`Q/d.java:14-16`) | RPM | `Z.q`/104 | **yes (×8)** |
| `Q.e` | 17 | `01 11` | `30 31 20 31 31 0D` | `A*100/255` (O.b) | % | `Z.u`/107 TPS | **yes (×4)** |
| `R.a` | 68 | `01 44` | `30 31 20 34 34 0D` | `(((A*256)+B)/32768.0f)*14.7f` (`R/a.java:14-16`) | AFR | 368 | no |
| `R.b` | **666** | `01 06`/`01 07`/`01 08`/`01 09` (per `V.a`) | e.g. `30 31 20 30 36 0D` | `(A-128)*0.78125` (`R/b.java:20-23`) | % | 966 | no |
| `R.c` | 52 | `01 34` | `30 31 20 33 34 0D` | `(((A*256)+B)/32768.0f)*14.7f` (`R/c.java:14-16`) | AFR λ | 352 | no |
| `S.a` | 51 | `01 33` | `30 31 20 33 33 0D` | `A` (`S/c.java:33-35`) | kPa | 351 | no |
| `S.b` | 11 | `01 0B` | `30 31 20 30 42 0D` | `A` (S.c) | kPa | `Z.x`/105 MAP | **yes (×8)** |
| `P.a` | 14 | `01 0E` | `30 31 20 30 45 0D` | `(A/2.0f)-64.0f` (`P/a.java:17-19`) | — | `Z.l`/102 IGN | **yes (×4)** |
| `O.d` | 13 | `01 0D` | `30 31 20 30 44 0D` | `A` km/h (`O/d.java:18-20`) | km/h | `Z.s`/108 SPD | **yes (×4)** |
| `T.c` | 0 | `01 00` | `30 31 20 30 30 0D` | response `substring(4)` (`T/b.java:12-18`) | hex | PID support mask | init only |
| `T.d` | 32 | `01 20` | `30 31 20 32 30 0D` | idem | hex | idem | init only |
| `T.e` | 64 | `01 40` | `30 31 20 34 30 0D` | idem | hex | idem | init only |
| `T.j` | 0 | `09 00` | `30 39 20 30 30 0D` | idem | hex | stored only (`f446s`, never consumed) | init only |
| `T.l` | 666 | `AT Z` | `41 54 20 5A 0D` | no parse (`T/k.java:17-21`) | — | — | init |
| `T.f` | 666 | `AT E0` | `41 54 20 45 30 0D` | no parse | — | — | init ×2 |
| `T.i` | 666 | `AT M0` | `41 54 20 4D 30 0D` | no parse | — | — | init |
| `T.g` | 666 | `ATH0` | `41 54 48 30 0D` | no parse | — | — | init |
| `T.h` | 666 | `AT L0` | `41 54 20 4C 30 0D` | no parse | — | — | init |
| `T.n` | 666 | `AT ST <hex>` | e.g. `41 54 20 53 54 20 33 65 0D` | no parse; `Integer.toHexString(i&255)` (`T/n.java:5-7`) | — | — | init (62→`3e`) |
| `T.a` | 666 | `AT AT<i>` | e.g. `AT AT1` | no parse (`T/a.java:4-6`) | — | — | init (1) |
| `T.m` | 666 | `AT SP A<x>` | e.g. `AT SP A6` | no parse; `<x>` = `V.b.b()` char (`T/m.java:9-11`) | — | — | init/ondemand |

Wire bytes: `30 31 20 30 44 0D` = ASCII `"01 0D" + CR` — requests are sent **as literal ASCII text including the
space**, no binary conversion (**CONFIRMED** by `O/a.java:157` `outputStream.write((this.f57c + "\r").getBytes())`).

### 5.2 Per-command detail (with quotes)

**`Q.a` — "01 43", id 67, absolute load (%)**
```java
/* Q/a.java:5-12 */
public a() { super("01 43", 67); }
protected void d() { this.f64n = (((((Integer) this.f56b.get(2)).intValue() * 256) + ((Integer) this.f56b.get(3)).intValue()) * 100) / 255; }
```
(int division; overrides `O.b`'s percentage scaling — value = ((A·256+B)·100)/255, truncated.)

**`Q.b` — "01 04", id 4, calculated engine load (%)** — no override; `O.b` math `A*100/255`.

**`Q.c` — "01 10", id 16, MAF (g/s)**
```java
/* Q/c.java:9-16 */
public c() { super("01 10", 16); this.f69n = -1.0f; }
protected void d() { this.f69n = ((((Integer) this.f56b.get(2)).intValue() * 256) + ((Integer) this.f56b.get(3)).intValue()) / 100.0f; }
```
`k()` → `"%.2f%s"` + `"g/s"` (`Q/c.java:18-28`).

**`Q.d` — "01 0C", id 12, RPM**
```java
/* Q/d.java:9-16 */
public d() { super("01 0C", 12); this.f70n = -1; }
protected void d() { this.f70n = ((((Integer) this.f56b.get(2)).intValue() * 256) + ((Integer) this.f56b.get(3)).intValue()) / 4; }
```
`m()` → `"RPM"` (`Q/d.java:26-28`). (Poll-loop stores this quantized to 25 RPM, §3.2.)

**`Q.e` — "01 11", id 17, throttle position (%)** — no override; `A*100/255`, unit `%`.
Note the app's UI string for TPS is `main_tps_unit = "˚"` (`M.m2`, resolved via `R.java`+`strings.xml`) —
a display-label oddity worth remembering when re-implementing.

**`R.a` — "01 44", id 68, commanded AFR**
```java
/* R/a.java:8-17 */
public a() { super("01 44", 68); this.f71n = 0.0f; }
protected void d() { this.f71n = (((((Integer) this.f56b.get(2)).intValue() * 256.0f) + ((Integer) this.f56b.get(3)).intValue()) / 32768.0f) * 14.7f; }
```
`j()` returns double; `l()` formats `"%.2f" + ":1 AFR"` (`R/a.java:19-27`).

**`R.b` — fuel trims, id 666, request varies by `V.a` enum**
```java
/* V/a.java:9-14 (enum values) */
SHORT_TERM_BANK_1(6, "Short Term Fuel Trim Bank 1"),
LONG_TERM_BANK_1(7, "Long Term Fuel Trim Bank 1"),
SHORT_TERM_BANK_2(8, "Short Term Fuel Trim Bank 2"),
LONG_TERM_BANK_2(9, "Long Term Fuel Trim Bank 2");
/* V/a.java:37-39 */ public final String b() { return new String("01 0" + this.f84a); }
/* R/b.java:14-30 */
public b() { this(V.a.SHORT_TERM_BANK_1); }
private float n(int i2) { return (i2 - 128) * 0.78125f; }
protected void d() { this.f64n = n(((Integer) this.f56b.get(2)).intValue()); }
public b(V.a aVar) { super(aVar.b(), 666); this.f72o = aVar; }
```
So requests are `01 06`, `01 07`, `01 08`, `01 09`; all share id **666**; unit `%` (O.b). (Dispatched by
`C0070h.f()` if a poll list ever contained 666; the default list does not.)

**`R.c` — "01 34", id 52, O2 sensor λ→AFR** — same math as `R.a` (`R/c.java:14-16`), `k()` → `"%.2f:1 AFR"`.

**`S.a` — "01 33", id 51, barometric pressure** / **`S.b` — "01 0B", id 11, MAP** — both extend `S.c`:
```java
/* S/c.java:31-36 */
protected void d() { this.f75o = o(); }
protected int o() { return ((Integer) this.f56b.get(2)).intValue(); }   // plain byte A, kPa
/* S/c.java:38-50 */ l() = f75o*0.14503774f (psi), n() = "psi"/"kPa"
```

**`U.a/b/c` — temperature channels** — `"01 0F"` (15), `"01 46"` (70), `"01 05"` (5), math `A-40` (§1.4).
Only `U.c` (coolant) is in the default poll list; `U.a`/`U.b` are dispatch-only in this build.

**`P.a` — "01 0E", id 14**
```java
/* P/a.java:8-19 */
public a() { super("01 0E", 14); this.f68o = 0.0f; }
protected void d() { this.f68o = (((Integer) this.f56b.get(2)).intValue() / 2.0f) - 64.0f; }
public float n() { return this.f68o; }
```
**Semantics (CONFIRMED via routing, see §7):** this channel is what the app records as *ignition*
(`Z.l`, f739g 102 = "OBD1 IGNITION" per `Z/d.java:r()`), and the poll loop maps its value through the
ignition display curve `Z.l.F()`. Whether the adapter-side meaning of channel `0x0E` is advance angle —
the formula `(A/2)−64` is consistent with a signed advance value — is **INFERRED**; the routing to the IGN
gauge is **CONFIRMED**.

**`O.d` — "01 0D", id 13, vehicle speed** — `A` km/h; mph via ×0.6213712 (`O/d.java:18-24`).

---

## 6. Family B — binary framed protocol (TOYOCOM v0 / TOYOSRS / OBD1READ stream)

### 6.1 `X/U.java` — adapter configuration commands (app→adapter, ASCII mnemonics in binary frames)

All methods below build a byte array and hand it to `AbstractC0071i.k()` (`X/AbstractC0071i.java:176-178`),
which frames it: `bArr[0]=bArr[1]=(len+4)` then appends **CRC32 (java.util.zip.CRC32) big-endian, 4 bytes**
(`X/AbstractC0069g.java:88-122`, `X/C0077o.java:24-62`). Note: the arrays below start with `{0, 0, …}` — those two
bytes are placeholders **overwritten by the length bytes** at send time (CONFIRMED `AbstractC0069g.java:95-98`).

Decoded commands (bytes → ASCII, **CONFIRMED** `X/U.java`):

| method | log tag | payload after 2 len bytes | ASCII | extra payload | trigger (UI action) |
|---|---|---|---|---|---|
| `g()` static | `sendGETCFGRequest` | `47 45 54 43 46 47` | `GETCFG` | — | periodic config refresh, every **400 ms** while connected & device type 3/4 & not paused (`TOYOBD1Activity.java:211-219` runnable, `:1226` `W0=400`, started by `L0(10)` at `:982-983`) |
| `h()` static | `sendGetTemp` | `47 45 54 54 4D 50` | `GETTMP` | — | every 60th record, class-3 only (`TOYOBD1Activity.java:1373-1378` via `C0064b.v()`) |
| `i()` static | `sendGetVCC` | `47 45 54 56 43 43` | `GETVCC` | — | every 45th record, class-3 only (`:1381-1387` via `C0064b.w()`) |
| `k()` static | (none) | `52 50 57 52` | `RPWR` | — | `PWDRequestIntent` → `C0064b.c()` (`:975`) — power/authorization query |
| `l()` static | `sendPing` | `50 49 4E 47` | `PING` | — | `DevicePing` / connection-status broadcast → `C0064b.A()` (`:987,2423`) |
| `e(U)` | `sendAssemblyTestingCFG` | `53 45 54 41 53 53` | `SETASS` | 32-byte password + thresholds + flags (below) | `ASSEMBLY_SETUP` (`:1024`) |
| `f(Boolean,U)` | (none) | `43 45 4C` | `CEL` | 32-byte password + `'O'`(79)/`'-'`(45) | `CELIntent` → `C0064b.s()` (`:1007`) — **write** |
| `j(U)` | (none) | `52 50 57 43` | `RPWRC` | 32-byte password | `PWDConfirmIntent` → `C0064b.y()` (`:979`) — password handshake step 2 |
| `m(U)` | `sendSetConfigRequest` | `53 45 54 43 46 47` | `SETCFG` | password + 16 bytes + 4 flags (below) | `FanControlSetCfg` (`:1015`) — **write** |
| `n(U)` | `sendSetFanRequest` | `53 45 54 46 41 4E` | `SETFAN` | password + 1 flag byte (`f329b & 1` → `'O'`) | `FanControlSetFan` → `C0064b.C()` — **requires C0073k** (`C0064b.java:262-268`) |
| `o(U)` | `sendSetOBDRequest` | `53 45 54 4F 42 44` | `SETOBD` | password + 1 flag (`f328a & 64`) | `FanControlSetOBD` (`:991`) |
| `p(U)` | `sendSetTCRequest` | `53 45 54 54 43` | `SETTC` | password + 1 flag (`f328a & 256`) | `FanControlSetTC` (`:995`) |
| `q(U)` | `sendSetTSRequest` | `53 45 54 54 53` | `SETTS` | password + 1 flag (`f328a & 2048`) | `FanControlSetTS` (`:999`) |
| `r(U)` | `sendSetVF2Request` | `53 45 54 56 46 32` | `SETVF2` | password + 1 flag (`f328a & 128`) | `FanControlSetVF2` (`:1003`) |
| `s(U)` | `sendSetWarningRequest` | `53 45 54 57 52 4E` | `SETWRN` | password + 1 flag (`f329b & 32`) | `FanControlSetWRN` (`:1022`) |

**Password** (`U.java:105-116`): 32 bytes = `SHA-256("admin")` if pref `password == "admin"`, else Base64-decoded
stored 32 bytes (`U.java:57-67`). Default = SHA-256 of "admin".

**SETCFG payload structure** (`U.java:180-199`, order = as sent; multi-byte ints are **little-endian 16-bit**,
only `[3],[2]` bytes of the big-endian int are used):

```
00 00 "SETCFG" | pw[32] | low_temp[3],low_temp[2] | high_temp[3],high_temp[2] | operating[3],operating[2] |
pre_emptive_fan_duration(f334g & 0xFF) | low_speed[3],low_speed[2] | high_speed[3],high_speed[2] |
overheating[3],overheating[2] | low_batt[3],low_batt[2] |
flag(bit4 f328a) | flag(bit3 f328a) | flag(bit9 f328a) | flag(bit10 f328a)
```
Flags are `'O'` (79) when set, else `0`. Field names from `U.u()` Bundle keys (`U.java:270-286`):
`low_temp_treshold`(f333f), `high_temp_treshold`(f332e), `operating_temp`(f337j),
`pre_emptive_fan_on_duration`(f334g), `low_speed_treshold`(f335h), `high_speed_treshold`(f336i),
`overheating_temp`(f338k), `low_batt_treshold`(f339l), `eeprom_boolean_states_word`(f328a),
`ram_boolean_state_word`(f329b).

**SETASS payload** (`U.java:137-166`): same as SETCFG but after `operating_temp` there is a literal constant byte
**`5`** where SETCFG has `pre_emptive_fan_on_duration`, and 9 trailing flags instead of 4:
`[bit16,bit8,bit512,bit1024,bit256,bit2048,bit128,bit64 of f328a as 'O'/0] + l(f329b&2 ? 'O' : '-')`.

**Response side of family B** — decoded from `X/C0073k.java:a()` and `X/C0074l.java:a()` (byte `q[2]` = type):

| type | meaning (log string / code) | action |
|---|---|---|
| 2 | `PWD_REQUEST` (`AbstractC0071i.java:118-127`) | msg 10002 |
| 3 | `PWD_CONFIRMATION` (`:128-141`) | msg 10003 |
| 4 | `DEV_CONFIG` | payload → `U(int[])` (58 bytes: 4 code_version + eeprom word + 32 password + thresholds, `U.java:303-335`), msg 10004 |
| 5 | `NO_CEL_ASYNC_ID` | msg 10005 |
| 6/7 | `CEL_ASYNC_ID` | byte q[3] → `Z.f`(203)/`Z.g`(204) if `>= Z.f.f754t`; msg 10007/10064 |
| 8,9,10,11,13,32,34,35 | ack/result (fall-through group; see ARTIFACT note) | msg `type+10000` with value q[3] |
| 14 | `GET_TEMP` | msg 10014, value q[6] |
| 15 | `GET_VCC` | msg 10015, 32-bit BE q[3..6] |
| 33 | `FANDATA_ASYNC_ID` | msg 10033, byte array |
| 65 | `ECU_DATA` | `Z.d` f739g **113**, q[3] = ECU id → ECU switch |
| 66–77 | `INJ_DATA`/`IGN_DATA`/`IAC_DATA`/`RPM_DATA`/`VAF_DATA`/`ECT_DATA`/`TPS_DATA`/`SPEED_DATA`/`OX1_DATA`/`OX2_DATA`/`BS1_DATA`/`BS2_DATA` | `Z.m`(101)/`Z.l`(102)/`Z.k`(103)/`Z.q`(104)/`Z.x`(105)/`Z.h`(106)/`Z.u`(107)/`Z.s`(108)/`Z.r`(109)/`Z.r`(110)/`Z.b`(111)/`Z.c`(112), value q[3] |
| 83 | `EMPTY_DATA` | empty `Z.y` |
| — | `m(Z.y)` extra fields of every frame | q[4..5]→`Z.e` 201 (battery), q[6..7]→`Z.w` 205 (TS), q[8..9]→`Z.t` 206 (TT), q[10..11]→`Z.w` 207 (VF2), q[12..13]→`Z.w` 208 (AB), q[14..15]→fan flags, q[16..17]→`Z.w` 209 (VF1), q[18..19]→`Z.w` 210 (TC), then 3 fuel groups at offsets 21/28/35 (type byte 0→205 TS, 1→210 TC, 2→207 VF2; 16-bit raw values, scaled /10, split into `f745m`/`f746n`) |

All offsets from `X/C0073k.java:446-577` (`m()`, `n()`); quotes for representative rows given in §6.4 below.

### 6.2 `X/C0072j.java` — 13-byte streaming frame (device class 1 / slave display, "OBD1READ")

No commands are ever sent; the thread reads 13 bytes per frame (`X/C0072j.java:38-52`). Layout (fields
cross-checked against `Z.n.E()` serialization, `Z/n.java:51-53`):

| byte | field assignment (C0072j) | meaning |
|---|---|---|
| 0 | `nVar2.f735c = iArr[0]` | frame counter (also ECU id?) |
| 1 | `nVar2.f774C.f859a.f858u.B(iArr[1])` | injection |
| 2 | `nVar2.f776t.B(iArr[2])` | ignition |
| 3 | `nVar2.f777u.B(iArr[3])` | IAC |
| 4 | `nVar2.f774C.f859a.f857t.B(iArr[4])` — **unless counter==82**, then `((iArr[1]*200)+iArr[2])/25.0f` | RPM |
| 5 | `nVar2.f778v.B(iArr[5])` | VAF |
| 6 | `nVar2.f779w.B(iArr[6])` | coolant |
| 7 | `nVar2.f780x.B(iArr[7])` | TPS |
| 8 | `nVar2.f774C.f860b.B(iArr[8])` | speed |
| 9 | `nVar2.f781y.B(iArr[9])` | OX1 |
| 10 | `nVar2.f782z.B(iArr[10])` | OX2 |
| 11 | `nVar2.f772A.f740h = iArr[11]` | boolean state 1 |
| 12 | `nVar2.f773B.f740h = iArr[12]` | boolean state 2 |

The record is sent as message 2 (`X/C0072j.java:64`). These `Z.n` records are also **relayed to the slave
display**: `TOYOBD1Activity.java:1350-1353` `c0064b.t((Z.n) dVar)` → `C0064b.t()` (`:594-600`) →
transport `.j(frame)` = raw write without CRC framing (`AbstractC0071i.java:172-174`, `AbstractC0069g.java:112`).

### 6.3 Device-generation selection

`X/B.java:b(Context, MAC)` (**CONFIRMED** `B/b.java:44-52`):

```java
public static int b(Context context, String str) {
    if (g(str, context).booleanValue()) { return 3; }   // category 3 (TOYOCOM v0)
    if (f(str, context).booleanValue()) { return 4; }   // category 4 (TOYOSRS)
    return e(str, context).booleanValue() ? 1 : 0;      // category 1 (OBD1READ stream) else 0 (ELM327)
}
```
Categories come from a remote list (`https://chidoken.blogspot.com/2023/12/or.html`, `B/b.java:129-131`) and/or the
local `myDatabase.db` (table `A`), matched by MAC (`B/b.java:54-76`).

Transport chosen in `C0064b.k()` (`X/C0064b.java:441-484`): `i2 == -1` → by class (0→`C0070h`, 1→`C0072j`,
3→`C0073k`, 4→`C0074l`); `i2 == -2` → `C0074l` (slave-display connect to hard-coded MAC `74:8A:28:B9:59:F7`,
`TOYOBD1Activity.java:2010`); `i2 ∈ {1,2}` → `C0072j`; `i2 ∈ {3,4}` → `C0073k`.
`C0064b.p()` reports the active class: 3 (`C0073k`), 1 (`C0072j`), 4 (`C0074l`), else 0 (`:560-572`).

**Per-generation command usage summary:**
- class 0 / `-1`→`C0070h`: **the whole O./Q./R./S./U.(a,b,c)/T. command set + poll loop** (§2-§5). Config commands
  are *not* sent (guarded by `instanceof AbstractC0071i`, `C0064b.java:246-300`; several wrappers would
  ClassCastException if invoked on C0070h — UI-gated, INFERRED).
- class 3 `C0073k`: async data frames; config commands `GETCFG`/`SETCFG`/`SETFAN`/`SETOBD`/`SETTC`/`SETTS`/`SETVF2`/
  `SETWRN`/`CEL`/`PING`/`RPWR(C)`; `GETTMP`/`GETVCC` every 60/45 records; `SETFAN` only here (explicit instanceof).
- class 4 `C0074l`: same config set minus `SETFAN` (no instanceof guard) — async frames + `DEV_CONFIG` (type 4).
- class 1 `C0072j`: pure 13-byte stream; no commands; records relayed to slave display via second socket.

### 6.4 Family B quotes (representative)

```java
/* X/C0073k.java:68-77 — CEL async */
case 6:
case 7:
    ... yVar2.C(this.f448t); ...
    if (this.f438q[3] < Z.f.f754t) { ... gVar.f739g = 204; gVar.f740h = this.f438q[3]; ... }
    else { ... fVar.f739g = 203; ... fVar.f740h = i6 - Z.f.f754t; ... }
    ...
    messageObtainMessage = this.f457f.obtainMessage(this.f438q[2] == 7 ? 10007 : 10064, -1, -1, yVar2);
/* X/C0073k.java:65-77 */
```
```java
/* X/C0073k.java:66-77 — INJ */
case 66:
    ... yVar.f815t[0] = new Z.m(); ... dVar4.f739g = 101; ((Z.m) dVar4).B(this.f438q[3]);
/* X/C0073k.java:69 — RPM */
case 69: ... ((Z.q) dVar7).B(this.f438q[3]);   // note: raw byte, quantized by Z.q.B (x25)
```
```java
/* X/C0073k.java:446-463 — battery + first fuel groups (m()) */
Z.e eVar = new Z.e();
...
int i4 = (iArr[4] << 8) + iArr[5];
if (i4 != 65535) { yVar.f815t[i3] = new Z.e(); ... dVar.f739g = 201; dVar.B(i4); ... }
```

---

## 7. Command id ↔ record ↔ "TDV_" gauge mapping

### 7.1 Record type codes (`f739g`) — strings from `Z/d.java:r()` (`:330-390`)

`101 OBD1 INJECTOR · 102 OBD1 IGNITION · 103 OBD1 IAC · 104 OBD1 RPM · 105 OBD1 VAF/MAF/MAP · 106 OBD1 COOLANT ·
107 OBD1 TPS · 108 OBD1 SPEED · 109 OBD1 STFT1 · 110 OBD1 STFT2 · 111 BOOLEAN STATE 1 · 112 BOOLEAN STATE 2 ·
113 OBD1 ECU · 201 BATTERY · 202 FAN CONTROL · 203/204 CEL · 205 (TS) · 206 (TT) · 207 (VF2) · 208 (AB) ·
209 (VF1) · 210 (TC) · 211 GPS SPEED · 212 FUEL CONSUMPTION · 213 M/T GEAR`
(default branch of the ELM327 poller uses `id+300` → e.g. 304/315/351/367/368/370/966 for the non-default channels.)

Record class ↔ code (constructors): `Z.m`101 `Z.l`102 `Z.k`103 `Z.q`104 `Z.x`105 `Z.h`106 `Z.u`107 `Z.s`108
(`Z/*.java` constructor lines quoted during analysis; `Z.r` 109/110 set by callers; `Z.b`111 `Z.c`112;
`Z.e`201 `Z.f`203 `Z.g`204 `Z.t`206 `Z.j`211 `Z.i`212 `Z.v`213).

### 7.2 ELM327 channel id → record (from `X/C0085x.java`, §3.2) and gauge

| channel id | request | record/f739g | TDV_ gauge (Y/u.java line) |
|---|---|---|---|
| 5 | `01 05` | `Z.h`/106 | `TDV_ECT` (Y.c, :270) |
| 12 | `01 0C` | `Z.q`/104 | `TDV_RPM` (Y.i, :214) |
| 13 | `01 0D` | `Z.s`/108 | `TDV_SPD` (Y.q, :299) |
| 16 | `01 10` | `Z.x`/105 | `TDV_VAF` (Y.i, :255) |
| 11 | `01 0B` | `Z.x`/105 | `TDV_VAF` |
| 17 | `01 11` | `Z.u`/107 | `TDV_TPS` (Y.s, :281) |
| 14 | `01 0E` | `Z.l`/102 | `TDV_IGN` (Y.j, :195) |

Full gauge inventory created in `Y/u.java:186-465` (name, gauge-id, class): `TDV_INJ`(1L,k), `TDV_IGN`(2L,j),
`TDV_IAC`(4L,i), `TDV_RPM`(8L,i), `TDV_VAF`(16L,i), `TDV_ECT`(32L,c), `TDV_TPS`(64L,s), `TDV_SPD`(128L,q),
`TDV_GPS_SPD`(131072L,q), `TDV_OX1`(4096L,p), `TDV_OX2`(8192L,p), `TDV_MPG`(1024L,i), `TDV_TS`(1048576L,f),
`TDV_TS2`(268435456L,f), `TDV_TT`(4194304L,f), `TDV_VF2`(2097152L,f), `TDV_VF22`(134217728L,f), `TDV_AB`(8388608L,f),
`TDV_VF1`(16777216L,f), `TDV_TC`(33554432L,f), `TDV_TC2`(67108864L,f), `TDV_TRDATA`(65536L,e), `TDV_MISC`(2048L,n),
`TDV_BATT`(262144L,i), `TDV_TRIP`(32768L,r), `TDV_MAPEXTR`(2147483648L,m), `TDV_CEL`(524288L,a), `TDV_GVIEW`(16384L,i).
Example quote:
```java
/* Y/u.java:413-416 */
f fVar7 = new f(this.f530a, null, "TDV_VF1", 16777216L, "VF1", " ", 0, hVar40, lVar2, handler, 70368744177664L);
this.e0 = fVar7;
```
Record→gauge ring-buffer routing: `TOYOBD1Activity.i1(Z.d)` (`:1717-1950`): `Z.m`→f531b, `Z.q`→f537h, `Z.h`→f539j,
`Z.s`→f541l, `Z.x`→f538i, `Z.u`→f540k, `Z.l`→f535f, `Z.k`→f536g, `Z.r` 109→f542m /110→f543n, `Z.b`→f544o,
`Z.c`→f545p, `Z.e`→f548s, `Z.j`→f549t, `Z.w` by f739g→f550u/205, f551v/207, f553x/208, f521A/209, f554y/210,
`Z.t` 206→f552w. Gauges read `getFirst()` from these lists in `Y/u.java:onDraw` (e.g. `:769`).

---

## 8. Special / write commands (things that are NOT plain reads)

1. **`TRIP_RESET` is UI-only** (**CONFIRMED** `Y/r.java:172`):
   ```java
   this.J0.add(new Y.b(this.f561F, null, "TRIP_RESET", 288230376151711744L, "", "RESET", 1, null, null, null, j2, this.s1, this.t1));
   ```
   `288230376151711744L = 2^58` is a button bit-flag; the click runs the button's Runnable (inner class `r$e`, `Y/r.java:108-121`) → `d0(); c0(…);`
   — resets the local trip accumulator (`b0.k` thread re-reads the database). **No Bluetooth traffic.** Same for
   `TRIP_LAST`(2^59), `TRIP_NEXT`(2^60), `TDV_SPD`(2^61), `TRIP_FUELMODE`(2^62), `TRIP_ECU`(2^63) buttons (`:173-177`).
2. **CEL write** — `CELIntent` broadcast → `U.f(bool)` → frame `00 00 "CEL" + pw32 + ('O'|'-')` (§6.1). Triggered by
   the `TDV_IGNITION_LOCK` button (`Y/j.java:38` creates the button; `:41-52` `b0()` sends `CELIntent` with toggled state) and by CEL UI.
3. **Config writes** — `SETCFG/SETFAN/SETOBD/SETTC/SETTS/SETVF2/SETWRN/SETASS` (§6.1) — adapter EEPROM/RAM state.
4. **Password handshake** — `RPWR` → device `PWD_REQUEST` (type 2) → UI dialog → `RPWRC + pw32` → `PWD_CONFIRMATION`
   (type 3). (`U.java:93-103,174-178`; `AbstractC0071i.java:111-144`.)
5. **PANIC_INTENT** — `C0064b.z()` sets `f462k = true` (transport resync flag, `X/C0064b.java:641-648`); not a wire
   command itself but affects the next frame alignment (`AbstractC0071i.java:44-51`).
6. **Init/handshake for family A** — the AT sequence + PID probes in §4.1 (the closest thing to a handshake).
7. **Slave-display relay** — `Z.n` 13-byte frames re-sent over a second connection (§6.2) — a write channel.

---

## 9. Consumers outside the wire path (for completeness)

- `X/D.java` — data-export thread (CSV). Uses `Z.d.r(f739g)` for column labels (`X/D.java:157-160`) and `Z.d.m(…)`
   for values; not part of the wire protocol.
- `Y/t.java` — display/trip configuration (gauge show/hide bits, unit prefs, trip state); no wire traffic.
- `Y/u.java` — main gauge panel (TDV_*); consumes records only.
- `X/C0085x.java` — poller (§2/§3). `X/C0064b.java` — connection manager + poll-list builder.
- `b0/k.java` — trip-computer DB reader thread; no wire traffic.

---

## 10. Decompiler artifacts / cautions

- `O/a.java:102-126` `a()` — `G.a(clsArr[0].newInstance()); throw null;` — **ARTIFACT** of a reflection-based
  exception factory (`Class[] f55a` = {W.g, W.a, W.b, W.c, W.f, W.h, W.i}); not real logic.
- `X/C0073k.java:112-116` — `case 13: break;` and `case 32/34/35: break;` rendering of a fall-through group;
  the equivalent, explicit form is in `X/C0074l.java:88-90` (`if (i2 == 13 || i2 == 32 || i2 == 34 || i2 == 35) … obtainMessage(i2+10000, …)`).
- `TOYOBD1Activity.java:545-549` — empty `switch (i2) { }` — decompile loss, harmless.
- `TOYOBD1Activity.java:536-538` — `if (f739g > 300) Toast(f740h)` — leftover debug print, **do not** treat as feature.
- JADX INFO comments give original-ish names only for methods it could infer; single-letter classes are obfuscation.
- The `X/U.java` "00 00" prefixes in config frames are length placeholders, not real bytes (§6.1).

## 11. Open questions

- Channel `0x0E` (P.a): routing to the IGN record is CONFIRMED; the physical meaning (advance angle) and the
  `(A/2)−64` scaling are INFERRED — verify against adapter docs/hardware if possible.
- Exact bit-index intent of the `01 40` supported-PID branch (`j4 <<= 1`, §4.2) — quote is exact, semantics not
  cross-checked against a real vehicle log.
- Which device reply type (8/9/10/11/13/32/34/35) corresponds to which SET command — INFERRED acks.
- The literal `5` byte in `SETASS` (where SETCFG has fan duration) — unexplained by code.
- Non-default channels (Q.a/Q.b/R.a/R.b/R.c/S.a/U.a/U.b) have dispatch support but no writer of the poll list —
  dead code in this build, or reachable in another screen? No other `f402n` writer found (grep CONFIRMED).
