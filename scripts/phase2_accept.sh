#!/bin/sh
# Phase 2 验收（software side）：同一份程序在 VM 模拟器与嵌入式 C 目标
# （定点 Q32.32）上必须输出逐字节相同的样本输出。
#
# 这不是物理实验，也不是硬件在环：C 目标是宿主机上可编译、可运行的
# 「另一个目标」，用来证明控制层程序不依赖 VM 的表示细节。
#
# 用法：./scripts/phase2_accept.sh [programs...]
# 环境变量：LUCK_BIN（默认 ./target/release/luck）、CC（默认 cc）。
set -eu

ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
BIN=${LUCK_BIN:-$ROOT/target/release/luck}
CC=${CC:-cc}
TMP=$(mktemp -d "${TMPDIR:-/tmp}/luck-phase2.XXXXXX")
trap 'rm -rf "$TMP"' EXIT

if [ "$#" -gt 0 ]; then
    PROGRAMS="$*"
else
    PROGRAMS="$ROOT/examples/hw_sim.lk $ROOT/examples/c_target_control.lk"
fi

if ! command -v "$CC" >/dev/null 2>&1; then
    echo "phase2 accept: no C compiler ($CC) found" >&2
    exit 1
fi
command -v "$BIN" >/dev/null 2>&1 || { echo "phase2 accept: missing $BIN" >&2; exit 1; }

fail=0
for prog in $PROGRAMS; do
    name=$(basename "$prog" .lk)
    vm=$("$BIN" run "$prog" --no-summary 2>&1) || {
        echo "FAIL $name: vm run failed: $vm" >&2
        fail=$((fail + 1))
        continue
    }
    if ! "$BIN" compile "$prog" --target c --no-cache -o "$TMP/$name.c" 2>"$TMP/$name.cerr"; then
        echo "FAIL $name: c compile failed: $(head -n 3 "$TMP/$name.cerr")" >&2
        fail=$((fail + 1))
        continue
    fi
    if ! "$CC" -O2 -std=c99 -o "$TMP/$name" "$TMP/$name.c" 2>"$TMP/$name.ccerr"; then
        echo "FAIL $name: cc failed: $(head -n 3 "$TMP/$name.ccerr")" >&2
        fail=$((fail + 1))
        continue
    fi
    c_out=$("$TMP/$name" 2>&1) || {
        echo "FAIL $name: c target exited non-zero: $c_out" >&2
        fail=$((fail + 1))
        continue
    }
    if [ "$vm" = "$c_out" ]; then
        echo "ok   $name [vm == c-target]"
    else
        echo "FAIL $name: outputs differ" >&2
        printf '  vm: %s\n  c : %s\n' "$vm" "$c_out" >&2
        fail=$((fail + 1))
    fi
done

if [ "$fail" -ne 0 ]; then
    echo "phase2 accept: $fail failure(s)" >&2
    exit 1
fi
echo "phase2 accept: hw_sim contract reproduced on the embedded C target"
