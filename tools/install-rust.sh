#!/usr/bin/env bash
# Install rustup + stable toolchain into ./tools — no root required.
set -euo pipefail
TOOLS="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)"
export RUSTUP_HOME="$TOOLS/rustup"
export CARGO_HOME="$TOOLS/cargo"
mkdir -p "$RUSTUP_HOME" "$CARGO_HOME"

if [ ! -x "$CARGO_HOME/bin/rustup" ]; then
  echo "[rust] installing rustup + stable ..."
  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --no-modify-path --profile default --default-toolchain stable
fi
"$CARGO_HOME/bin/rustup" component add clippy rustfmt || true
echo "[rust] $("$CARGO_HOME/bin/rustc" --version)"
echo "[rust] $("$CARGO_HOME/bin/cargo" --version)"
command -v cc gcc clang 2>/dev/null || echo "[note] no C compiler found (pure-Rust deps only)"
echo "[done] cargo at $CARGO_HOME/bin"
