# Luck Language Specification (v0.1.4)

English | [简体中文](#简体中文)

Status: **normative for Luck v0.1.4**. Runtime CLI version:
`luck 0.1.4 (asm-isa 1, cache 3)`. The Rust host (`src/`) is the reference
implementation; `examples/selfhost/luckc.lk` (bootstrapped as
`bootstrap/luckc_boot.lasm`) is the second implementation for the self-hosting
fragment. See `ARCHITECTURE.md` for implementation roles and `COMPAT.md` for the
CLI/alias contract.

## 1. Source files and lexical structure

- Source extension: **`.lk`** (UTF-8 text).
- Comments: `# ...` to end of line, and `// ...` to end of line. Comments are
  ignored by the tokenizer and by the normalized cache key.
- Whitespace: spaces, tabs, CR/LF, and `;` separate tokens.
- Identifiers: `[A-Za-z_][A-Za-z0-9_]*`. `pi`, `tau`, `e` are reserved
  constants and cannot be declared as variables or parameters.
- Numbers: decimal integers, rationals written as `a/b`, decimal floats
  (parsed to rational when exact), and complex numbers via `complex(re, im)`.
  Arbitrary-precision rationals use `Fraction`; bit width is bounded by
  `LUCK_MAX_VALUE_BITS`.
- Strings: double-quoted with escapes `\\`, `\"`, `\n`, `\t`, `\r`. Strings may
  span lines; unterminated strings are parse errors.
- Operators: `+ - * / %`, comparisons `== != < <= > >=`, logical `and or not`,
  unary `-`, indexing `a[i]`, slicing `slice`, call `f(args)`, array literal
  `[a, b, ...]`.
- Reserved statement keywords: `let`, `set`, `if`, `else`, `while`, `for`,
  `repeat`, `break`, `continue`, `fn`, `return`, `assert`, `print`, `struct`,
  `tensor`, `module`, `import`, `field`, `region`, `snapshot`, `mu`, `kappa`,
  `flatten`, `update`, `phase`-sector forms.

## 2. Grammar (core subset)

```
program    := statement*
statement  := let | set | if | while | for | repeat | fn | return | assert
            | print | struct | tensor | module | import | field | region
            | snapshot | mu | kappa | flatten | update | expr-stmt
let        := "let" IDENT "=" expr
set        := "set" IDENT "=" expr
if         := "if" expr block ("else" (if | block))?
while      := "while" expr block
for        := "for" IDENT "in" expr block
repeat     := "repeat" expr block
fn         := "fn" IDENT "(" [IDENT ("," IDENT)*] ")" block
return     := "return" [expr]
block      := "{" statement* "}"
expr       := or
or         := and ("or" and)*
and        := cmp ("and" cmp)*
cmp        := add (("=="|"!="|"<"|"<="|">"|">=") add)*
add        := mul (("+"|"-") mul)*
mul        := unary (("*"|"/"|"%") unary)*
unary      := ("-"|"not") unary | postfix
postfix    := primary ("[" expr "]" | "(" args ")")*
primary    := NUMBER | STRING | IDENT | "(" expr ")" | "[" [expr ("," expr)*] "]"
```

Precedence: unary > `* / %` > `+ -` > comparisons > `and` > `or`.
Statements are newline-separated; declarations inside functions are
function-scoped. Module imports use `import "path.lk"` (resolved relative to
the importing file); `module name { ... }` groups declarations.

## 3. Values and semantics

| Type | Representation | Notes |
|---|---|---|
| Number | exact arbitrary-precision rational | `/` is exact rational division; float literals keep exact binary/decimal rational when representable |
| String | immutable UTF-8, reference-counted | `+` concatenates, `len` counts Unicode code points, indexing is by code point |
| Array | reference-counted list of values | 0-based indexing; `append` returns a new/COW array |
| Struct | named fields | access `s.field`, `keys`, `has_field`, `get` |
| Tensor | nested numeric arrays | shape/rank/get/add/scale/matmul/outer/reshape/contract |
| Phase/Section | exact algebraic phase/sector values | phase bottom layer and four-force sector builtins |
| Nil | absence of value | `none()` |

- Exact arithmetic: division by zero is a runtime error; `Fraction` overflow
  beyond `LUCK_MAX_VALUE_BITS` is an error.
- Truthiness: false for `0`, `"\"\""` (empty string), empty array, and `none`;
  true otherwise. `if`/`while` require truthy conditions.
- Comparisons are exact for numbers; strings compare lexicographically; `==`
  between mismatched types is false.
- Builtin `assert(cond)` / `assert(expr)` fails the program with a runtime error
  on false; `assert_close`, `assert_len`, `assert_shape`, `assert_finite`,
  `assert_in_range` are numeric/shape checks.
- I/O builtins: `read_file(path)` (≤ 64 MB), `write_file(path, text)` → bytes,
  `file_exists(path)`, `env(name)`.
- Experimental hardware simulator ABI (VM/ASM only; not physical hardware):
  `hw_open(profile)`, `hw_write(handle, channel, value)`, `hw_read(handle, channel)`,
  `hw_step(handle, dt)`, `hw_close(handle)`; see section 8.
- Experimental persistent goal ABI (VM/ASM/selfhost; control-layer state):
  `goal_open(name, target, tolerance)`, `goal_set`, `goal_get`, `goal_step`,
  `goal_reset`, `goal_save`, `goal_exists`, `goal_close`; see section 9.
- Physical/mathematical layers (phase, sectors, P-NP, energy, knowledge hull)
  are **exact algebraic readout layers**; they are not hardware controllers or
  claims of physical experiments.

## 4. Builtins

Core builtins (arity in parentheses):
`print(1)`, `len(1)`, `str(1)`, `to_string(1)`, `type(1)`, `abs(1)`, `min(2)`,
`max(2)`, `pow(2)`, `floor(1)`, `ceil(1)`, `round(1)`, `sign(1)`, `sqrt(1)`,
`sin/cos/tan(1)`, `asin/acos/atan(1)`, `atan2(2)`, `exp/ln(1)`,
`append(2)`, `concat(2)`, `slice(3)`, `range(2)`, `index_of(2)`, `in_list(2)`,
`join_str(2)`, `split_str(2)`, `get(2)`, `has_field(2)`, `keys(1)`, `sum(1)`,
`mean(1)`, `any/all`-like predicates via `in_list`,
`read_file(1)`, `write_file(2)`, `file_exists(1)`, `env(1)`,
`complex(2)`, `polar(2)`, `re/im/conj/arg/norm_sq/norm2/norm3(…|3)`,
`det2(4)`, `det3(9)`, `det4(16)`, `dot2/dot3`, `cross2/cross3`, `matmul(2)`,
`outer(2)`, `tensor(2)`, `tensor_get/shape/rank/data/transpose/trace/sum/norm(1)`,
`tensor_add/scale/reshape/permute/dot/contract/update`, `eigen_sym(1)`,
`char_poly(1)`, `mass_spectrum(1)`, `heat_step(2)`, `wave_step(4)`,
`laplacian_2d(3)`, `pde_heat(3)`, `pde_wave(5)`.

Family modules (arity tables in source):
- `src/phase.rs`: phase canonicalization/winding/order/quantized/Majorana/conjugation/difference, flavor oscillation.
- `src/sectors.rs`: Lorentz force/power, field electric/charge flux, tidal gradient, Wilson loop, four-force gauge sectors.
- `src/pnp_math.rs`: finite P-NP structures and optimizer primitives.
- `src/energy.rs`: integer-as-geometric-energy projection (`energy_of_int`, `energy_project`, `energy_add/sub/tensor/branch`, scale/boundary readouts).
- `src/hull.rs`: knowledge hull states (`hull_state`, `hull_dictionary`, `hull_band`, `hull_flux_cell`, `hull_average`, `hull_pair`, ...).
  Convex-hull closure (P-NP `PhaseSquareTriangulation` / `PhaseBellPolytope` /
  `PhaseBellDuality` / `PhaseBell3` / `HullFacetCompleteness` /
  `ScaleQuotientSphere` / `FeatureTarget`): `hull_square_weights(x,y)`,
  `hull_square_forced`, `hull_square_sign`, `hull_square_ok`;
  `hull_bell_facet_ok`, `hull_bell_active`, `hull_bell3_facet_ok`,
  `hull_bell3_active`, `hull_bell3_table`, `hull_scaled_vertex_weight`,
  `hull_facet_witness`, `hull_doob_residual`/`hull_doob_ok`,
  `hull_scale_quotient`, `hull_sphere_combo`/`hull_sphere_ok`,
  `hull_disjoint_join`/`hull_disjoint_energy`/`hull_disjoint_flux` (O(1) exact
  product for disjoint variable blocks), `hull_feature`/`hull_feature_code`/
  `hull_odd_energy`. Scalar hull builtins (`hull::foldable_scalar`) are
  constant-folded at compile time (`src/constfold.rs`). The negative theorems
  (`marginals` do not determine correlation sign; pair moments do not determine
  triple sign; same frequency != same point) are enforced in tests: cache keys
  keep token order/phase, never frequency alone.
- Lexer/compiler builtins used by `luckc.lk`: `next_token`, `tokenize_all`, `brace_pairs`, `char_class`, `char_class_at`, `scan_span`, `scan_until`, `hash_str`, `cache_get`, `cache_put`, `cache_get_many`, `fn_span_key`, `fn_cache_blocks`, `fn_cache_save`, `token_key_scan`, `token_cache_key`, `parallel_available`, `parallel_call`.

Unknown builtin names or wrong arity are static analysis errors.

## 5. Luck-ASM (ISA 1)

Textual, statically verifiable stack assembly with named globals/locals/functions.
Sections: optional `FUNC name p1 p2` / `LABEL` / function body, then top-level
program ending in `HALT`. Each instruction is one line; comments `#`.

Core opcode families (full list in `src/asm.rs` `AsmInstr` and `render_asm`):
- Stack/values: `PUSH n`, `PUSH_STRING s`, `LOAD_GLOBAL x`, `STORE_GLOBAL x`,
  `LOAD_LOCAL x`, `STORE_LOCAL x`, `POP`, `DUP`, `SWAP`.
- Arithmetic/logic: `ADD`, `SUB`, `MUL`, `DIV`, `MOD`, `NEG`, `EQ`, `NE`, `LT`,
  `LE`, `GT`, `GE`, `AND`, `OR`, `NOT`.
- Control flow: `JMP label`, `JZ label`, `JNZ label`, `CALL name argc`,
  `RET`, `HALT`.
- Data: `MAKE_ARRAY n`, `INDEX_GET`, `SET_INDEX`, `APPEND`, `FIELD_GET`,
  `MAKE_STRUCT name n`, `PHASE_ALONG`.
- I/O/output: `PRINT_NAMED name`, `PRINT`.
- Builtins: `BUILTIN name argc` invokes the builtin table above.
- Fields/regions/frames: `FIELD name [v...]`, `REGION name [i...]`,
  `SNAPSHOT name src`, `MU name v`, `KAPPA v`, `FLATTEN name [field]`,
  `UPDATE dst op a [b]`.
- Verification: `verify-asm` checks stack depth balance, jump/label targets,
  function arity/entry, global assignment before load, builtin arity, and
  limits; programs failing verification are rejected by `run`.
- Superinstructions (`CMP_LOCAL_*`, `ADD_GLOBAL`, `APPEND_LOCAL`, `EQ_STR`,
  `INDEX_GG`, `SKIP` etc.) are macro-equivalents of core sequences; the VM
  executes them with identical semantics and `verify-asm` accepts both forms.
- VM limits: `LUCK_MAX_STEPS` (default 1,000,000), `LUCK_MAX_STACK` (65,536),
  `LUCK_MAX_CALL_DEPTH` (512), `LUCK_MAX_OUTPUTS` (100,000),
  `LUCK_MAX_VALUE_BITS`. Exceeding a limit is a runtime error (exit 2).

Self-hosted compiler (`luck selfhost`) emits the subset used by `luckc.lk`:
functions (no closures), recursion, strings, arrays, `let/set`, `if/else`,
`while`, `and/or/not`, arithmetic/comparisons, builtins, `print`, top-level
code. It rejects `struct`, `tensor`, `module`, `import`, `for`, `repeat`,
`break`, `continue`, `phase`, `field`, `region`, `snapshot`, `mu`, `kappa`,
`flatten`, `update` with an explicit "luckc fragment unsupported construct"
error; use `luck compile --target asm` for those.

## 6. Error model and exit codes

- Exit `0`: success (including cached compile hit).
- Exit `2`: any usage, parse, analysis, runtime, limit, I/O, or assembly
  verification error. Diagnostics go to stderr, prefixed `error: ` (analysis
  diagnostics may be prefixed `warning: ` / `error: `).
- Cache hits never bypass validation: cached asm is validated by length +
  keyed MAC (`;LUCK3 <len> <siphash128>`; key `lucky/.cache_key`, mode 0600;
  `lucky/hull_v3_*.lasm` for the generate/native path and
  `lucky/cli_v1_*.lasm` for host `luck compile`, mode 0600). Corrupt/stale
  entries are treated as cache misses and recompiled.
- `luck compile` uses a persistent normalized token-stream cache keyed by
  compiler version + ISA + cache format + target + token order/phase
  (comments/whitespace ignored). Disable with `--no-cache` or
  `LUCK_NO_CACHE=1`; `--stats` always runs the full pipeline to report
  accurate timings.
- `--json` commands emit valid JSON on stdout; diagnostics stay on stderr.

## 7. Versioning

- Language/CLI version: `Cargo.toml` `version` (currently `0.1.4`), printed by
  `luck --version` together with `asm-isa 1` and `cache 3`.
- Luck-ASM ISA version: `1` (`src/lib.rs` `ASM_ISA_VERSION`). Changing
  instruction semantics requires incrementing the ISA version and documenting
  it here.
- Cache format version: `3` (`CACHE_FORMAT_VERSION`), pointer in cache path
  `lucky/hull_v3_*` and header `;LUCK3`.
- Source extension `.lk` is stable. `SPEC.md` changes require bumping either
  the language version or the ISA version as appropriate.
- User-visible performance budgets (measured by `scripts/bench_user.py` on a
  ~1000-line generated `.lk`): cold `luck compile --target asm` < 50 ms,
  one-line-edit compile < 15 ms; see `docs/BENCHMARKS.md`.

## 8. Experimental hardware ABI (v0.1.x)

Status: experimental simulator contract, not a physical device backend. The
long-term plan is in `ROADMAP.md`; details are in `docs/HARDWARE_ABI.md`.

- Builtins (VM/ASM only): `hw_open(profile)` (currently
  `"gravity-field-sim"`), `hw_write(handle, "setpoint", value)`,
  `hw_read(handle, "field" | "raw_field" | "setpoint" | "saturated" | "gain" |
  "offset" | "fault" | "fault_code")`,
  `hw_step(handle, dt)`, `hw_calibrate(handle, gain, offset)`,
  `hw_inject_fault(handle, kind)`, `hw_close(handle)`.
- Safety: setpoint must be real and in `[-1, 1]`; `dt` must be real and in
  `(0, 1]`; gain must be nonzero real; unknown handle, channel, fault kind, or
  profile is a runtime error; use-after-close is an error. The simulator clamps
  the field and records `saturated`; it never silently clamps a setpoint.
- Calibration/faults: `"field"` and `hw_step` apply `field * gain + offset`;
  `"raw_field"` bypasses it. Faults `timeout`, `disconnect`, `bad_checksum` make
  `hw_step`/ordinary reads fail with `hardware fault: <kind>`; `fault`/
  `fault_code` remain readable; `saturation` sets the flag; `none` clears.
- Capabilities: if `luck.caps` exists, `hw_open` requires an `hw <profile>`
  declaration and budgets are enforced; see `docs/CAPABILITIES.md`.
- Effects: every `hw_*` call reports the `HARDWARE` effect bit (plus I/O and
  possible failure); the optimizer cannot delete it as pure.
- The simulator is a deterministic contract test using exact rationals. It is
  not a physics model or evidence of a physical effect.
- Native `--target rust` does not support `hw_*` yet; the VM, Luck-ASM, and
  `luck selfhost` paths run the simulator example.

## 9. Experimental persistent goal ABI (v0.1.x)

Status: control-layer state, not a physical claim. Details are in
`docs/GOAL_ABI.md`; the example is `examples/goal_sim.lk`.

- Builtins: `goal_open(name, target, tolerance)`,
  `goal_set(handle, target, tolerance)`, `goal_get(handle, field)`,
  `goal_step(handle, value)`, `goal_reset(handle)`, `goal_save(handle)`,
  `goal_exists(name)`, `goal_close(handle)`.
- Fields: `name`, `target`, `tolerance`, `status` (`0` pending, `1` achieved),
  `steps`. `status` is recomputed on `goal_step`; `target`/`tolerance` are real,
  and `tolerance >= 0`.
- Persistence: one tab-separated `v1` line in `lucky/goals/<name>.goal`
  (`0700` directory, `0600` file on Unix), written via temporary file + `fsync`
  + rename. Names are ASCII `[A-Za-z0-9_-]`, 1..64 characters. There is no
  cross-process lock; one writer is assumed.
- Errors: malformed state, name mismatch, bad status, negative tolerance, path
  traversal, unknown handle, or unknown field are runtime errors.
- Effects: `goal_*` calls report `PERSIST` plus I/O and possible failure; the
  optimizer cannot delete them as pure.
- Capabilities: if `luck.caps` exists, `goal_open`/`goal_exists` require a
  `goal <name>` declaration; budgets `goal_steps` are enforced.
- Native `--target rust` does not support `goal_*`; VM, Luck-ASM, and
  `luck selfhost` do.

## 10. Luck App (experimental Web/PWA frontend)

Status: separate experimental frontend, not part of the formal/control VM.
Details: `docs/APP_LANGUAGE.md`, `APP_ROADMAP.md`.

- CLI: `luck app new <name>`, `luck app build <file.lk> [--out dist]`,
  `luck app dev <file.lk> [--out dist] [--port N]`.
- App file: `app "name" { state ...; fn ...; screen "..." { UI nodes } }`.
- UI nodes: `column`, `row`, `text`, `input`, `button`, `list`, `image`;
  `screen` names are routes; `button` handler is a function name or
  `"navigate:route"`.
- Runtime: `ui_value`, `ui_clear`, `navigate`, storage, JSON, synchronous
  HTTP GET/POST, array/string/math helpers.
- Output: a self-contained `index.html` with inline JS; no npm required.
- Boundaries: Web/PWA MVP only; no native Android/iOS packaging, package
  manager, LSP/debugger, closures/classes/async in app code yet.

## 简体中文

状态：**Luck v0.1.4 规范**。运行时版本：`luck 0.1.4 (asm-isa 1, cache 3)`。
Rust 宿主（`src/`）是参考实现；`examples/selfhost/luckc.lk`（引导汇编
`bootstrap/luckc_boot.lasm`）是自举子集的第二实现。实现角色见
`ARCHITECTURE.md`，CLI/别名契约见 `COMPAT.md`。

### 1. 源文件与词法
- 源文件后缀统一为 **`.lk`**（UTF-8）；注释 `# ...` 与 `// ...` 忽略到行尾，
  同时被 token 归一化缓存键忽略。
- 空白（空格/Tab/换行/`;`）分隔 token；标识符 `[A-Za-z_][A-Za-z0-9_]*`；
  `pi`、`tau`、`e` 为保留常量，不可声明。
- 数字：整数、有理数 `a/b`、小数（能精确表示时保留为有理数）、复数用
  `complex(re, im)`；任意精度有理数受 `LUCK_MAX_VALUE_BITS` 限制。
- 字符串双引号转义 `\\ \" \n \t \r`，可跨行，未闭合是词法错误。
- 运算符：`+ - * / %`、比较 `== != < <= > >=`、逻辑 `and or not`、一元 `-`、
  下标 `a[i]`、数组字面量 `[...]`、调用 `f(...)`。
- 语句关键字：`let set if else while for repeat break continue fn return
  assert print struct tensor module import field region snapshot mu kappa
  flatten update` 等。

### 2. 语法与优先级
语法见英文部分 EBNF；优先级：一元 > `* / %` > `+ -` > 比较 > `and` > `or`。
函数内声明是函数作用域；`import "relative.lk"` 按相对路径加载；`module name { ... }`
分组声明。

### 3. 值语义
- Number：精确任意精度有理数，`/` 为精确除法，除以 0 是运行时错误；
  Float 字面量精确时保留有理数；String：不可变 UTF-8、引用计数，`len` 按
   Unicode 码点，下标按码点；Array：引用计数、0 基下标，`append` 返回新/COW 数组；
  Struct/Tensor/Phase/Section/Nil 按英文表。
- 真值：`0`、`""`、空数组、`none` 为假，其余为真。
- `assert` 失败报运行时错误；I/O 内建：`read_file(path)`（≤64MB）、
  `write_file(path,text)`、`file_exists(path)`、`env(name)`。
- 相位/四力/P-NP/能量/知识凸包层是**精确代数读出层**，不是硬件控制器，也不代表
  物理实验结论。

### 4. 内建
核心内建与五族模块（phase/sectors/pnp_math/energy/hull）见英文第 4 节与源码
`builtin_arity`；名字未知或参数个数错误是静态分析错误。`luckc` 专用内建：
`next_token`、`tokenize_all`、`brace_pairs`、`char_class`、`char_class_at`、
`scan_span`、`scan_until`、`hash_str`、`cache_get/put/get_many`、
`fn_span_key`、`fn_cache_blocks`、`fn_cache_save`、`token_key_scan`、
`token_cache_key`、`parallel_available`、`parallel_call`。

最新 P-NP 凸包闭合内建（`hull_square_weights`/`hull_square_forced`/
`hull_square_sign`/`hull_square_ok`、`hull_bell_facet_ok`/`hull_bell_active`/
`hull_bell3_facet_ok`/`hull_bell3_active`/`hull_bell3_table`、
`hull_scaled_vertex_weight`/`hull_facet_witness`、`hull_doob_residual`/
`hull_doob_ok`、`hull_scale_quotient`、`hull_sphere_combo`/`hull_sphere_ok`、
`hull_disjoint_join`/`hull_disjoint_energy`/`hull_disjoint_flux`（变量不相交块
O(1) 精确乘积压缩）、`hull_feature`/`hull_feature_code`/`hull_odd_energy`）已加入；
标量 hull 内建在编译期常量折叠。负定理约束进测试：边际不决定相关符号、二阶矩
不决定三阶符号、同频 ≠ 同点 ⇒ 缓存键保留 token 顺序/相位，不用频率代替身份。

### 5. Luck-ASM（ISA 1）
文本栈式汇编，`FUNC name params` / `LABEL` / 顶层代码以 `HALT` 结尾；核心指令族：
栈/值（`PUSH`, `PUSH_STRING`, `LOAD_GLOBAL`, `STORE_GLOBAL`, `LOAD_LOCAL`,
`STORE_LOCAL`, `POP`, `DUP`, `SWAP`）、算术/比较/逻辑（`ADD`, `SUB`, `MUL`,
`DIV`, `MOD`, `NEG`, `EQ`, `NE`, `LT`, `LE`, `GT`, `GE`, `AND`, `OR`, `NOT`）、
控制流（`JMP`, `JZ`, `JNZ`, `CALL`, `RET`, `HALT`）、数据（`MAKE_ARRAY`,
`INDEX_GET`, `SET_INDEX`, `APPEND`, `FIELD_GET`, `MAKE_STRUCT`, `PHASE_ALONG`）、
输出（`PRINT_NAMED`, `PRINT`）、内建（`BUILTIN name argc`）、场/区域/帧
（`FIELD`, `REGION`, `SNAPSHOT`, `MU`, `KAPPA`, `FLATTEN`, `UPDATE`）。
`verify-asm` 校验栈平衡、跳转/label、函数入口、全局先赋值、内建参数与限制。
超级指令是核心序列的等价宏，语义相同。VM 限制环境变量：`LUCK_MAX_STEPS`
（默认 1,000,000）、`LUCK_MAX_STACK`（65,536）、`LUCK_MAX_CALL_DEPTH`（512）、
`LUCK_MAX_OUTPUTS`（100,000）、`LUCK_MAX_VALUE_BITS`。

自举编译器（`luck selfhost`）支持 luckc 片段：函数/递归/字符串/数组/let/set/
if/else/while/and/or/not/算术比较/内建/print/顶层代码；遇到 `struct tensor
module import for repeat break continue phase field region snapshot mu kappa
flatten update` 会明确报 `luckc fragment unsupported construct` 并提示改用
`luck compile --target asm`。

### 6. 错误与退出码
- 退出码 `0`：成功（含缓存命中）；`2`：用法/解析/分析/运行时/限制/IO/汇编校验错误，
  stderr 以 `error: ` 开头。
- 缓存命中不跳过校验：`;LUCK3 <len> <siphash128>`，密钥 `lucky/.cache_key`
  （0600），`lucky/hull_v3_*.lasm`（生成/native 路径）与 `lucky/cli_v1_*.lasm`
  （宿主 `luck compile` 路径）均为 0600；损坏或过期自动当作 miss 重编译。
- `luck compile` 使用持久化归一化 token 流缓存（键含编译器版本/ISA/缓存格式/
  target/token 顺序相位；注释与空白不影响命中）。`--no-cache` 或
  `LUCK_NO_CACHE=1` 关闭；`--stats` 始终跑完整管线以保证统计准确。
- `--json` 时 stdout 只输出合法 JSON，诊断信息留在 stderr。

### 7. 版本
- 语言/CLI：Cargo `version`（当前 `0.1.4`），`luck --version` 同时输出
  `asm-isa 1` 与 `cache 3`。
- Luck-ASM ISA：`1`（`ASM_ISA_VERSION`）；语义变化必须升级并更新本文件。
- 缓存格式：`3`（`CACHE_FORMAT_VERSION`），路径 `hull_v3_*`、头 `;LUCK3`。
- 源文件后缀 `.lk` 稳定；规范变更需相应 bump 语言或 ISA 版本。
- 用户可见性能预算（`scripts/bench_user.py`，约 1000 行 `.lk`）：冷编译
  `luck compile --target asm` < 50 ms，改一行 < 15 ms；数据见
  `docs/BENCHMARKS.md`。

### 8. 实验性硬件 ABI（v0.1.x）
- 状态：实验性模拟器合同，不是物理设备后端。路线见 `ROADMAP.md`，接口见
  `docs/HARDWARE_ABI.md`。
- 内建（仅 VM/ASM）：`hw_open(profile)`（当前仅 `"gravity-field-sim"`）、
  `hw_write(handle, "setpoint", value)`、`hw_read(handle, "field" | "raw_field" |
  "setpoint" | "saturated" | "gain" | "offset" | "fault" | "fault_code")`、
  `hw_step(handle, dt)`、`hw_calibrate(handle, gain, offset)`、
  `hw_inject_fault(handle, kind)`、`hw_close(handle)`。
- 安全：setpoint 必须是实数且在 `[-1, 1]`；`dt` 必须是实数且在 `(0, 1]`；
  gain 必须是非零实数；未知句柄、通道、故障类型或 profile 是运行时错误；close 后
  使用是错误。模拟器钳制 field 并记录 `saturated`，不静默钳制 setpoint。
- 校准/故障：`"field"` 与 `hw_step` 输出 `field * gain + offset`；`"raw_field"`
  绕过校准。`timeout`/`disconnect`/`bad_checksum` 使 `hw_step` 与普通读取报
  `hardware fault: <kind>`；`fault`/`fault_code` 仍可读；`saturation` 置饱和标志；
  `none` 清除。
- 能力：若存在 `luck.caps`，`hw_open` 需要 `hw <profile>` 声明且预算被执行；见
  `docs/CAPABILITIES.md`。
- 效果：每个 `hw_*` 调用报告 `HARDWARE` 效果位（外加 I/O 与可能失败）；
  优化器不能把它当纯表达式删除。
- 模拟器是精确有理数的确定性合同测试，不是物理模型，也不是物理效应的证据。
- 原生 `--target rust` 暂不支持 `hw_*`；VM、Luck-ASM 与 `luck selfhost` 路径可运行模拟器示例。

### 9. 实验性持久 goal ABI（v0.1.x）
- 状态：控制层状态，不是物理结论。细节见 `docs/GOAL_ABI.md`，示例见
  `examples/goal_sim.lk`。
- 内建：`goal_open(name, target, tolerance)`、`goal_set(handle, target, tolerance)`、
  `goal_get(handle, field)`、`goal_step(handle, value)`、`goal_reset(handle)`、
  `goal_save(handle)`、`goal_exists(name)`、`goal_close(handle)`。
- 字段：`name`、`target`、`tolerance`、`status`（`0` pending，`1` achieved）、
  `steps`。`status` 在 `goal_step` 时按当前值重新计算；target/tolerance 必须是实数，
  `tolerance >= 0`。
- 持久化：`lucky/goals/<name>.goal`（Unix 下目录 `0700`、文件 `0600`），内容为一行
  tab 分隔的 `v1`；写入使用临时文件 + `fsync` + rename。名称仅限 ASCII
  `[A-Za-z0-9_-]`，长度 1..64；暂不提供跨进程锁，假定单写者。
- 错误：损坏状态、名称不匹配、非法 status、负 tolerance、路径穿越、未知句柄或未知字段
  都是运行时错误。
- 效果：`goal_*` 报告 `PERSIST` 外加 I/O 与可能失败；优化器不能把它当纯表达式删除。
- 能力：若存在 `luck.caps`，`goal_open`/`goal_exists` 需要 `goal <name>` 声明；
  `goal_steps` 预算被执行。
- 原生 `--target rust` 暂不支持 `goal_*`；VM、Luck-ASM 与 `luck selfhost` 支持。

### 10. Luck App（实验性 Web/PWA 前端）
- 状态：独立实验前端，不属于形式/控制 VM；细节见 `docs/APP_LANGUAGE.md`、
  `APP_ROADMAP.md`。
- CLI：`luck app new <name>`、`luck app build <file.lk> [--out dist]`、
  `luck app dev <file.lk> [--out dist] [--port N]`。
- app 文件：`app "name" { state ...; fn ...; screen "..." { UI nodes } }`。
- UI 节点：`column`、`row`、`text`、`input`、`button`、`list`、`image`；
  `screen` 名是路由；`button` 处理函数是函数名或 `"navigate:route"`。
- 运行时：`ui_value`、`ui_clear`、`navigate`、storage、JSON、同步 HTTP GET/POST、
  数组/字符串/数学 helper。
- 输出：自包含 `index.html`（内联 JS），不需要 npm。
- 边界：当前仅 Web/PWA MVP；尚无原生 Android/iOS 打包、包管理器、LSP/调试器、
  app 代码中的闭包/类/async。
