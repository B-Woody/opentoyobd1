# TOYOBD1 — Bluetooth adapter wire protocol (frame codec)

Project: reimplementation of `zfapps.toyobd1` (TOYOBD1, by ZF-Scantools) as a Linux Rust TUI.
Sources: jadx 1.5.7 decompile of the APK's single `classes.dex` (R8-obfuscated, single-letter packages).
Verification method: claims below are marked **CONFIRMED** when the jadx Java is unambiguous, or
**CONFIRMED (DEX-verified)** when the exact bytecode was additionally disassembled with androguard
(scratch tooling, not part of this repo) — used where decompiler artifacts were suspected.
**INFERRED** = semantics deduced from context, not directly proven by code.

Primary files (all under `/opt/data/projects/toyobd1-tui/decompiled/sources/`):

| file | role |
|---|---|
| `X/AbstractC0075m.java` | base thread: socket + `DataInputStream` + prefs |
| `X/AbstractC0069g.java` | base: `DataOutputStream`, **TX encoder `f()`**, wait helper `g()`, RX buffer `f438q` |
| `X/AbstractC0071i.java` | binary-frame reader base: RX inner class, CRC check, ping/pwd decode `h()`, read-wait `i()`, main loop `run()` |
| `X/C0073k.java` | reader for device type 3 ("ConnectedTOYOCOM_v0_Thread") — full opcode set |
| `X/C0074l.java` | reader for device type 4 / special `-2` ("ConnectedTOYOSRSThread") — reduced opcode set |
| `X/C0070h.java` | reader for type 0 ("ConnectedELM327Thread") — **ASCII ELM327 protocol**, not binary frames |
| `X/C0072j.java` | reader for type 1 / accept modes ("slave") — **13-byte fixed frames**, not binary frames |
| `X/C0077o.java` | CRC32 helper (TX append + RX check) |
| `X/U.java` | **binary command templates** (GETCFG/GETTMP/…/SETWRN) + config-object `U(int[])` parser |
| `X/C0064b.java` | RFCOMM SPP service, connect/dispatch, poll list, message 1007 |
| `X/B.java` | device-type-by-MAC lookup (`B.b`) — *class `X.B`, not package `B`* |
| `O/a.java`, `T/*.java`, `Q/R/S/U/O/P` packages | ELM327 ASCII command classes |
| `zfapps/toyobd1/TOYOBD1Activity.java` | UI handler (`class j`), poll/ping timers |

**There are two different classes named `U`.** `X/U.java` (package `X`) = binary config command
templates (referenced as `U` from `C0064b`). `U/c.java` etc. (package `U`) = ELM327 PID commands with
`f58d` numeric ids (referenced as `U.c` from `X` classes). Don't conflate them.

---

## 0. Overview: two protocol families

The app speaks **two completely different protocols**, chosen by reader class (dispatch in
`X/C0064b.java:441-472`):

1. **Binary framed protocol** — readers `C0073k`, `C0074l` (and the `-2` special path).
   Frames: `[LEN][LEN][opcode/payload…][CRC32-BE ×4]`. Commands are the raw templates in `X/U.java`.
2. **ASCII ELM327 protocol** — reader `C0070h`. Commands are `"AT …"` / `"01 xx"` strings + `\r`,
   responses are ASCII hex terminated by `'>'` prompt.
3. (`C0072j` — a third, degenerate one: **fixed 13-byte raw frames**, no framing bytes, no CRC.)

---

## 1. REQUEST encoding — binary frames (`C0073k` / `C0074l`)

### 1.1 The encoder — `X/AbstractC0069g.java:68-97` (CONFIRMED)

```java
68|    protected int f(byte[] bArr, boolean z2) {
...
72|        while (!this.f437p.booleanValue()) {
73|        }
74|        this.f437p = Boolean.FALSE;
75|        try {
76|            if (z2) {
77|                byte length = (byte) (bArr.length + 4);
78|                bArr[0] = length;
79|                bArr[1] = length;
80|                C0077o c0077o = new C0077o();
81|                c0077o.c(bArr);
82|                this.f434m.write(c0077o.a());
83|            } else {
84|                this.f434m.write(bArr);
85|            }
86|            this.f435n = 0;
87|            this.f436o = 10;
88|            this.f437p = Boolean.TRUE;
89|            return 1;
90|        } catch (Exception e2) {
...
93|            this.f459h.n(e2.getMessage());
94|            this.f437p = Boolean.TRUE;
95|            return 0;
96|        }
97|    }
```

- `k(byte[])` (framed write) → `f(bArr, true)` — `X/AbstractC0071i.java:176-178`.
- `j(byte[])` (raw/unframed write) → `f(bArr, false)` — `X/AbstractC0071i.java:172-174`.
- `f437p` is a cooperative write mutex (busy-wait spinlock); a second thread's write blocks until
  the first completes. `f434m` is a `DataOutputStream` over the socket output stream
  (`X/AbstractC0069g.java:39-49`).
- Callers pass a **template whose first two bytes are `{0,0}` placeholders** — `f()` overwrites
  `bArr[0]` and `bArr[1]` with the frame length before computing the CRC.

### 1.2 Wire format (CONFIRMED, DEX-verified for CRC append)

```
offset 0:      LEN  = total frame length in bytes = template.length + 4   (single byte, mod 256)
offset 1:      LEN  (same byte, duplicated)
offset 2..:    body: opcode + payload  (for requests: 4-char ASCII command id + args)
last 4 bytes:  CRC32 of bytes [0 .. LEN-5] (i.e. everything except the trailer), BIG-ENDIAN
total size:    LEN bytes
```

- **Length**: `(byte)(bArr.length + 4)` — a single byte, so frames must be < 256 bytes (they are;
  biggest template is `SETASS` ≈ 62 bytes → LEN = 66).
- **CRC**: standard zlib/IEEE CRC-32 (`java.util.zip.CRC32`, init 0xFFFFFFFF, reflected,
  xorout 0xFFFFFFFF). Computed by `C0077o.c(bArr)` over the **whole template including the two LEN
  bytes**, then appended by `C0077o.a()`:

`X/C0077o.java:34-50` (CONFIRMED):
```java
34|    public byte[] a() {
35|        byte[] bArrE = e(this.f463a.getValue());
36|        byte[] bArr = new byte[this.f466d + 4];
...
40|            if (i2 >= i3) {
41|                bArr[i3] = bArrE[4];
42|                bArr[i3 + 1] = bArrE[5];
43|                bArr[i3 + 2] = bArrE[6];
44|                bArr[i3 + 3] = bArrE[7];
45|                return bArr;
```
`e(long)` (lines 21-28) serializes the CRC value big-endian into 8 bytes; `a()` appends bytes
`[4..7]` = the low 32 bits of the CRC, big-endian. So: **CRC32 value written big-endian as 4 bytes**.

### 1.3 Binary command templates — `X/U.java` (CONFIRMED)

Static senders (each calls `abstractC0071i.k(template)`; the `{0,0}` are the LEN placeholders):

| method | line | template bytes (after the two 0,0) | ASCII | payload after cmd id | frame LEN |
|---|---|---|---|---|---|
| `U.g` `sendGETCFGRequest` | 69-75 | `71 69 84 67 70 71` | `GETCFG` | — | 12 (0x0C) |
| `U.h` `sendGetTemp` | 77-83 | `71 69 84 84 77 80` | `GETTMP` | — | 12 (0x0C) |
| `U.i` `sendGetVCC` | 85-91 | `71 69 84 86 67 67` | `GETVCC` | — | 12 (0x0C) |
| `U.k` | 93-95 | `82 80 87 82` | `RPWR` | — | 10 (0x0A) |
| `U.l` `sendPing` | 97-103 | `80 73 78 71` | `PING` | — | 10 (0x0A) |

Instance senders (each = `{0,0}` + ASCII id + **32-byte password** + args). Password bytes come from
`U.b(context)` (lines 105-116): SHA-256 of the string `"admin"` (32 bytes) by default, else the
Base64-decoded stored `"password"` pref; sent as 32 raw bytes:

| method | line | id | args after 32-byte password |
|---|---|---|---|
| `U.e` `sendAssemblyTestingCFG` | 137-166 | `SETASS` | 3× 16-bit LE (`f333f`, `f332e`, `f337j`), one constant byte `0x05`, 4× 16-bit LE (`f335h`, `f336i`, `f338k`, `f339l`), 8 flag bytes (`'O'`=0x4F / 0x00), then on/off byte (`l(bool)`) |
| `U.f` | 168-172 | `CEL` | 1 byte: on/off flag |
| `U.j` | 174-178 | `RPWC` | — (password only) |
| `U.m` `sendSetConfigRequest` | 180-199 | `SETCFG` | 3× 16-bit LE, 1 byte (`f334g & 255`), 4× 16-bit LE, 4 flag bytes |
| `U.n` `sendSetFanRequest` | 201-212 | `SETFAN` | 1 byte on/off |
| `U.o` `sendSetOBDRequest` | 214-221 | `SETOBD` | 1 byte flag |
| `U.p` `sendSetTCRequest` | 223-230 | `SETTC` | 1 byte flag |
| `U.q` `sendSetTSRequest` | 232-239 | `SETTS` | 1 byte flag |
| `U.r` `sendSetVF2Request` | 241-248 | `SETVF2` | 1 byte flag |
| `U.s` `sendSetWarningRequest` | 250-261 | `SETWRN` | 1 byte on/off |

On/off flag encoding: `U.l(Boolean)` (`X/AbstractC0071i.java:180-182`) returns `79` (`'O'`) for
true, `45` (`'-'`) for false — CONFIRMED. `SETASS`/`SETFAN`/`SETWRN` use 0x4F/0x00 instead
(e.g. `X/U.java:206-209`).

**16-bit value byte order** (CONFIRMED): e.g. `X/U.java:197` uses
`ByteBuffer.allocate(4).putInt(v).array()` (big-endian int) and then emits `[3],[2]` — i.e. the
**low two bytes, little-endian**, on the wire. Same pattern throughout.

### 1.4 Reference test vectors (CONFIRMED by computing with zlib CRC32)

```
PING   : 0A 0A 50 49 4E 47 68 ED 95 31                 (10 bytes)
GETCFG : 0C 0C 47 45 54 43 46 47 0F 4B DA 63            (12 bytes)
GETTMP : 0C 0C 47 45 54 54 4D 50 76 05 33 9A
GETVCC : 0C 0C 47 45 54 56 43 43 6F BC 8B A4
RPWR   : 0A 0A 52 50 57 52 27 CE 88 B6
```
(Byte strings are the full wire frame incl. LEN×2 and CRC trailer. Verified: CRC = zlib crc32 over
all but last 4 bytes.)

### 1.5 Raw write path (no framing) — CONFIRMED

`C0064b.t(Z.n nVar)` (`X/C0064b.java:594-600`) calls `((AbstractC0071i) this.f394f).j(nVar.E())` —
`j()` = `f(bArr, false)` = **raw write of the 13 bytes** assembled by `Z.n.E()`
(`Z/n.java:51-53`: `[type, speed_hi, speed_lo, rpm, …, 13 bytes]`). Used only for
`C0073k`/`C0074l` (instanceof guard), i.e. a "slave/simulator" frame injection. Type-1 `C0072j`
readers also receive 13-byte frames (§8) but `t()` does not accept them.

---

## 2. RESPONSE framing — binary frames

### 2.1 RX inner class — `X/AbstractC0071i.java:24-80` (CONFIRMED)

```java
30|            try {
31|                byte[] bArr = new byte[2];
32|                int i3 = 2;
33|                while (i3 > 0 && (i2 = AbstractC0071i.this.f453b.read(bArr, 2 - i3, i3)) != -1) {
34|                    i3 -= i2;
35|                }
36|                byte b2 = bArr[0];
37|                if (b2 != bArr[1]) {
...
43|                    AbstractC0071i abstractC0071i = AbstractC0071i.this;
44|                    if (abstractC0071i.f462k) {
45|                        abstractC0071i.f453b.read(bArr, 0, 1);
...
47|                            Log.i("TAG", "PanicShifted alignement");
...
49|                        AbstractC0071i.this.f462k = false;
50|                        return;
51|                    }
52|                    return;
53|                }
54|                int iD = AbstractC0071i.this.d(b2);
55|                AbstractC0071i.this.c(iD);
56|                AbstractC0071i.this.c(iD);
57|                int i4 = iD - 2;
58|                if (i4 < 0) {
59|                    i4 = 0;
60|                }
61|                byte[] bArr2 = new byte[i4];
62|                int i5 = i4;
63|                while (i5 > 0) {
64|                    int i6 = AbstractC0071i.this.f453b.read(bArr2, i4 - i5, i5);
...
70|                }
71|                for (int i7 = 0; i7 < i4; i7++) {
72|                    AbstractC0071i abstractC0071i2 = AbstractC0071i.this;
73|                    abstractC0071i2.f438q[i7 + 2] = abstractC0071i2.d(bArr2[i7]);
74|                    AbstractC0071i.this.f439r++;
75|                }
76|            } catch (IOException e2) {
77|                AbstractC0071i.this.f459h.n(e2.getMessage());
78|            }
```

RX algorithm (CONFIRMED):
1. Read exactly **2 bytes**. Both must be **equal** — the length byte duplicated (same as TX).
2. If they differ: if the "panic" flag `f462k` is set, consume 1 extra byte to re-align
   ("PanicShifted alignement"), clear flag, return; else return (byte is dropped).
3. `LEN = b2 & 255` (`d(byte)` at `X/AbstractC0069g.java:59-61`). Store `LEN` twice via two `c()`
   calls → `f438q[0] = f438q[1] = LEN` (`c()` appends at `f439r` and increments it, lines 52-57).
4. Read `LEN-2` more bytes; store each as `f438q[i+2] = byte & 255`; `f439r` = total bytes stored.
5. Any `IOException` → `C0064b.n(msg)` → **message 1007** (connection lost, §9).

So the RX buffer (`int[] f438q`, allocated 2048 ints via `e(2048)` in `run()`) is:

```
f438q[0] = LEN              (total frame length, 0..255)
f438q[1] = LEN              (duplicate)
f438q[2] = opcode           (first body byte)
f438q[3..LEN-5] = payload
f438q[LEN-4..LEN-1] = CRC32 trailer bytes (big-endian, as received)
```

### 2.2 CRC validation — `X/C0077o.java:52-72, 87-92` (CONFIRMED)

```java
52|    public void b(int[] iArr, int i2) {
53|        int i3 = i2 - 4;
54|        if (i3 > 0) {
55|            this.f466d = i2;
56|            this.f464b = new byte[i3];
57|            int i4 = 0;
58|            int i5 = 0;
59|            for (int i6 = 0; i6 < i3; i6++) {
60|                this.f464b[i5] = (byte) ((char) iArr[i6]);
61|                i5++;
62|            }
63|            while (i3 < i2) {
64|                this.f465c[i4] = iArr[i3];
65|                i4++;
66|                i3++;
67|            }
68|            CRC32 crc32 = new CRC32();
69|            this.f463a = crc32;
70|            crc32.update(this.f464b);
71|        }
72|    }
...
87|    public Boolean d() {
88|        if (this.f464b != null) {
89|            return f(this.f465c) != this.f463a.getValue() ? Boolean.FALSE : Boolean.TRUE;
90|        }
91|        return Boolean.FALSE;
92|    }
```
`f(long[])` (lines 30-32) reassembles the 4 trailer bytes big-endian:
`(jArr[0]<<24)|(jArr[1]<<16)|(jArr[2]<<8)|jArr[3]`.

**Validation rule**: `CRC32(frame[0 .. LEN-5]) == big-endian(frame[LEN-4..LEN-1])` — exactly
symmetric with TX (§1.2). The string `"CRC Validation failed"` is logged at
`X/AbstractC0071i.java:209` and `X/C0074l.java:180` when `d()` returns false; the frame is then
silently dropped (`f439r` reset to 0, line 211/182).

### 2.3 Read loop — `X/AbstractC0071i.run()` (base) `X/AbstractC0071i.java:184-216` (CONFIRMED)

```java
185|    public void run() {
186|        e(2048);
187|        while (!Thread.interrupted() && this.f459h.q() == 3) {
188|            if (this.f459h.q() == 3 && g(3, true, 20).booleanValue()) {
189|                long jNanoTime = System.nanoTime();
190|                if (this.f459h.q() == 3) {
191|                    if (!g(4, true, 20).booleanValue()) {
192|                        this.f457f.obtainMessage(10000, -1, -1, 1).sendToTarget();
193|                    } else if (System.nanoTime() - jNanoTime >= 2.0E8d) {
194|                        try {
195|                            this.f453b.skip(3L);
196|                            ...
197|                            Log.i(this.f447s + "run()", "skipped 3 bytes because they're too old");
...
201|                    } else if (true == i().booleanValue()) {
202|                        C0077o c0077o = new C0077o();
203|                        int[] iArr = this.f438q;
204|                        c0077o.b(iArr, iArr[0]);
205|                        if (c0077o.d().booleanValue()) {
206|                            a();
207|                        } else if (AbstractC0075m.f451l.booleanValue()) {
208|                            Log.i(this.f447s + "run()", "CRC Validation failed");
209|                        }
210|                        this.f439r = 0;
211|                    }
212|                }
213|            }
214|        }
215|    }
```

- `g(n, z2, ms)` = wait until `DataInputStream.available() >= n` (`X/AbstractC0069g.java:99-119`),
  sleeping `ms` ms per iteration; if `z2` (deadline mode) it aborts after **300 iterations**
  (`f459h.n("wait_loop_count >= 300")` → message 1007 path); resets `f436o = 450` on success.
- Loop protocol per frame: wait for ≥3 bytes; wait for ≥4 bytes (if that fails → **message 10000**
  = comms failure); if the second wait took ≥ **200 ms** (`2.0E8 ns`) → `skip(3)` (stale partial
  frame: discard the 2 length bytes + opcode, resync); else `i()` reads the frame (§2.1).
- `i()` (`X/AbstractC0071i.java:146-170`) runs the reader in a helper thread and polls up to
  **20 × 50 ms = 1 s** for completion; success requires `f439r >= f438q[0]` (all declared bytes
  arrived). Timeout prints `"Timeout exceeded, server not responding to the request or unreadable
  response!"`.
- `a()` = decode callback (opcode dispatch), then `f439r = 0`.

### 2.4 Opcode dispatch — `h()` common preamble + `a()` per reader

`X/AbstractC0071i.h()` (`X/AbstractC0071i.java:98-144`, CONFIRMED; DEX-verified for return values)
handles the opcodes common to both binary readers:

| `f438q[2]` | meaning | action |
|---|---|---|
| 0 | UNKNOWN_COMMAND | message `10000` `(-1,-1,obj=1)`, return 1 |
| 12 (0x0C) | PING ACKNOWLEDGE | return 1 (no message) |
| 2 | PWD_REQUEST | message `10002` `(arg1=1 if f438q[3]==0 else 0, -1, 0)` |
| 3 | PWD_CONFIRMATION | message `10003` (same arg1 logic) |

`C0073k.a()` (`X/C0073k.java:21-439`) and `C0074l.a()` (`X/C0074l.java:23-125`) call `h()` first;
if it returns 1 the frame is considered handled (return). Full opcode tables in §5.

---

## 3. Reader variants — differences

All four extend `AbstractC0075m` (socket + prefs). `C0073k`/`C0074l` extend `AbstractC0071i`
(binary frames). `C0070h`/`C0072j` extend `AbstractC0075m` directly (their own loops).
CONFIRMED via `grep "extends"` on `X/*.java`.

| aspect | C0070h (type 0) | C0072j (type 1, modes 1/2) | C0073k (type 3, modes 3/4) | C0074l (type 4, mode −2) |
|---|---|---|---|---|
| thread name `f447s` | "ConnectedELM327Thread" (`C0070h.java:37`) | — | "ConnectedTOYOCOM_v0_Thread" (`C0073k.java:16`) | "ConnectedTOYOSRSThread" (`C0074l.java:18`) |
| wire protocol | ASCII ELM327, `\r`-terminated, `'>'`-terminated responses | 13-byte raw frames | binary frames + CRC | binary frames + CRC |
| TX | direct socket write via `O.a.i()` (no framing) | none (stream only) | `X/U.java` templates via `k()` (framed) + raw 13-byte writes via `t()` | same as C0073k |
| RX | `read()` until `'>'`, parse hex | `readUnsignedByte()`×13, `0xFF` = resync marker | 2-equal-LEN-byte frames + CRC | same |
| RX wait cap | n/a | n/a | 300 loops ×20 ms ≈ 6 s (`run()` passes `true`) | **unbounded** (`run()` passes `false`, `C0074l.java:159,162`) |
| per-frame wait | n/a | n/a | 1 s (`i()`) | 1 s (`i()`) |
| opcodes handled | n/a | frame type byte only | 0,2,3,4,5,6,7,8-11,12,13,14,15,32,33,34,35,65-77,83 | 0,2,3,4,5,6,7,8-11,12,13,32,34,35 |
| keep-alive/poll | poll loop via `C0085x` (after msg 11002) | none (continuous stream) | GETCFG poll every 400 ms from UI, PING every 20 s | same as C0073k |
| connect mode | `-1` + `B.b()==0` | `-1` + `B.b()==1`; or accept modes 1/2 | `-1` + `B.b()==3`; or modes 3/4 | `-1` + `B.b()==4`; or special mode `-2` (UUID 00001201) |
| on decode error | n/a | type changed → `o(-1)` = disconnect+reconnect (`C0072j.java:64-66`) | msg 10000 on wait failure | msg 10000 on wait failure |

`C0074l.g()` (`X/C0074l.java:132-153`) is an identical copy of the base `g()`, but its `run()`
(`C0074l.java:155-187`) calls `g(3, false, 20)` / `g(4, false, 20)` — the `z2=false` disables the
300-iteration abort, so C0074l waits **forever** for a frame while C0073k aborts after ~6 s and
emits message 10000. This is the main behavioral difference between the two binary readers.

Both binary readers construct with `f437p = Boolean.TRUE` (write mutex free) — `C0073k.java:15`,
`C0074l.java:17`.

---

## 4. RESPONSE opcodes — complete tables

### 4.1 `C0073k.a()` opcode table (CONFIRMED; switch structure DEX-verified with jadx `fallback`)

`f438q[2]` = opcode. Numeric ids are decimal; several are ASCII letters — note the neat
`A..M` sequence for the per-channel data frames.

| opcode | ASCII | log tag | message (what, arg1, arg2, obj) | code |
|---|---|---|---|---|
| 4 | — | DEV_CONFIG | `10004, len-7, -1, X.U(int[])` — EEPROM config | 37-59 |
| 5 | — | NO_CEL_ASYNC_ID | `10005, -1, -1, 0` | 61-67 |
| 6 | — | CEL_ASYNC_ID | `10064, -1, -1, Z.y` (see below) | 68-111 |
| 7 | — | CEL_ASYNC_ID | `10007, -1, -1, Z.y` | 68-111 |
| 8,9,10,11 | — | (none) | `id+10000, 1, -1, Integer(f438q[3])` → 10008-10011 | 417-423 |
| 13 | — | (none) | `10013, 1, -1, Integer(f438q[3])` | via shared tail (DEX) |
| 14 | — | GET_TEMP | `10014, 1, -1, Integer(f438q[6])` | 116-122 |
| 15 | — | GET_VCC | `10015, 1, -1, Integer((q[3]<<24)+(q[4]<<16)+(q[5]<<8)+q[6])` | 123-130 |
| 32,34,35 | — | (none) | `id+10000, 1, -1, Integer(f438q[3])` | via shared tail (DEX) |
| 33 | — | FANDATA_ASYNC_ID | `10033, len-7, -1, int[]{f438q[3..len-5]}` | 137-155 |
| 65 | 'A' | ECU_DATA | `10064, 1, -1, Z.y` (Z.y slot0 = Z.d id 113, f740h=ECU id `f438q[3]`), then `m()` parses async block | 158-180 |
| 66 | 'B' | INJ_DATA | `10064` (Z.m id 101, value `f438q[3]`) | 181-199 |
| 67 | 'C' | IGN_DATA | `10064` (Z.l id 102, `f438q[3]`) | 200-218 |
| 68 | 'D' | IAC_DATA | `10064` (Z.k id 103, `f438q[3]`) | 219-237 |
| 69 | 'E' | RPM_DATA | `10064` (Z.q id 104, `f438q[3]`) | 238-256 |
| 70 | 'F' | VAF_DATA | `10064` (Z.x id 105, `f438q[3]`) | 257-275 |
| 71 | 'G' | ECT_DATA | `10064` (Z.h id 106, `f438q[3]`) | 276-294 |
| 72 | 'H' | TPS_DATA | `10064` (Z.u id 107, `f438q[3]`) | 295-313 |
| 73 | 'I' | SPEED_DATA | `10064` (Z.s id 108, `f438q[3]`) | 314-332 |
| 74 | 'J' | OX1_DATA | `10064` (Z.r id 109, `f438q[3]`) | 333-351 |
| 75 | 'K' | OX2_DATA | `10064` (Z.r id 110, `f438q[3]`) | 352-370 |
| 76 | 'L' | BS1_DATA | `10064` (Z.b id 111, `f438q[3]`) | 371-389 |
| 77 | 'M' | BS2_DATA | `10064` (Z.c id 112, `f438q[3]`) | 390-408 |
| 83 | 'S' | EMPTY_DATA | `10064, 1, -1, Z.y` after `m()` (no slot0) | 425-438 |
| other | | | `return 0` (unhandled; caller then does nothing) | 409-410 |

For opcodes 6/7 (`C0073k.java:68-111`; identical in `C0074l.java:69-111`):
```java
78|                    if (this.f438q[3] < Z.f.f754t) {       // f754t = 100 (Z/f.java:11)
79|                        Z.g gVar = new Z.g();              // msg 204, f740h = f438q[3]  (pending code)
...
91|                    } else {
92|                        Z.f fVar = new Z.f();              // msg 203, f740h = f438q[3] - 100 (stored code)
...
107|                    if (yVar.f815t[0].f740h == 1) {
108|                        return iH;                          // code 1 or 101 is suppressed
109|                    }
110|                    messageObtainMessage = this.f457f.obtainMessage(this.f438q[2] == 7 ? 10007 : 10064, -1, -1, yVar);
```
So `CEL_ASYNC_ID` payload: `f438q[3]` = CEL code; `< 100` → live/pending (Z.g), `>= 100` → stored
(Z.f, code−100). A code value of exactly 1 (or 101) is dropped.

### 4.2 `C0074l.a()` opcode table (CONFIRMED, `X/C0074l.java:23-125`)

Same common opcodes (0/2/3/12 via `h()`), plus:

| opcode | message | note |
|---|---|---|
| 4 | `10004` EEPROM config (identical parse to C0073k) | 39-62 |
| 5 | `10005` | 63-68 |
| 6/7 | `10064`/`10007` Z.y (identical to C0073k) | 69-112 |
| 8,9,10,11 | `id+10000` → 10008-10011 | 113-118 |
| 13,32,34,35 | `id+10000` → 10013/10032/10034/10035 | 35-36 |
| anything else | `return 0` | 119-120 |

`C0074l` does **not** handle 14/15/33/65-77/83 — the SRS device only emits config + CEL + simple
acks.

### 4.3 Payload layouts

**DEV_CONFIG (opcode 4)** — both readers, identical code (`C0073k.java:41-59`,
`C0074l.java:43-62`): config bytes = `f438q[3 .. LEN-5] & 255` (count `LEN-7`), parsed by
`X/U.java:303-335` `U(int[])`:

| bytes | field | decode |
|---|---|---|
| 0-3 | code version | 4 bytes |
| 4-7 | EEPROM boolean states word | **little-endian**: `[7]<<24 + [6]<<16 + [5]<<8 + [4]` |
| 8-39 | system password | 32 bytes |
| 40-41 | high temp threshold | LE 16-bit: `([41]&255)<<8 \| [40]&255` |
| 42-43 | low temp threshold | LE 16-bit |
| 44 | pre-emptive fan on duration | 1 byte |
| 45-46 | low speed threshold | LE 16-bit |
| 47-48 | high speed threshold | LE 16-bit |
| 49-50 | operating temp | LE 16-bit |
| 51-52 | overheating temp | LE 16-bit |
| 53-54 | low battery threshold | LE 16-bit |
| 55-58 | RAM boolean state word | **little-endian**: `[58]<<24 + [57]<<16 + [56]<<8 + [55]` |

**ECU async block (`m()`)** — `C0073k.java:446-570` (CONFIRMED; called for opcodes 65 and 83 and
after every per-channel frame 66-77). Reads 16-bit **big-endian** pairs `(q[n]<<8)+q[n+1]`,
`65535` = "no data" sentinel:

| offset n (f438q) | Z.d id | note |
|---|---|---|
| 4-5 | 201 | |
| 6-7 | 205 | |
| 8-9 | 206 | |
| 10-11 | 207 | |
| 12-13 | 208 | |
| 14-15 | — | warning status: `q[14]!=0 → Z.y.f816u = 1 (f812x)`, else `q[15]!=0 → 2 (f813y)`, else 0 (f811w); skipped if both 0xFFFF |
| 16-17 | 209 | |
| 18-19 | 210 | |
| 21-23 | via `n()` | `q[21]` = channel type (0→id 205, 1→210, 2→207); `q[22..23]` = value A (BE16); `q[24]` = divisor; `q[25..26]` = value B (BE16); derived floats `f745m = (B/10)/div`, `f746n = ((A/10)-(B/10))/div`, `f743k = div/(B/10)*1000`, `f744l = B/10` |
| 28-30 | via `n()` | same, type from `q[28]` |
| 35-37 | via `n()` | same, type from `q[35]` |

**GET_TEMP (14)**: single byte `f438q[6]`. **GET_VCC (15)**: 32-bit BE from `f438q[3..6]`.
**FANDATA (33)**: raw int[] of `f438q[3 .. LEN-5]` (no masking).

**CEL / data frames → Z.y container**: `Z.y.f815t` is a 12-slot array (`Z/y.java:22` `f814z=12`)
of `Z.d` data points, each with: `f739g` = channel/msg id, `f740h` = value, `f738f` = date,
`f748p` = "mode" (from `C0064b.f400l`), plus float extras. The reader fills slot 0 with the
opcode-specific class then calls `m()` to append the async block into free slots.

---

## 5. Reader `C0070h` — ELM327 ASCII protocol

### 5.1 Wire format — `O/a.java` (CONFIRMED)

TX (`O/a.java:159-167`):
```java
159|    protected void i(OutputStream outputStream) throws InterruptedException, IOException {
160|        outputStream.write((this.f57c + "\r").getBytes());
161|        outputStream.flush();
162|        Long l2 = this.f61g;
163|        if (l2 == null || l2.longValue() <= 0) {
164|            return;
165|        }
166|        Thread.sleep(this.f61g.longValue());
```
Every command = `command-string + CR (0x0D)`. No LF. (`f61g` post-write sleep is always null in
this build → no delay.)

RX (`O/a.java:100-114`):
```java
103|        while (true) {
104|            byte b2 = (byte) inputStream.read();
105|            if (b2 <= -1 || (c2 = (char) b2) == '>') {
106|                break;
107|            } else {
108|                sb.append(c2);
109|            }
110|        }
```
Read until `'>'` (0x3E) or EOF. Then `b()` (`O/a.java:78-92`): strips whitespace (`\s`), strips
`BUS INIT|BUSINIT|\.`, strips `SEARCHING`, and **requires the remainder to match `([0-9A-F])+`**
else throws `W.d`; splits into bytes at even offsets (first byte = mode echo, e.g. `41` for a
mode-01 reply). For AT commands (`T.k`) parse is a no-op.

Writes are `synchronized` on `O.a.class` (`O/a.java:142-149`), so all ELM traffic is serialized
globally. `O.c` (`O/c.java:30-40`) adds a **response cache keyed by command class simple name** —
`T.c`/`T.d`/`T.e` responses are fetched once and reused afterwards (see §5.3).

### 5.2 Init sequence on connect — `C0070h.run()` (`X/C0070h.java:220-262`) (CONFIRMED)

Sent in order (each waits for `'>'`):

| # | class | bytes on wire |
|---|---|---|
| 1 | `T.l` | `AT Z\r` (reset) |
| 2 | `T.f` ×2 | `AT E0\r` (echo off, sent twice) |
| 3 | `T.i` | `AT M0\r` (memory off) |
| 4 | `T.g` | `ATH0\r` (headers off) |
| 5 | `T.h` | `AT L0\r` (linefeeds off) |
| 6 | `T.n(62)` | `AT ST 3e\r` (timeout byte 0x3e) |
| 7 | `T.a(1)` | `AT AT1\r` (adaptive timing) |
| 8 | `T.m(protocol)` | `AT SP A<n>\r` where `<n>` ∈ `0..9,A` (`V/b.java` enum: 0=auto, 1=J1850 PWM, 2=J1850 VPW, 3=ISO9141-2, 4=KWP, 5=KWP-fast, 6..9=ISO15765-4 CAN, A=J1939) — only if the stored `LAST_KNOWN_OBD2_PROTOCOL` maps to a valid enum, else this step is skipped (NPE swallowed, `C0070h.java:40-44`) |
| 9 | `T.c` ×2 | `01 00\r` |
| 10 | `T.c` | `01 00\r` (again, sets `f443p`) |
| 11 | `T.d` | `01 20\r` (sets `f444q`) |
| 12 | `T.e` | `01 40\r` (sets `f445r`) |
| 13 | `T.j` | `09 00\r` (sets `f446s`) |

Then `obtainMessage(11002, 1, -1, 1)` (`C0070h.java:261`) → UI shows "connected" toast and calls
`C0064b.b(-1)` (`TOYOBD1Activity.java:526-528`) which starts the `C0085x` logging poll thread (§7.2).

The protocol probe `c(int i2)` (`C0070h.java:40-62`): if stored protocol is known, send
`AT SP A<n>` then `01 00` twice, and accept the stored protocol only if the reply is not
`NO_DATA`/`""`/`NODATA`/`*ERROR*` (else return −1, nothing saved).

### 5.3 Supported-PID bitmask logic — `C0070h.d(int,long)` (`X/C0070h.java:67-98`)

**DEX-verified** (see §12.1 — this is where the decompiled code has a suspicious construct and the
bytecode proves it is real). Source:

```java
67|    private Boolean d(int i2, long j2) {
68|        long j3;
69|        String strK;
70|        if (i2 != j2) {
71|            return Boolean.FALSE;
72|        }
73|        long j4 = j2 - 1;
74|        if (j4 <= 64 || j4 >= 96) {
75|            j3 = 0;
76|        } else {
77|            String strK2 = this.f445r.k();        // T.e = "01 40" cached response data (hex, 8 chars)
78|            if (strK2.equals("NODATA")) {
79|                j3 = 0;
80|            } else {
81|                j3 = Long.parseLong(strK2, 16);
82|                j4 <<= 1;                          // <<< REAL in bytecode: shl-long/2addr v12, 1
83|            }
84|        }
85|        if (j4 > 32 && j4 < 64) {
86|            strK = this.f444q.k();                // T.d = "01 20"
87|            if (!strK.equals("NODATA")) {
88|                j3 = Long.parseLong(strK, 16);
89|            }
90|        } else if (j4 < 32) {
91|            strK = this.f443p.k();                // T.c = "01 00"
92|            if (!strK.equals("NODATA")) {
93|                j3 = Long.parseLong(strK, 16);
94|            }
95|        }
96|        long j5 = 1 << ((int) (31 - j4));
97|        return (j3 & j5) == j5 ? Boolean.TRUE : Boolean.FALSE;
98|    }
```

`k()` on `T.b` (`T/b.java:9-15`) returns `f60f.substring(4)` — the 8 hex chars of data after the
`mode+pid` echo (e.g. `61 20 A8 13 BE 3F` → `A813BE3F`). `d()` is used by `C0070h.f(i2)` as a gate:
each candidate command object is tested with `d(i2, new Xx().f58d)`; only matching+supported PIDs
are actually sent (`C0070h.java:139-217`).

Exact behavior (bit indices are into the parsed 32-bit word, MSB = 31):
- `j4 = id-1 ∈ 0..31` → read `01 00` word, mask = `1L << ((31-j4) & 63)` = bit `31-j4`. Correct
  standard semantics (e.g. id 12 "01 0C" → bit 20 ✓; id 5 → bit 27 ✓; id 32 → bit 0 ✓).
- `j4 ∈ 32..63` → read `01 20` word, but mask = `1L << ((31-j4) & 63)` lands on **bits 63..32** —
  the parsed word is only 32 bits → `(j3 & mask) == mask` is **always false**. Every id 33..64 is
  therefore always reported "unsupported".
- `j4 ∈ 65..95` → read `01 40` word, **j4 is doubled first** (DEX-verified). Mask =
  `1L << ((31-2·j4) & 63)`: ids 66..80 → odd bits 29,27,…,1; ids 81..96 → bits 63..33 (never match).
  E.g. id 67 ("01 43") tests bit 27 (standard would be bit 29) — **off by 2 and drifting**.
- `j4 = 64` (id 65) and `j4 ≥ 96`: `j3 = 0` → always false.

**Conclusion**: only PIDs 0x01..0x20 (ids 1..32) get a correct support check; the app's support
check for 0x21..0x60 is effectively broken (ids 33-64, 81-96 always false; ids 66-80 test a wrong
bit). The reimplementation should implement the standard rule
`mask = 1 << (31 - ((id-1) & 31))` over the correct 32-bit word — and note this as a behavioral
divergence from the original app (or replicate the bug if bit-exact behavior is required).
Also note `T.d`/`T.e` themselves are still *read* during init (§5.2), so their cached values exist.

The id↔command table (from the ELM command classes; `super("<cmd>", <id>)`):

| class | cmd | id | meaning | class | cmd | id |
|---|---|---|---|---|---|---|
| `T.c` | `01 00` | 0 | supported PIDs 01-20 | `Q.e` | `01 11` | 17 |
| `T.j` | `09 00` | 0 | VIN request | `Q.a` | `01 43` | 67 |
| `Q.b` | `01 04` | 4 | engine load | `R.a` | `01 44` | 68 |
| `U.c` | `01 05` | 5 | coolant temp | `U.b` | `01 46` | 70 |
| `V.a` fuel trims | `01 06`..`01 09` | 6-9 (via `R.b`, id=**666** — never matches) | short/long term fuel trim B1/B2 | `S.a` | `01 33` | 51 |
| `S.b` | `01 0B` | 11 | intake MAP | `R.c` | `01 34` | 52 |
| `Q.d` | `01 0C` | 12 | RPM | `T.d` | `01 20` | 32 |
| `O.d` | `01 0D` | 13 | speed | `T.e` | `01 40` | 64 |
| `P.a` | `01 0E` | 14 | timing advance | | | |
| `U.a` | `01 0F` | 15 | intake air temp | | | |
| `Q.c` | `01 10` | 16 | MAF | | | |

Value decode examples: `Q.d` RPM = `(byte2*256+byte3)/4` (`Q/d.java:16`); `Q.a` = `((b2*256+b3)*100)/255`
(`Q/a.java:11`); `U.c` coolant = `byte2 - 40`, °C↔°F at `U/d.java:27-29`.

---

## 6. Reader `C0072j` — type-1 / slave 13-byte frames (`X/C0072j.java:17-79`) (CONFIRMED)

```java
35|                int[] iArr = new int[13];
36|                int unsignedByte = this.f453b.readUnsignedByte();
37|                iArr[0] = unsignedByte;
38|                for (int i3 = unsignedByte != 255 ? 1 : 0; i3 < 13; i3++) {
39|                    iArr[i3] = this.f453b.readUnsignedByte();
40|                }
```

- Fixed **13-byte** frames, **no framing bytes, no length, no CRC**.
- `0xFF` (255) is a **resync marker**: when the byte read at frame start is 255, it is discarded
  and the *next* 13 bytes are taken as the frame (even if they start with 255). A non-255 byte
  starts a frame directly (it is byte 0; 12 more follow).
- Frame[0] = frame **type**. Parsing (`C0072j.java:41-63`): fields → `Z.n` slots; if type == 82
  (`'R'`) the speed field is computed as `(iArr[1]*200 + iArr[2]) / 25.0f` instead of `iArr[4]`
  (`C0072j.java:47-51`).
- Emits `obtainMessage(2, 13, -1, Z.n)` per frame (`C0072j.java:68`).
- If the type byte **changes** between frames (previous ≠ 255) and the pref
  `TRASH_DATA_DISCONNECT` is false → `C0064b.o(-1)` = disconnect + reconnect (`C0072j.java:64-66`).
  The pref is re-checked every 5th frame (`C0072j.java:28-33`).
- `IOException` → `C0064b.n(msg)` → message 1007.
- TX: this reader never sends anything (no handshake, no keep-alive). Raw 13-byte frames are only
  *injected* on the binary readers via `C0064b.t()` (§1.5).

---

## 7. Connection lifecycle, keep-alive, polling, timeouts, retries

### 7.1 Connect / dispatch — `X/C0064b.java`

- UUIDs (`C0064b.java:21-24`): standard SPP `00001101-0000-1000-8000-00805F9B34FB`; special
  devices `00001201-0000-1000-8000-00805F9B34FB`.
- Connect modes (`C0064b.j(device, i2)` + `k(socket, device, name, i2)`, `C0064b.java:419-498`;
  DEX-verified for the dispatch constants):
  - `i2 == -2` → socket created with the **00001201** UUID (`C0064b.java:432`) → reader **C0074l**.
  - `i2 == -1` (normal) → `B.b(ctx, MAC)` decides: 0→**C0070h**, 1→**C0072j**, 3→**C0073k**,
    4→**C0074l** (`C0064b.java:452-465`).
  - `i2 == 1|2` (accept/server "slave" mode) → **C0072j**; `i2 == 3|4` → **C0073k**
    (`C0064b.java:466-471`); accept-mode `l()` always uses **C0072j** with default device name
    "SLAVE_DISPLAY" (`C0064b.java:500-520`). *Note: with the current UI callers, only modes −1
    (normal, via `B.b`) and −2 (special) are reachable through `k()`; the 1..4 branches and mode 0
    (assembly toggle `j1`, §10.4) are dead/limbo in this build — accept connections go through
    `l()` which hardcodes C0072j.*
  - After the reader is started: handler message **4** (device connected; bundle `device_name`,
    default "OBD1READ") then `H(3)` (state → connected) (`C0064b.java:473-494`). *(The Java
    decompile shows this block twice — a jadx block-duplication artifact ("Code duplicated, block:
    B:32:0x00be"); the DEX has a single shared tail block. CONFIRMED (DEX-verified).)*
- State machine: `f397i` ∈ {0=idle, 1=listening, 2=connecting, 3=connected}; `H(int)` sends
  message **1** `(arg1=state, arg2=f399k)` (`C0064b.java:218-221`). `f399k` is a session token,
  constant `-1` in this build.
- Connection failure (`C0003b.run()` → `C0064b.m(i2)`, `C0064b.java:224-244`): toast message 5,
  `H(0)`, then auto-reconnect with a budget of **5 attempts** (`f396h = 5`, decremented per
  attempt; reset to 5 on successful connect `k()`/`l()` and on disconnect `J()`).
  `C0064b.o(i2)` (`C0064b.java:537-558`) = same but resets the budget to 5 first (used when the
  type-1 device changes its frame type).
- Reader failure → `C0064b.n(String)` (`C0064b.java:522-535`): if state == 3 → message **1007** +
  toast + `H(0)` + auto-reconnect `j(f401m, -1)` (skipped when `f400l == 1`, i.e. listening mode).
  Called from every reader on `IOException` and on the 300-loop wait abort.

### 7.2 Polling & keep-alive — CONFIRMED

- **Binary devices (types 3/4):**
  - After `H(3)`, the activity checks `B.b(...)` == 3 or 4 → `L0(5000)` and starts the ping timer
    (`TOYOBD1Activity.java:1685-1688`).
  - `L0(int)` (`TOYOBD1Activity.java:2324-2327`): `V0 = false; X0.postDelayed(Y0, i2)` — starts the
    **GETCFG poll** after `i2` ms (5000 on connect, 10 on "DeviceConfigPlease").
  - Poll runnable `class b` (`TOYOBD1Activity.java:207-221`): while connected and reader type
    3/4 and `!V0`: `f0.u()` (= `U.g`, sends `GETCFG`) then re-post every **`W0 = 400` ms**
    (`TOYOBD1Activity.java:1226`). It stops once message 10004 (DEV_CONFIG) arrives → `V0 = true`
    (`TOYOBD1Activity.java:502`).
  - **PING keep-alive**: runnable `class g` (`TOYOBD1Activity.java:313-322`) calls `f0.A()`
    (= `U.l`, sends `PING`) and re-posts every **20 000 ms**; first fired **30 000 ms** after
    connect (`TOYOBD1Activity.java:1687`). Also sent on demand via the `DevicePing` broadcast and
    `Z0()` (`TOYOBD1Activity.java:986-988, 2423`). Reply = opcode 12 PING ACK (§2.4).
- **ELM327 (type 0):** no explicit keep-alive; after init message 11002 the activity calls
  `f0.b(-1)` (`TOYOBD1Activity.java:526-528`) which starts `C0085x` (`C0064b.java:379-410`):
  poll list = `[U.c(5), then 8 × (Q.d(12), [Q.e(17), O.d(13)], Q.c(16), S.b(11), [P.a(14)])]`
  (37 entries: 1 + 4×6 + 4×3); the thread loops the list continuously (no sleep) calling
  `C0070h.f(id)` and emitting message **11502** per result (`X/C0085x.java:56-190`).
- **Type 1 (C0072j):** no polling; pure stream.

### 7.3 Timing constants summary

| constant | value | where |
|---|---|---|
| RX buffer size | 2048 ints | `AbstractC0071i.java:186` |
| wait-loop sleep | 20 ms/iteration | `run()` calls `g(3,true,20)` etc. |
| wait-loop cap | 300 iterations ≈ 6 s (C0073k); **unbounded** (C0074l) | `AbstractC0069g.java:104`, `C0074l.java:138-142` |
| stale-frame threshold | 200 ms → `skip(3)` | `AbstractC0071i.java:193-198` |
| per-frame read wait | 20 × 50 ms = 1 s | `AbstractC0071i.java:150-162` |
| reconnect attempts | 5 | `C0064b.java:54,234-238` |
| GETCFG poll interval | 400 ms (after 5 s delay) | `TOYOBD1Activity.java:1226, 1686` |
| PING keep-alive | every 20 s (first at 30 s) | `TOYOBD1Activity.java:320, 1687` |
| ELM ST timeout byte | 0x3e (62) — ELM unit ≈ 4 ms ⇒ ≈248 ms | `C0070h.java:229` (`AT ST 3e`); unit INFERRED |
| `f436o` | written 10/450, **never read** — dead field | `AbstractC0069g.java:37,87,92,117` |
| `f61g` inter-command sleep | always null — dead | `O/a.java:162-166` |

---

## 8. Handler message protocol (reader → `TOYOBD1Activity$j`, `class j`)

`handleMessage` (`TOYOBD1Activity.java:823-903`) dispatches to `e()`, then inline `2`/`20001`,
then `b()`, `d()`, `c()`. Full table (CONFIRMED):

| what | meaning | args / obj | sender | UI action |
|---|---|---|---|---|
| 1 | state change | arg1=state (0..3), arg2=session token | `C0064b.H()` | title/state UI, `state_change` broadcast |
| 2 | 13-byte frame (type-1) | arg1=13, obj=Z.n | `C0072j` | dedupe by type, store, `J2()` |
| 4 | device connected | bundle `device_name` | `C0064b.k()/l()` | toast "connected to …" |
| 5 | toast | bundle `toast` | `C0064b.m/n/o()` | Toast |
| 6 / 7 / 13 | (legacy) progress dialog / dismiss / `f1()` | — | **no sender found in app code** (unused) | dialog |
| 1007 | **connection lost** | arg1=1, arg2=−1, obj=Integer(0) | `C0064b.n()` (§7.1) | stop alarm sound (`C0`), increment disconnect counter `Y.n.U0`, redraw |
| 10000 | comms failure / unknown cmd | arg1=−1, obj=1 | `AbstractC0071i.h()`/`run()`, `C0074l.run()` | (no case → ignored) |
| 10002 | PWD_REQUEST | arg1=1 if `f438q[3]==0` else 0 | `AbstractC0071i.h()` | `PWDRequestIntentResult` broadcast; if 1 → `U0()` reset+reconnect |
| 10003 | PWD_CONFIRMATION | same | `AbstractC0071i.h()` | `PWDConfirmIntentResult` broadcast |
| 10004 | EEPROM config | obj=`X.U` | `C0073k`/`C0074l` op 4 | store config, `DEVICE_CONFIGURATION` broadcast, stop GETCFG poll |
| 10005 | NO_CEL_ASYNC_ID | obj=0 | op 5 | clear CEL UI |
| 10007 | CEL async (op 7) | obj=Z.y | `C0073k`/`C0074l` | CEL handling |
| 10008-10011 | op 8..11 ack | arg1=1, obj=`f438q[3]` | `C0073k`/`C0074l` | broadcast `result` (`outcome_value`) via `d()` |
| 10013/10032/10034/10035 | op 13/32/34/35 ack | arg1=1, obj=`f438q[3]` | `C0073k`/`C0074l` | broadcast `result` |
| 10014 | GET_TEMP | obj=int (`f438q[6]`) | `C0073k` op 14 | water temp UI |
| 10015 | GET_VCC | obj=int (32-bit BE) | `C0073k` op 15 | voltage UI |
| 10033 | FANDATA | obj=int[] | `C0073k` op 33 | fan data |
| 10064 | generic async frame | arg1=1, obj=Z.y | ops 6, 65-77, 83; replay thread `X/N.java:79` | telemetry pipeline |
| 11002 | ELM init complete | arg1=1 | `C0070h.run()` | toast + `f0.b(-1)` → start ELM poll thread |
| 11502 | ELM poll result | obj=Z.y | `C0085x` | telemetry pipeline |
| 20001 | GPS location | obj=Location | activity itself | speed handling |
| 1007 (C0064b.n) | see above | | | |

**Message 1007 detail** (`X/C0064b.java:522-535`, CONFIRMED):
```java
522|    synchronized void n(String str) {
523|        if (this.f397i == 3) {
524|            this.f391c.obtainMessage(1007, 1, -1, 0).sendToTarget();
525|            Message messageObtainMessage = this.f391c.obtainMessage(5, 0, this.f399k);
526|            Bundle bundle = new Bundle();
527|            bundle.putString("toast", this.f398j.getString(M.X0));
...
530|            H(0);
531|            if (this.f400l != 1) {
532|                j(this.f401m, -1);
533|            }
534|        }
535|    }
```
Meaning: "the adapter link dropped while connected" → notify UI, toast, state→0, auto-reconnect
(unless in listen mode). The argument `str` (exception text / "wait_loop_count >= 300") is ignored.

---

## 9. Device type detection per MAC — `B.b(Context, String)`

**Correction**: the method lives in class **`X.B`** (`decompiled/sources/X/B.java`), not package
`B` — `X/C0064b.java:452` calls `B.b(...)` from within package `X`, so it resolves to `X.B`. The
`B/` package directory contains only an unrelated empty `abstract class B` (`B/B.java`, 5 lines).

`X/B.java:36-44` (CONFIRMED):
```java
36|    public static int b(Context context, String str) {
37|        if (g(str, context).booleanValue()) {     // type 3 lookup
38|            return 3;
39|        }
40|        if (f(str, context).booleanValue()) {     // type 4 lookup
41|            return 4;
42|        }
43|        return e(str, context).booleanValue() ? 1 : 0;   // type 1 lookup, else 0
44|    }
```
with `e/f/g` = `d(str, 1|4|3, ctx)` (`X/B.java:77-87`) and `d()` = linear scan of a cached
`List<A>` for `A.f101a.equals(str) && A.f102b == type` (`X/B.java:62-75`). `A` is a tiny POJO:
`String f101a` (address), `int f102b` (type) (`X/A.java:4-11`).

Data source — local SQLite DB `myDatabase.db`, table `OBD1LICENSE`:
- `B.h(ctx)` opens it lazily: `C0068f.S(context, "myDatabase.db", null, 84); f103a = C0068f.P().F();`
  (`X/B.java:89-95`).
- `C0068f.F()` = `SELECT KEYL,TYPE FROM OBD1LICENSE` → list of `A` (`X/C0068f.java:664-684`).
- Table DDL: `CREATE TABLE OBD1LICENSE(KEYL STRING PRIMARY KEY ,TYPE INTEGER )`
  (`X/C0068f.java:2194`).
- Online sync `B.a(Context)` (`X/B.java:23-34, 97-162`): downloads
  `https://chidoken.blogspot.com/2023/12/or.html`, extracts the text between markers
  `"articleBody'><p>3S-GTE NO MORE,"` and `"</p><div"`, splits on `","` into MAC strings, and
  inserts each with **type 1** (`c0068fP.h(strArrJ, 1)`); the inserter `C0068f.W` validates each
  entry has exactly 6 colon-separated 2-char hex groups before `insertOrThrow` (`X/C0068f.java:168-193`).
  Called from the splash screen (`zfapps/toyobd1/UI/SplashScreen2k15.java:172`).
- `B.c(str, ctx)` (`X/B.java:46-60`) = "is this MAC known at all" — used to filter scan results
  (`TOYOBD1Activity.java:264`).

Type values: **0 = unknown → ELM327 (C0070h); 1 = C0072j; 3 = C0073k; 4 = C0074l**; the extra
connect mode `-2` (special UUID) also selects C0074l. The reader type is reported back by
`C0064b.p()` (`C0064b.java:560-572`) and used all over the UI (`f0.p() == 3 || 4` etc.).

---

## 10. Suspected artifacts / anomalies / open questions

1. **`C0070h.d()` `j4 <<= 1`** — suspicious but **real** (DEX: `shl-long/2addr v12, v11` with
   `v11=1`, §5.3). Consequence: broken support check for PIDs 0x21-0x60 (see §5.3). Either an app
   bug or intentional-but-wrong; flagged for the reimplementation to deviate deliberately.
2. **`C0073k` switch nesting** — jadx rendered cases 13/32/34/35 as `break` into odd places; the
   raw-instruction fallback shows they share the `id+10000` message tail with cases 8-11 (verified,
   §4.1). Use the table in §4.1, not the Java control flow.
3. **Double message-4/H(3) in `C0064b.k()`** — jadx block-duplication artifact; DEX has one tail
   block (verified). One connect → one message 4 + one H(3).
4. **`j1` (special/assembly mode) is initialized to 0** (`const/4 v2, 0` — DEX-verified) and never
   written elsewhere. `S0()` uses `j(device, this.j1)` in assembly mode → connect mode 0, for which
   `k()` starts **no reader** (message 4 + H(3) are still sent). Almost certainly a bug; the
   special-device path (`-2`, UUID 00001201, C0074l) appears unreachable in normal UI flow.
5. `f436o` (timeout 450/10) written but never read; `f61g` never set; `f399k` constant −1 —
   dead/vestigial.
6. `R.b` (fuel-trim command) carries `f58d = 666` and can never match a poll id → never sent
   through `C0070h.f()`; likely legacy.
7. `X/N.java` replays recorded frames through the same handler messages (2/10064) with 1333 ms /
   1500 ms pacing — replay mode only, not live protocol.
8. `C0074l`'s unlimited wait (`g(..., false, ...)`) means a wedged SRS device stalls the reader
   thread forever instead of emitting message 10000 — replicate or fix deliberately.

## 11. Quick reference — command → wire bytes (binary readers)

| action | sender chain | template (§1.3) |
|---|---|---|
| read EEPROM config | `C0064b.u()` → `U.g` | `0C 0C 47 45 54 43 46 47 0F 4B DA 63` |
| read temp | `C0064b.v()` → `U.h` | `0C 0C 47 45 54 54 4D 50 76 05 33 9A` |
| read VCC | `C0064b.w()` → `U.i` | `0C 0C 47 45 54 56 43 43 6F BC 8B A4` |
| ping | `C0064b.A()` → `U.l` | `0A 0A 50 49 4E 47 68 ED 95 31` |
| request password | `C0064b.c()` → `U.k` | `0A 0A 52 50 57 52 27 CE 88 B6` |
| confirm password | `C0064b.y(U)` → `U.j` | `0A 0A 52 50 57 43 + pw[32] + crc` |
| CEL on/off | `C0064b.s(bool,U)` → `U.f` | `… 43 45 4C + pw[32] + 4F/2D + crc` |
| set config | `C0064b.B(U)` → `U.m` | `… 53 45 54 43 46 47 + pw[32] + …` |
| set fan / OBD / TC / TS / VF2 / WRN | `C0064b.C/x/E/F/G/D` → `U.n/o/p/q/r/s` | `… 53 45 54 … + pw[32] + flag + crc` |
| assembly test cfg | `C0064b.r(U)` → `U.e` | `… 53 45 54 41 53 53 + pw[32] + …` |

UI triggers (`TOYOBD1Activity` broadcast receiver, lines 956-1025): `DisconnectPlease`→`U0()`,
`Connect_please`→`n2()`, `PWDRequestIntent`→`f0.c()` (RPWR), `PWDConfirmIntent`→`f0.y()`,
`DeviceConfigPlease`→`L0(10)`, `DevicePing`→`f0.A()`, `CELIntent`→`f0.s()`, `PANIC_INTENT`→`f0.z()`
(sets `f462k` panic-flag on the reader, `C0064b.java:641-648`), `FanControl*`→`f0.x/E/F/G/B/C/D`,
`ASSEMBLY_SETUP`→`f0.r()`.

---

## 12. Verification log (DEX cross-checks)

Performed with a throwaway androguard install in
`/home/hermeswebui/.hermes/cache/scratch/verify` against `classes.dex` extracted from
`apk/TOYOBD1_2026-08-21_APKPure.apk` (read-only use of the repo; nothing in the repo was modified
outside `tools/analysis/`):

1. `LX/h;->d(IJ)` — confirmed `shl-long/2addr v12, v11` (j4 <<= 1), `sub-long` (31−j4),
   `shl-long v11, v0, v11` (1L << …), `and-long`. Mask shift is a **long** shift → count mod 64.
2. `LX/k;->a()` (C0073k decode) — raw control flow shows cases 8-11/13/32/34/35 share the
   `id+10000` message tail; 65-77 and 83 all pass through `m()` + `obtainMessage(10064,…)`.
3. `LX/b;->k(...)` (C0064b dispatch) — constants −2/−1/1/2/3/4 confirmed; `B.b` call confirmed;
   single message-4/H(3) tail block.
4. `LX/i;->h()` — UNKNOWN_COMMAND returns 1; PWD messages built as documented.
5. `LX/i$a;->run()` — 2-byte sync (equal bytes), LEN via `d()`, LEN−2 payload, panic-flag 1-byte
   realign.
6. `TOYOBD1Activity.<init>` — `j1` initialized `const/4 v2, 0`.

*(All other claims are from the jadx Java as quoted, with file+line refs.)*
