#!/bin/sh
# Conformance suite: same .lk cases through complete build.
# Paths: 1) VM run  2) compile asm + run  3) compile rust + rustc  4) selfhost asm
set -eu
ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
LUCK=${LUCK:-luck}
CASES="$ROOT/conformance/cases"
TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT
if [ -n "${LUCK_BIN:-}" ]; then LUCK=$LUCK_BIN; fi
fail=0
total=0
for case in "$CASES"/*.lk; do
    name=$(basename "$case" .lk)
    exp_file="$CASES/$name.out"
    [ -f "$exp_file" ] || { echo "FAIL $name: missing .out"; fail=$((fail+1)); continue; }
    expect=$(cat "$exp_file")
    sh_ok=yes; native_ok=yes
    if [ -f "$ROOT/conformance/manifest.tsv" ]; then
        line=$(awk -F '\t' -v n="$name" '$1==n {print $0}' "$ROOT/conformance/manifest.tsv" || true)
        if [ -n "$line" ]; then
            sh_ok=$(printf '%s' "$line" | awk -F '\t' '{print $2}')
            native_ok=$(printf '%s' "$line" | awk -F '\t' '{print $3}')
        fi
    fi
    total=$((total+1))
    check() {
        path=$1; got=$2
        if [ "$got" = "$expect" ]; then
            echo "ok   $name [$path]"
        else
            echo "FAIL $name [$path]: expected [$expect] got [$got]"
            fail=$((fail+1))
        fi
    }
    # 1 VM
    got=$("$LUCK" run "$case" --no-summary 2>&1 || true)
    check vm "$got"
    # 2 compile asm + run
    "$LUCK" compile "$case" -o "$TMP/$name.lasm" >/dev/null 2>&1 || true
    got=$("$LUCK" run "$TMP/$name.lasm" --no-summary 2>&1 || true)
    check asm "$got"
    # 3 rust native
    if [ "$native_ok" = "yes" ]; then
        if "$LUCK" compile "$case" --target rust -o "$TMP/$name.rs" >/dev/null 2>&1 && command -v rustc >/dev/null 2>&1; then
            if rustc -O "$TMP/$name.rs" -o "$TMP/$name.bin" >/dev/null 2>&1; then
                got=$("$TMP/$name.bin" 2>&1 || true)
                check native "$got"
            else
                echo "FAIL $name [native]: rustc failed"; fail=$((fail+1))
            fi
        else
            echo "FAIL $name [native]: compile --target rust failed"; fail=$((fail+1))
        fi
    fi
    # 4 selfhost
    if [ "$sh_ok" = "yes" ]; then
        if "$LUCK" selfhost "$case" -o "$TMP/$name.sh.lasm" >/dev/null 2>&1; then
            got=$("$LUCK" run "$TMP/$name.sh.lasm" --no-summary 2>&1 || true)
            check selfhost "$got"
        else
            echo "FAIL $name [selfhost]: compile failed"; fail=$((fail+1))
        fi
    fi
done
if [ "$fail" -gt 0 ]; then
    echo "conformance: $fail failure(s) across $total cases"
    exit 1
fi
echo "conformance: all $total cases passed (vm/asm/native/selfhost where enabled)"
