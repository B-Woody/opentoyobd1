# Source from Bash to use optional checkout-local toolchains. With no local
# installation, leave the user's normal Rust/Java homes and PATH alone.
PROJECT="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd -P)" || return 1
export PROJECT
if [[ -x "$PROJECT/tools/cargo/bin/cargo" ]]; then
    export RUSTUP_HOME="$PROJECT/tools/rustup" CARGO_HOME="$PROJECT/tools/cargo"
    export PATH="$CARGO_HOME/bin:$PATH"
fi
if [[ -x "$PROJECT/tools/jdk/bin/java" ]]; then
    export JAVA_HOME="$PROJECT/tools/jdk" PATH="$PROJECT/tools/jdk/bin:$PATH"
fi
if [[ -x "$PROJECT/tools/jadx/bin/jadx" ]]; then
    export PATH="$PROJECT/tools/jadx/bin:$PATH"
fi
