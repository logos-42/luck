#!/bin/sh
# Luck curl installer.
#   1) try a prebuilt release asset (luck-<os>-<arch>.tar.gz + .sha256)
#   2) fall back to downloading the repo tarball and building with cargo
# Installs `luck` and the `lk` symlink into a user-writable bin directory.
#
# Environment:
#   LUCK_REF          branch/tag/commit for source build (default: master)
#   LUCK_RELEASE_TAG  release tag for prebuilt download (default: latest)
#   LUCK_REPO_URL     git repo URL (default: https://github.com/logos-42/luck)
#   LUCK_TARBALL_URL  exact source tarball URL override (skips prebuilt)
#   LUCK_TARBALL_SHA256  optional expected sha256 of source tarball
#   LUCK_FROM_SOURCE=1   skip prebuilt download, always build from source
#   LUCK_INSTALL_DIR  destination (default: /usr/local/bin if writable else ~/.local/bin)
#   LUCK_NO_PATH_EDIT=1  skip shell rc PATH updates
set -eu

REPO_URL=${LUCK_REPO_URL:-https://github.com/logos-42/luck}
REF=${LUCK_REF:-master}

say() { printf '%s\n' "==> $*"; }
die() { printf '%s\n' "error: $*" >&2; exit 1; }
have() { command -v "$1" >/dev/null 2>&1; }

if have curl; then FETCH=curl; elif have wget; then FETCH=wget; else die "curl or wget is required"; fi
have tar || die "tar is required"

TMP=$(mktemp -d 2>/dev/null || mktemp -d -t luck-install)
cleanup() { rm -rf "$TMP"; }
trap cleanup EXIT INT TERM

# Choose install directory early.
if [ -z "${LUCK_INSTALL_DIR:-}" ]; then
    if [ -d /usr/local/bin ] && [ -w /usr/local/bin ]; then
        LUCK_INSTALL_DIR=/usr/local/bin
    else
        LUCK_INSTALL_DIR="$HOME/.local/bin"
    fi
fi
mkdir -p "$LUCK_INSTALL_DIR" || die "cannot create $LUCK_INSTALL_DIR"

finish_install() {
    BIN_PATH=$1
    install -m 0755 "$BIN_PATH" "$LUCK_INSTALL_DIR/luck" || die "install failed"
    ln -sf luck "$LUCK_INSTALL_DIR/lk" || true
    say "Installed: $LUCK_INSTALL_DIR/luck (alias: lk)"
    "$LUCK_INSTALL_DIR/luck" --version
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
    say "Self-host compile (.lk -> asm, no rustc):  luck selfhost examples/selfhost/t_add.lk -o /tmp/t_add.lasm"
    exit 0
}

download() {
    if [ "$FETCH" = "curl" ]; then
        curl -fsSL --connect-timeout 20 "$1" -o "$2"
    else
        wget -qO "$2" "$1"
    fi
}

sha256_of() {
    if have sha256sum; then sha256sum "$1" | awk '{print $1}'
    elif have shasum; then shasum -a 256 "$1" | awk '{print $1}'
    else return 1; fi
}

# ---- 1) Prebuilt release asset ----
if [ "${LUCK_FROM_SOURCE:-0}" != "1" ] && [ -z "${LUCK_TARBALL_URL:-}" ]; then
    OS_RAW=$(uname -s 2>/dev/null || echo unknown)
    ARCH_RAW=$(uname -m 2>/dev/null || echo unknown)
    case "$OS_RAW" in Linux) OS=linux ;; Darwin) OS=darwin ;; *) OS=other ;; esac
    case "$ARCH_RAW" in x86_64|amd64) ARCH=x86_64 ;; aarch64|arm64) ARCH=arm64 ;; *) ARCH=other ;; esac
    if [ "$OS" != "other" ] && [ "$ARCH" != "other" ]; then
        TAG=${LUCK_RELEASE_TAG:-latest}
        BASE="$REPO_URL/releases"
        if [ "$TAG" = "latest" ]; then BASE="$BASE/latest/download"; else BASE="$BASE/download/$TAG"; fi
        ASSET="luck-$OS-$ARCH.tar.gz"
        say "Checking prebuilt release asset ($ASSET)"
        if download "$BASE/$ASSET" "$TMP/$ASSET" 2>/dev/null; then
            if download "$BASE/$ASSET.sha256" "$TMP/$ASSET.sha256" 2>/dev/null; then
                WANT=$(awk '{print $1}' "$TMP/$ASSET.sha256" | head -n 1)
                GOT=$(sha256_of "$TMP/$ASSET" || true)
                if [ -n "$WANT" ] && [ "$WANT" = "$GOT" ]; then
                    say "Checksum verified for $ASSET"
                else
                    say "Checksum mismatch for $ASSET; falling back to source build"
                    rm -f "$TMP/$ASSET"
                fi
            else
                say "No checksum file for $ASSET; falling back to source build"
                rm -f "$TMP/$ASSET"
            fi
        fi
        if [ -f "$TMP/$ASSET" ]; then
            mkdir -p "$TMP/prebuilt"
            if tar -xzf "$TMP/$ASSET" -C "$TMP/prebuilt" 2>/dev/null; then
                PB=$(find "$TMP/prebuilt" -type f -name luck | head -n 1)
                if [ -n "$PB" ] && [ -x "$PB" ]; then
                    say "Using prebuilt binary $ASSET"
                    finish_install "$PB"
                fi
            fi
            say "Prebuilt archive unusable; falling back to source build"
        fi
    fi
fi

# ---- 2) Source build ----
if [ -n "${LUCK_TARBALL_URL:-}" ]; then
    URL=$LUCK_TARBALL_URL
else
    URL="$REPO_URL/archive/refs/heads/$REF.tar.gz"
fi
say "Downloading Luck source ($URL)"
if ! download "$URL" "$TMP/luck.tar.gz"; then
    REST=${REPO_URL#https://github.com/}
    REST=${REST%.git}
    if [ -n "${REST:-}" ] && [ "$REST" != "$REPO_URL" ] && [ -z "${LUCK_TARBALL_URL:-}" ]; then
        ALT="https://codeload.github.com/$REST/tar.gz/$REF"
        say "Retrying via $ALT"
        download "$ALT" "$TMP/luck.tar.gz" || die "download failed: $URL and $ALT"
    else
        die "download failed: $URL"
    fi
fi
if [ -n "${LUCK_TARBALL_SHA256:-}" ]; then
    GOT=$(sha256_of "$TMP/luck.tar.gz" || true)
    [ "$GOT" = "$LUCK_TARBALL_SHA256" ] || die "source tarball sha256 mismatch (got $GOT)"
    say "Source tarball checksum verified"
fi
tar -xzf "$TMP/luck.tar.gz" -C "$TMP" || die "extract failed"
SRC=$(find "$TMP" -maxdepth 1 -mindepth 1 -type d | head -n 1)
[ -n "$SRC" ] && [ -f "$SRC/Cargo.toml" ] || die "unexpected archive layout"

if ! have cargo; then
    if [ -f "$HOME/.cargo/env" ]; then . "$HOME/.cargo/env"; fi
fi
if ! have cargo; then
    say "Rust toolchain not found; installing minimal rustup toolchain"
    have curl || die "curl is needed to install Rust"
    curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal
    . "$HOME/.cargo/env"
fi
have cargo || die "cargo not available after rustup setup"
have rustc || die "rustc not available after rustup setup"

say "Building luck in release mode (cargo build --release)"
( cd "$SRC" && cargo build --release ) || die "cargo build failed"
BIN="$SRC/target/release/luck"
[ -x "$BIN" ] || die "build produced no binary"
finish_install "$BIN"
