#!/bin/sh
# Luck curl installer: downloads the repo tarball, builds in release mode,
# installs `luck` and the `lk` symlink into a user-writable bin directory.
#
# Usage:
#   curl -fsSL https://raw.githubusercontent.com/logos-42/luck/master/scripts/install.sh | sh
#   curl -fsSL ... | LUCK_INSTALL_DIR=$HOME/.local/bin sh
#
# Environment:
#   LUCK_REF          branch/tag/commit (default: master)
#   LUCK_REPO_URL     git repo URL (default: https://github.com/logos-42/luck)
#   LUCK_TARBALL_URL  exact tarball URL override (e.g. file:///tmp/luck.tar.gz)
#   LUCK_INSTALL_DIR  destination directory (default: /usr/local/bin if writable, else ~/.local/bin)
#   LUCK_NO_PATH_EDIT set to 1 to skip shell rc PATH updates
set -eu

REPO_URL=${LUCK_REPO_URL:-https://github.com/logos-42/luck}
REF=${LUCK_REF:-master}
if [ -n "${LUCK_TARBALL_URL:-}" ]; then
    URL=$LUCK_TARBALL_URL
else
    URL="$REPO_URL/archive/refs/heads/$REF.tar.gz"
fi

say() { printf '%s\n' "==> $*"; }
die() { printf '%s\n' "error: $*" >&2; exit 1; }

have() { command -v "$1" >/dev/null 2>&1; }
if have curl; then
    FETCH="curl -fsSL"
elif have wget; then
    FETCH="wget -qO-"
else
    die "curl or wget is required"
fi
have tar || die "tar is required"

TMP=$(mktemp -d 2>/dev/null || mktemp -d -t luck-install)
cleanup() { rm -rf "$TMP"; }
trap cleanup EXIT INT TERM

download() {
    if [ "$FETCH" = "curl -fsSL" ]; then
        curl -fsSL --connect-timeout 20 "$1" -o "$TMP/luck.tar.gz"
    else
        wget -qO "$TMP/luck.tar.gz" "$1"
    fi
}
say "Downloading Luck ($URL)"
if ! download "$URL"; then
    REST=${REPO_URL#https://github.com/}
    REST=${REST%.git}
    if [ -n "${REST:-}" ] && [ "$REST" != "$REPO_URL" ] && [ -z "${LUCK_TARBALL_URL:-}" ]; then
        ALT="https://codeload.github.com/$REST/tar.gz/$REF"
        say "Retrying via $ALT"
        download "$ALT" || die "download failed: $URL and $ALT"
    else
        die "download failed: $URL"
    fi
fi
tar -xzf "$TMP/luck.tar.gz" -C "$TMP" || die "extract failed"
SRC=$(find "$TMP" -maxdepth 1 -mindepth 1 -type d | head -n 1)
[ -n "$SRC" ] && [ -f "$SRC/Cargo.toml" ] || die "unexpected archive layout"

# Ensure a Rust toolchain is available (auto-install rustup if missing).
if ! have cargo; then
    if [ -f "$HOME/.cargo/env" ]; then
        # shellcheck disable=SC1090
        . "$HOME/.cargo/env"
    fi
fi
if ! have cargo; then
    say "Rust toolchain not found; installing minimal rustup toolchain"
    if ! have curl; then die "curl is needed to install Rust"; fi
    curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal
    # shellcheck disable=SC1090
    . "$HOME/.cargo/env"
fi
have cargo || die "cargo not available after rustup setup"
have rustc || die "rustc not available after rustup setup"

say "Building luck in release mode (cargo build --release)"
( cd "$SRC" && cargo build --release ) || die "cargo build failed"

BIN="$SRC/target/release/luck"
[ -x "$BIN" ] || die "build produced no binary"

# Choose install directory.
if [ -z "${LUCK_INSTALL_DIR:-}" ]; then
    if [ -d /usr/local/bin ] && [ -w /usr/local/bin ]; then
        LUCK_INSTALL_DIR=/usr/local/bin
    else
        LUCK_INSTALL_DIR="$HOME/.local/bin"
    fi
fi
mkdir -p "$LUCK_INSTALL_DIR" || die "cannot create $LUCK_INSTALL_DIR"
install -m 0755 "$BIN" "$LUCK_INSTALL_DIR/luck" || die "install failed"
ln -sf luck "$LUCK_INSTALL_DIR/lk" || true
say "Installed: $LUCK_INSTALL_DIR/luck (alias: lk)"
"$LUCK_INSTALL_DIR/luck" --version

# Add the install directory to PATH automatically if needed.
case ":$PATH:" in
    *":$LUCK_INSTALL_DIR:"*) ;;
    *)
        if [ "${LUCK_NO_PATH_EDIT:-0}" != "1" ]; then
            LINE="export PATH=\"$LUCK_INSTALL_DIR:\$PATH\""
            for rc in "$HOME/.profile" "$HOME/.bashrc" "$HOME/.zshrc"; do
                if [ -f "$rc" ] && ! grep -q "LUCK_INSTALL_PATH" "$rc" 2>/dev/null; then
                    printf '\n# LUCK_INSTALL_PATH\n%s\n' "$LINE" >> "$rc" || true
                fi
            done
            say "Added $LUCK_INSTALL_DIR to PATH in shell rc files (open a new shell to use it)"
        fi
        ;;
esac

say "Try it:  luck --help"
say "Compile native:  luck compile examples/selfhost/luckc.luck --target rust -o /tmp/luckc.rs && rustc -O /tmp/luckc.rs -o /tmp/luckc"
