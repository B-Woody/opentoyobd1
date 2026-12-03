#!/usr/bin/env python3
"""Resolve obfuscated X/M.java string-resource fields to their actual text.

Joins: X/M.java (field -> numeric id) + zfapps/toyobd1/R.java (id -> real name)
      + res/values/strings.xml (name -> value)
"""
import re, sys, xml.etree.ElementTree as ET

from pathlib import Path

BASE = Path(__file__).resolve().parents[2] / "decompiled"
SRC = BASE / "sources"
RES = BASE / "resources/res/values/strings.xml"

# 1. X/M.java field -> id
m_ids = {}
with open(f"{SRC}/X/M.java") as f:
    for line in f:
        m = re.match(r"\s*public static int (\S+) = (\d+);", line)
        if m:
            m_ids[m.group(1)] = int(m.group(2))

# 2. R.java id -> name (only the 'string' inner class)
r_names = {}
cur = None
with open(f"{SRC}/zfapps/toyobd1/R.java") as f:
    for line in f:
        if re.match(r"\s*public static final class string", line):
            cur = "string"
            continue
        if re.match(r"\s*public static final class ", line):
            cur = None
            continue
        m = re.match(r"\s*public static final int (\w+) = (0x[0-9a-fA-F]+);", line)
        if m and cur == "string":
            r_names[int(m.group(2), 16)] = m.group(1)

# 3. strings.xml name -> value
root = ET.parse(RES).getroot()
str_vals = {}
for el in root:
    if el.tag == "string":
        str_vals[el.get("name")] = (el.text or "").replace("\n", "\\n")

def resolve(field):
    i = m_ids.get(field)
    if i is None:
        return f"<no such M field {field}>"
    name = r_names.get(i)
    val = str_vals.get(name)
    return f"M.{field} (0x{i:08x}) -> R.string.{name} = {val!r}"

fields = sys.argv[1:]
for fld in fields:
    print(resolve(fld))
