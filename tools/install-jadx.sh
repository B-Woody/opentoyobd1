#!/usr/bin/env bash
# Install Temurin JRE + jadx into ./tools — no root required.
set -euo pipefail
TOOLS="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)"
mkdir -p "$TOOLS"
cd "$TOOLS"

if [ ! -x "$TOOLS/jdk/bin/java" ]; then
  echo "[jdk] downloading Temurin 21 JRE ..."
  curl -sSL -o jdk.tar.gz "https://api.adoptium.net/v3/binary/latest/21/ga/linux/x64/jre/hotspot/normal/eclipse?project=jdk"
  rm -rf jdk jdk.tmp && mkdir jdk.tmp
  tar -xzf jdk.tar.gz -C jdk.tmp --strip-components=1
  mv jdk.tmp jdk && rm -f jdk.tar.gz
fi
echo "[jdk] $("$TOOLS/jdk/bin/java" -version 2>&1 | head -1)"

if [ ! -x "$TOOLS/jadx/bin/jadx" ]; then
  echo "[jadx] resolving latest release ..."
  URL=$(python3 - <<'PYEOF'
import json, urllib.request
req = urllib.request.Request("https://api.github.com/repos/skylot/jadx/releases/latest",
                             headers={"User-Agent": "curl/8"})
rel = json.load(urllib.request.urlopen(req))
for a in rel["assets"]:
    n = a["name"]
    if n.startswith("jadx-") and n.endswith(".zip") and "gui" not in n:
        print(a["browser_download_url"]); break
else:
    raise SystemExit("no jadx zip found in release " + rel.get("tag_name", "?"))
PYEOF
)
  echo "[jadx] downloading $URL"
  curl -sSL -o jadx.zip "$URL"
  rm -rf jadx jadx.tmp && mkdir jadx.tmp
  python3 -m zipfile -e jadx.zip jadx.tmp/
  if [ -x jadx.tmp/bin/jadx ]; then
    mv jadx.tmp jadx
  else
    sub=$(find jadx.tmp -maxdepth 3 -type f -name jadx | head -1)
    subdir=$(dirname "$(dirname "$sub")")
    mv "$subdir" jadx && rm -rf jadx.tmp
  fi
  chmod +x jadx/bin/* 2>/dev/null || true
  rm -f jadx.zip
fi
JAVA_HOME="$TOOLS/jdk" "$TOOLS/jadx/bin/jadx" --version || true
echo "[done] jadx at $TOOLS/jadx/bin/jadx"
