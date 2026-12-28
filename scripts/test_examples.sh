#!/usr/bin/env bash
# 全量示例回归：每个 examples/**/*.lk 经 VM 运行，*.asm 经 run。
# 自举示例（selfhost/luckc.lk, selfhost/sandbox_inside.lk）需要 LUCK_SRC/LUCK_OUT；
# 并校验 luckc 两次编译字节相同（不动点）。
#
# 用法：./scripts/test_examples.sh [binary]
# 环境变量：LUCK_BIN 指定二进制（默认 ./target/release/luck）；
#           LUCK_KEEP_TEMP=1 保留临时目录（方便调试）。
set -u

cd "$(dirname "$0")/.." || exit 1

BIN="${LUCK_BIN:-./target/release/luck}"
if [ ! -x "$BIN" ]; then
    echo "==> building $BIN" >&2
    cargo build --release || exit 1
fi

TMP="$(mktemp -d "${TMPDIR:-/tmp}/luck-examples.XXXXXX")"
if [ "${LUCK_KEEP_TEMP:-0}" = "1" ]; then
    echo "==> temp dir: $TMP" >&2
else
    trap 'rm -rf "$TMP"' EXIT
fi

pass=0
fail=0
failed=()

ok() { pass=$((pass + 1)); }

bad() {
    fail=$((fail + 1))
    failed+=("$1")
}

# run_case <name> <cmd...>：退出码为 0 即通过；失败时打印前 3 行输出。
run_case() {
    local name="$1"
    shift
    local out rc
    out="$("$BIN" "$@" 2>&1)"
    rc=$?
    if [ "$rc" -eq 0 ]; then
        ok
    else
        bad "$name"
        printf 'FAIL (%s, exit %s): %s\n' \
            "$name" "$rc" "$(printf '%s' "$out" | head -n 3 | tr '\n' ' ')"
    fi
}

is_special() {
    case "$1" in
        examples/selfhost/luckc.lk | examples/selfhost/sandbox_inside.lk) return 0 ;;
        examples/app/*) return 0 ;;
    esac
    return 1
}

# 普通示例
while IFS= read -r f; do
    is_special "$f" && continue
    run_case "$f" run "$f"
done < <(find examples -name '*.lk' | sort)

# App 示例：App DSL 不是核心语言，走 `luck app check`（不给 `luck run`）
while IFS= read -r f; do
    run_case "$f" app check "$f"
done < <(find examples/app -name '*.lk' | sort)

# 汇编示例
while IFS= read -r f; do
    run_case "$f" run "$f"
done < <(find examples -name '*.asm' | sort)

# 自举：luckc 读源、写汇编；s1 再作为程序编译出 s2，两者必须字节相同。
export LUCK_SRC="$PWD/examples/selfhost/luckc.lk"
export LUCK_OUT="$TMP/luckc_s1.lasm"
run_case "selfhost/luckc.lk (stage1)" run examples/selfhost/luckc.lk
export LUCK_OUT="$TMP/luckc_s2.lasm"
run_case "selfhost/luckc.lk (stage2 via s1)" run "$TMP/luckc_s1.lasm"
if [ -f "$TMP/luckc_s1.lasm" ] && [ -f "$TMP/luckc_s2.lasm" ]; then
    if cmp -s "$TMP/luckc_s1.lasm" "$TMP/luckc_s2.lasm"; then
        ok
    else
        bad "selfhost fixed point (s1 != s2)"
    fi
else
    bad "selfhost fixed point (missing artifacts)"
fi

# sandbox 示例：需要读一个真实文件、写另一个文件
export LUCK_SRC="$PWD/examples/program.lk"
export LUCK_OUT="$TMP/sandbox_out.txt"
run_case "selfhost/sandbox_inside.lk" run examples/selfhost/sandbox_inside.lk
unset LUCK_SRC LUCK_OUT

printf '\n%d passed, %d failed\n' "$pass" "$fail"
if [ "$fail" -ne 0 ]; then
    printf 'failed: %s\n' "${failed[*]}"
    exit 1
fi
echo "OK: all examples passed"