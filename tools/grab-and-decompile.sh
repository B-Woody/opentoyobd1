#!/usr/bin/env bash
# Copy TOYOBD1 APK from the laptop to the server and decompile with jadx.
set -euo pipefail
SSHK=/home/hermeswebui/.hermes/keys
PROJ=/opt/data/projects/toyobd1-tui
APK="$PROJ/apk/TOYOBD1_2026-08-21_APKPure.apk"

echo "=== [1/5] scp from laptop ($(date +%H:%M:%S)) ==="
scp -i $SSHK/woody-laptop_access -o UserKnownHostsFile=$SSHK/known_hosts \
  "woody@10.0.0.10:/home/woody/Downloads/TOYOBD1_2026-08-21_APKPure.apk" "$APK"

echo "=== [2/5] sha256 (local then remote) ==="
sha256sum "$APK"
ssh -i $SSHK/woody-laptop_access -o UserKnownHostsFile=$SSHK/known_hosts \
  woody@10.0.0.10 "sha256sum ~/Downloads/TOYOBD1_2026-08-21_APKPure.apk"

echo "=== [3/5] zip info ==="
python3 - "$APK" <<'PYEOF'
import sys, zipfile
z = zipfile.ZipFile(sys.argv[1])
ns = z.namelist()
print(len(ns), "entries")
print("dex:", [x for x in ns if x.endswith(".dex")])
print("manifest:", [x for x in ns if x.endswith("AndroidManifest.xml")])
PYEOF

echo "=== [4/5] jadx decompile ($(date +%H:%M:%S)) ==="
source "$PROJ/tools/env.sh"
cd "$PROJ"
rm -rf decompiled
BAD=""
if jadx --help 2>&1 | grep -q -- "--show-bad-code"; then BAD="--show-bad-code"; fi
jadx -d decompiled -j 8 $BAD "$APK"

echo "=== [5/5] summary ($(date +%H:%M:%S)) ==="
find decompiled -name "*.java" | wc -l
du -sh decompiled
echo "ALL-DONE"
