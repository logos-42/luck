#!/bin/sh
# Build a prebuilt release asset + sha256 for the current platform.
#   ./scripts/release.sh            -> dist/luck-<os>-<arch>.tar.gz (+ .sha256)
#   LUCK_UPLOAD=1 ./scripts/release.sh  -> also upload via gh to tag $LUCK_TAG (default Cargo version)
set -eu
ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$ROOT"
if [ -f "$HOME/.cargo/env" ]; then . "$HOME/.cargo/env"; fi
command -v cargo >/dev/null 2>&1 || { echo "error: cargo not found" >&2; exit 1; }
echo "==> cargo build --release"
cargo build --release
VER=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
TAG=${LUCK_TAG:-v$VER}
OS_RAW=$(uname -s); ARCH_RAW=$(uname -m)
case "$OS_RAW" in Linux) OS=linux ;; Darwin) OS=darwin ;; *) OS=$(printf '%s' "$OS_RAW" | tr 'A-Z' 'a-z') ;; esac
case "$ARCH_RAW" in x86_64|amd64) ARCH=x86_64 ;; aarch64|arm64) ARCH=arm64 ;; *) ARCH=$ARCH_RAW ;; esac
NAME="luck-$OS-$ARCH"
mkdir -p dist
tar -czf "dist/$NAME.tar.gz" -C target/release luck
if command -v sha256sum >/dev/null 2>&1; then
    ( cd dist && sha256sum "$NAME.tar.gz" > "$NAME.tar.gz.sha256" )
else
    ( cd dist && shasum -a 256 "$NAME.tar.gz" > "$NAME.tar.gz.sha256" )
fi
echo "built dist/$NAME.tar.gz"
cat "dist/$NAME.tar.gz.sha256"
if [ "${LUCK_UPLOAD:-0}" = "1" ]; then
    command -v gh >/dev/null 2>&1 || { echo "gh CLI required for upload" >&2; exit 1; }
    gh release view "$TAG" >/dev/null 2>&1 || gh release create "$TAG" --title "Luck $TAG" --notes "Release $TAG"
    gh release upload "$TAG" "dist/$NAME.tar.gz" "dist/$NAME.tar.gz.sha256" --clobber
    echo "uploaded to release $TAG"
fi
