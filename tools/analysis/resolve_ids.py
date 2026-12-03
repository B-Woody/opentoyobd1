#!/usr/bin/env python3
"""Resolve X/I.java (view id) or X/M.java (string) obfuscated fields using public.xml."""
import re, sys, xml.etree.ElementTree as ET

from pathlib import Path

BASE = Path(__file__).resolve().parents[2] / "decompiled"
SRC = BASE / "sources"
PUB = BASE / "resources/res/values/public.xml"

# public.xml: id hex -> (type, name)
pub = {}
root = ET.parse(PUB).getroot()
for el in root:
    if el.tag == "public":
        pub[int(el.get("id"), 16)] = (el.get("type"), el.get("name"))

def load(cls):
    d = {}
    with open(f"{SRC}/X/{cls}.java") as f:
        for line in f:
            m = re.match(r"\s*public static int (\S+) = (\d+);", line)
            if m:
                d[m.group(1)] = int(m.group(2))
    return d

I = load("I"); M = load("M")
mode = sys.argv[1]
for fld in sys.argv[2:]:
    d = I if mode == "I" else M
    i = d.get(fld)
    if i is None:
        print(f"{mode}.{fld}: NOT FOUND")
        continue
    t, n = pub.get(i, ("?", "?"))
    print(f"{mode}.{fld} (0x{i:08x}) -> {t}/{n}")
