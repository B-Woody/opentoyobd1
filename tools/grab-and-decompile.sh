#!/usr/bin/env bash
# Optional private interoperability research. A normal build does not need an APK.
set -euo pipefail
if [[ $# != 1 || ! -f ${1:-} ]]; then
    printf 'Usage: %s /path/to/your/local.apk\n' "$0" >&2
    exit 2
fi
source "$(dirname -- "${BASH_SOURCE[0]}")/env.sh"
command -v jadx >/dev/null || { printf 'jadx not found\n' >&2; exit 1; }
out="$PROJECT/decompiled"
# Never fetch from someone else's laptop or erase an existing analysis tree.
mkdir -- "$out" || { printf 'Use a checkout without an existing decompiled/ directory.\n' >&2; exit 1; }
sha256sum -- "$1"
jadx -d "$out" -j 8 "$(realpath -- "$1")"
