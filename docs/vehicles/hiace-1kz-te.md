# Toyota HiAce 1KZ-TE (ECD diesel): service-manual reference

Notes for running OpenTOYOBD1 on a 1KZ-TE HiAce (KZH10#/11#/12# series,
Y- emissions prefix, built Aug 1993 to Jul 1995), taken from Toyota's own
Japanese service literature. All three are on Toyota's H100 HiAce service
CD-ROM; publication numbers are printed on each book's cover.

| Pub. no. | Title (Japanese) | Date | Used for |
| --- | --- | --- | --- |
| **62582** | HiAce Repair Manual Supplement (ハイエース 修理書/追補版) | Aug 1993 | Fault codes, test mode, ECU pinout and voltages, sensor specs, ECU data list: chapter 2 "1KZ-TE engine", section "ECD system", pp. 2-25 to 2-53 |
| **67402-01** | HiAce Wiring Diagrams (ハイエース 配線図集) | Sep 1993 | Diagnosis connector pinout and wire colours: p. 3A-12 "Engine control (1KZ-TE)" |
| **61427** | HiAce New Model Guide (ハイエース 新型車解説書) | Aug 1993 | VF terminal behaviour, test mode: chapter 2 "1KZ-TE engine", pp. 2-31 to 2-44 |

62582 covers E-RZH100G/101G, Y-KZH100G/106G/106W/110G/116G/120G/126G,
Z-RZH102V/112V/112K/124B, T-RZH133S and U-LH103V–129S series.

Page numbers are the printed manual pages, so you can check anything here
against the scans. Values were read off the page images, not from OCR alone.
Later (KD-, Aug 1995 on) and earlier vans may differ.

## Configuration

```toml
[vehicle]
description = "HiAce KZH106G 1KZ-TE"
ecu = "ecd_diesel"    # 1KZ-TE fault codes + correction-flag labels
```

`ecu = "ecd_diesel"` changes two things:

- **Fault codes** use the 1KZ-TE table below. The petrol tables give wrong
  meanings for 13, 14 and 32, and have nothing for 39.
- **BS1** is shown as the ECD correction flags (intake throttle, EGR, glow
  relay) instead of petrol enrichment/knock/closed-loop flags. **BS2** keeps
  STA/IDL/A/C/NSW/DIAG and hides the O2 rich/lean flags, which a diesel
  doesn't have.

It does not change any gauge scaling (see [Open questions](#open-questions)).

## Diagnosis connector

At the **front passenger's feet** (pub. 62582 p. 0-7), black connector, part **A219** (pub. 67402-01 p. 3A-12). The lid labels the data pin **VF1**:

| Pin | Name | Wire colour | Engine computer pin |
| --- | --- | --- | --- |
| 2 | W (check engine lamp) | green-red | A-8 |
| 3 | **E1** (ground) | brown | C-24 |
| 8 | **TE1** | blue-yellow | B-7 |
| 9 | **TE2** | blue-white | B-15 |
| 12 | **+B** (battery) | black-red | — |
| 13 | **VF1** (data out) | yellow-green | B-8 (VF) |

TE1, TE2, VF and E1 run through inline connector DA10 (its pins 4, 5, 10, 11)
on the way to the computer. Toyota warns that jumping the wrong pair can damage
the system, so check the labels on the connector lid.

**VF behaviour** (pub. 61427 p. 2-43; pub. 62582 p. 2-51):

| TE1–E1 | TE2–E1 | Check engine lamp | VF |
| --- | --- | --- | --- |
| open | open | normal warning | 0 V |
| open | jumped | test-mode warning | **RAM value output** |
| jumped | open | flashes codes | 4.3–5.7 V = no faults, 0–1 V = fault stored |
| jumped | jumped | flashes test-mode codes | **RAM value output** |

The live data stream only appears with **TE2–E1 jumped before the ignition is
switched on**. Jumping TE1–E1 with the ignition on and measuring VF is a quick
way to check the VF wire before connecting a reader.

## Fault codes (normal mode, pub. 62582 p. 2-31)

| Code | Circuit [computer pins] | Sets when |
| --- | --- | --- |
| 12 | Crank position sensor [TDC+, TDC−] | above 400 rpm, no crank-angle signal |
| 13 | Pump speed sensor [NE+, NE−] | above 680 rpm, STA off, no NE ≥ 0.5 s; or no NE for 2 s after STA |
| 14 | Injection timing control [TCV] | coolant ≥ 45 °C, +B ≥ 11 V, feedback active: ≥ 7° CA off target for 5 s |
| 22 | Coolant temp sensor [THW, E2] | circuit short ≥ 0.5 s |
| 24 | Intake air temp sensor [THA, E2] | short/open ≥ 0.5 s |
| 32 | Correction resistor [VRP, VRT, E2] | short/open ≥ 0.5 s |
| 35 | Turbo pressure sensor [PIM, VC, E2] | ≥ 2400 rpm and ≥ ~52 % accelerator: boost signal abnormally low/high ≥ 2 s |
| 39 | Fuel temp sensor [THF, E2] | short/open |
| 41 | Throttle position sensor [IDL, VA, VC, E2] | short/open |
| 42 | Vehicle speed sensor [SP1] | M/T 2400–4000 rpm, ≥ 52 % accel, coolant ≥ 60 °C; A/T > 2800 rpm not in P/N: 0 km/h for 8 s |
| 43 | Starter signal [STA] | > 1200 rpm with STA on ≥ 10 s |

Test mode (pub. 62582 p. 2-36) adds code **51** (switch signals: A/C on or IDL off while
reading codes), tightens 12/13 to pulse counts (2 TDC per 2 revs, 14 NE per
half rev), and catches opens on 22/24/32/39/41 on a single detection. Codes
43 and 51 aren't stored. Clear codes by removing the **ECU-B fuse (15 A) for
60 s or more** with the ignition off.

## Engine computer data (pub. 62582 p. 2-53)

This is what Toyota's handheld Diagnosis Reader (09991-50100, IC card "Engine
3", engine system code `2F0`) shows as "Engine ECU data", the same RAM values
the computer sends on VF. Reference values only, which Toyota says vary with
conditions and vehicle age:

| Item | Meaning | Condition | Reference |
| --- | --- | --- | --- |
| QAG | injection quantity (duration) | idle / 2000 rpm / 3000 rpm, no load | 104–107 / 95–100 / 87–92 °CA |
| ACA | injection timing | idle / 2000 / 3000 rpm, no load | 12–16 / 16–21 / 20–25 °CA |
| NE | engine speed | steady rpm | no large fluctuation |
| PIM | boost, absolute | key on / idle / 2000 / 3000 rpm (warm, no load) | 740–760 / 730–750 / 780–820 / 800–840 mmHg |
| THW | coolant temp | fully warm | 80–95 °C |
| VTA | accelerator | released / floored | ≤ 1.0 V (≤ 4°) / ≥ 2.5 V (≥ 60°) |
| SPD | vehicle speed | driving | matches speedometer |
| THF | fuel temp | fully warm | 40–80 °C |

Toyota notes the reader shows QAG at half its value (double it), and that QAG
and ACA are measured from an internal reference, not from TDC.

Bit fields on the same page:

- **Correction flags:** 1 = intake throttle S/TH2, 2 = EGR, 3 = unused,
  4 = glow plug relay.
- **Switch conditions:** 1 = STA, 2 = IDL, 3 = A/C, 4 = NSW, 5–7 = unused,
  8 = DIAG.

The switch-condition layout matches the app's BS2 bits exactly (bit 0 = STA
… bit 7 = TE/DIAG). The correction flags are what `ecu = "ecd_diesel"` shows
for BS1.

## Sensor checks (pub. 62582 pp. 2-41 to 2-46)

| Part | Test | Spec |
| --- | --- | --- |
| Turbo pressure sensor | VC–E1, key on | 4.5–5.5 V |
| | PIM–E1 at 300 mmHg vacuum / atmospheric / +1 kg/cm² | 0.2–0.9 / 1.3–1.9 / 4.0–4.6 V |
| Throttle position sensor | VA–E1 closed / open (computer side) | 0.1–0.8 / 3.2–4.9 V |
| Coolant temp sensor | resistance at 20 °C / 80 °C | 2–3 kΩ / 0.2–0.4 kΩ |
| Intake air temp sensor | resistance at 20 °C | 2–3 kΩ |
| Fuel temp sensor | resistance at 20 °C | 2.2–2.7 kΩ |
| Pump speed sensor | NE+–NE− | 205–255 Ω |
| Crank position sensor | TDC+–TDC−, cold / hot | 19–32 Ω / 24–37 Ω |
| Spill valve | SPV–+B | 1–2 Ω |
| Timer control valve | +B–TCV | 10–14 Ω |

## Open questions

These need a real capture before any code changes:

- **Which type-1 frame byte carries which ECD value, and at what scale.** The
  data list above suggests the petrol-named slots carry QAG (injector slot),
  ACA (ignition slot), NE (RPM), PIM (VAF slot), THW, VTA, SPD and possibly
  THF. RPM (×25 → 700 at idle in the test capture) is plausible. The
  "VAF" byte in the capture (70) gives ~68 kPa with `map_turbo`, against
  Toyota's ~98 kPa absolute at idle, so the boost scale or slot needs
  checking. The reference table gives calibration targets at idle, 2000
  and 3000 rpm.
- **A/C bit polarity.** The app treats BS2 bit 2 *clear* as A/C on (matching
  the Android app), so the parked-van capture (BS2 = `0x8A`) displays A/C ON.
  The manual doesn't give the polarity; check with the A/C off and then on.
