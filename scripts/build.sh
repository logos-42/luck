#!/bin/sh
# Build Luck from a local checkout.
#   ./scripts/build.sh                 # cargo build --release
#   LUCK_BUILD_TESTS=1 ./scripts/build.sh   # also run cargo test
#   LUCK_BUILD_INSTALL=1 ./scripts/build.sh # also install to LUCK_INSTALL_DIR
set -eu

ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$ROOT"

if [ -f "$HOME/.cargo/env" ]; then
    # shellcheck disable=SC1090
    . "$HOME/.cargo/env"
fi
command -v cargo >/dev/null 2>&1 || { echo "error: cargo not found; install Rust from https://rustup.rs" >&2; exit 1; }

echo "==> cargo build --release"
cargo build --release
if [ "${LUCK_BUILD_TESTS:-0}" = "1" ]; then
    echo "==> cargo test"
    cargo test
fi

BIN="$ROOT/target/release/luck"
"$BIN" --version

if [ "${LUCK_BUILD_INSTALL:-0}" = "1" ]; then
    if [ -n "${LUCK_INSTALL_DIR:-}" ]; then
        DEST=$LUCK_INSTALL_DIR
    elif [ -w /usr/local/bin ]; then
        DEST=/usr/local/bin
    else
        DEST="$HOME/.local/bin"
    fi
    mkdir -p "$DEST"
    install -m 0755 "$BIN" "$DEST/luck"
    ln -sf luck "$DEST/lk" || true
    echo "Installed $DEST/luck (alias lk)"
fi

echo "Built: $BIN"
