#!/bin/sh
# Linux-only smoke test for the kernel sandbox wrapper (Landlock+uid+seccomp).
set -eu
ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
PY=${LUCK_SANDBOX_PYTHON:-python3}
WRAP="$ROOT/scripts/luck-sandbox-worker.py"
[ "$(uname -s)" = "Linux" ] || { echo "skip sandbox smoke: not Linux"; exit 0; }
[ "$(id -u)" = "0" ] || { echo "skip sandbox smoke: needs root to drop to uid 65534"; exit 0; }
SBX=$(mktemp -d)
trap 'rm -rf "$SBX"' EXIT
chown 65534:65534 "$SBX" 2>/dev/null || true
chmod 700 "$SBX"
echo allowed > "$SBX/allowed.txt"
fail=0
if "$PY" "$WRAP" /usr/bin/cat "$SBX" /etc/hostname >/dev/null 2>"$SBX/err1"; then
    echo "FAIL: read /etc/hostname was allowed"; fail=$((fail+1))
else
    echo "ok: read /etc/hostname denied"
fi
if "$PY" "$WRAP" /usr/bin/cat "$SBX" "$SBX/allowed.txt" >/dev/null 2>&1; then
    echo "ok: sandbox file readable"
else
    echo "FAIL: sandbox file unreadable"; fail=$((fail+1))
fi
if "$PY" "$WRAP" /usr/bin/touch "$SBX" /tmp/luck_sbx_escape_$$ >/dev/null 2>&1; then
    echo "FAIL: write /tmp was allowed"; fail=$((fail+1))
else
    echo "ok: write /tmp denied"
fi
if "$PY" "$WRAP" /usr/bin/python3 "$SBX" -c "import socket; socket.socket()" >/dev/null 2>&1; then
    echo "FAIL: socket() allowed"; fail=$((fail+1))
else
    echo "ok: socket() denied by seccomp"
fi
[ "$fail" = "0" ] || { echo "sandbox smoke failed: $fail"; exit 1; }
echo "sandbox smoke: ok"
