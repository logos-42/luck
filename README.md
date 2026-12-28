# Luck

[English](README.md) | [简体中文](README.zh-CN.md)

Luck is a language and runtime for **phase-vibration, gravity-control, and
four-force gauge-sector** formal algebraic models: exact numbers express and
check algebraic relations, compiled to a statically verifiable stack assembly.

## Positioning

Luck is built for mathematical modeling, formal verification, and language
experiments. It is **not** a general-purpose engineering language, a hardware
controller, or a physics experiment report. It provides the `luck` (alias `lk`)
CLI around a deterministic VM and verifiable assembly backend.

## Hardware/software direction (experimental)

The long-term direction is a language for gravity-field hardware and software.
Luck cannot control real hardware yet. The first experimental ABI is a
deterministic simulator (`examples/hw_sim.lk`): `hw_open("gravity-field-sim")`,
`hw_write`, `hw_read`, `hw_step`, `hw_close`, with a `HARDWARE` effect bit and a
fail-closed safety envelope. See [ROADMAP.md](ROADMAP.md) and
[docs/HARDWARE_ABI.md](docs/HARDWARE_ABI.md). The simulator is a contract test,
not a physical model.

A persistent goal ABI sits above the simulator: `goal_open` / `goal_set` /
`goal_get` / `goal_step` / `goal_reset` / `goal_save` / `goal_exists` /
`goal_close` store target, tolerance, status, and steps in
`lucky/goals/<name>.goal` with the `PERSIST` effect bit. See
[docs/GOAL_ABI.md](docs/GOAL_ABI.md) and `examples/goal_sim.lk`.

Capabilities and budgets are declared in `luck.caps` (`hw`, `goal`,
`budget hw_calls`, `budget goal_steps`); `luck check --effects --strict`
reports and checks them. The control stdlib is `stdlib/control.lk`, with
`examples/control_loop.lk` and the `profiles/gravity-field-sim.caps` profile.
See `docs/CAPABILITIES.md`, `docs/HIL_PROTOCOL.md`, and `docs/PRODUCTION.md`.

### Embedded C target (Phase 2 acceptance)

`luck compile prog.lk --target c -o prog.c` emits a self-contained C99 file for
the control subset: fixed-point Q32.32 numbers (binary rationals exact, others
rounded), strings, arrays, control flow, functions, and the `hw_*` simulator
reimplemented in C with the same safety envelope and fail-closed behaviour as
`src/hw.rs`. `goal_*` persistence and the physics/tensor statements are explicit
compile errors (not silent fallbacks). This is the "one embedded target" of
ROADMAP Phase 2: `./scripts/phase2_accept.sh` runs `examples/hw_sim.lk` (and
`examples/c_target_control.lk`) on the VM and on the compiled C binary and
requires byte-identical output.

## App language (Luck App, experimental)

`luck app` is a separate Web/PWA frontend: one `.lk` app file compiles to an app
shell (`index.html`, `app.js`, `styles.css`, `manifest.webmanifest`, `sw.js`,
icons) with a strict CSP and no npm required.

```sh
luck app new todo
luck app check todo/app.lk --json
luck app fmt todo/app.lk --check      # canonical formatting (--write in place; --force to drop comments)
luck app build todo/app.lk --out todo/dist
luck app dev todo/app.lk --out todo/dist --port 8080
```

`luck lsp` is an experimental stdio language server (diagnostics, formatting,
hover, document symbols, completion) covering both core `.lk` and app files.

The DSL adds `app`, `state`, `fn`, `screen`, `component`, and UI nodes
(`column`, `row`, `text`, `input`, `button`, `list`, `image`, `component`);
the runtime includes state, hash router/history, storage, JSON, map helpers,
async HTTP helpers, PWA service worker and offline shell. `app check` validates
handlers/routes/lists/components; `app dev` polls the source and reloads.
Examples: `examples/app/todo.lk`, `examples/app/notes.lk`. See `docs/APP_LANGUAGE.md`,
`APP_ROADMAP.md`, and `PRODUCTION_ROADMAP.md`. This is a hardened Web/PWA
runtime; native Android/iOS packaging and the full app ecosystem are still
future phases.

## Install

One-line curl installer (downloads the repo tarball, builds with cargo in release
mode, installs `luck` and the `lk` alias into `/usr/local/bin` if writable,
otherwise `~/.local/bin`, and adds that directory to your shell PATH):

```
curl -fsSL https://raw.githubusercontent.com/logos-42/luck/master/scripts/install.sh | sh
```

Options (environment variables):

```
LUCK_INSTALL_DIR=$HOME/.local/bin  # custom destination
LUCK_REF=v0.1.4                    # branch, tag or commit (default: master)
LUCK_REPO_URL=https://github.com/logos-42/luck
LUCK_NO_PATH_EDIT=1                # do not modify shell rc files
```

The installer first tries a prebuilt release asset `luck-<os>-<arch>.tar.gz`
(verified with its `.sha256`); if unavailable it builds source from the tarball.
If `cargo` is missing, the installer bootstraps a minimal Rust toolchain via
rustup automatically. Requirements: POSIX sh, curl (or wget), tar, and Rust
(std-only crate, no third-party dependencies).

## Self-hosted compiler (`.lk`, no Rust/rustc/target at compile time)

All Luck source files use the `.lk` extension. The compiler written in Luck
(`examples/selfhost/luckc.lk`) is checked in as a bootstrap assembly artifact
`bootstrap/luckc_boot.lasm`; its fixpoint is byte-identical:

```
luck selfhost examples/selfhost/t_add.lk -o t_add.lasm   # embedded Luck compiler, no rustc
luck selfhost examples/selfhost/luckc.lk -o /tmp/luckc_s1.lasm
cmp /tmp/luckc_s1.lasm bootstrap/luckc_boot.lasm    # self-host fixpoint
./scripts/luckc examples/selfhost/t_add.lk -o /tmp/t_add.lasm
luck run /tmp/t_add.lasm --no-summary
```

`luck selfhost` runs the embedded compiler asm on the Luck VM; it calls no
`rustc`/`cargo` and needs no `target/` directory or Rust toolchain.

Why Rust and `target/` appear in some paths:

- The `luck` CLI and VM themselves are a Rust program (`Cargo.toml`, `src/*.rs`).
  `cargo build --release` compiles that host binary into `target/release/luck`.
  This is a one-time build/install step (the curl installer does it for you);
  `target/` is only Cargo's build cache and is not needed to compile `.lk`.
- `luck compile prog.lk --target rust -o prog.rs` is the optional AOT native
  backend: it emits Rust source, then you run `rustc -O prog.rs -o prog`. Rust
  appears there because Rust is being used as the native code generator; it is
  not required by `luck run`, `luck compile --target asm`, `luck run`,
  `luck build`, or `luck selfhost`.
- The self-hosted compiler compiles the Luck-to-Luck-ASM fragment (functions,
  recursion, strings, arrays, control flow, builtins) used by `luckc.lk`;
  programs outside that fragment should use `luck compile --target asm`.

## Build from source

```
git clone https://github.com/logos-42/luck.git
cd luck
./scripts/build.sh                 # cargo build --release
LUCK_BUILD_TESTS=1 ./scripts/build.sh   # also cargo test (110 tests)
LUCK_BUILD_INSTALL=1 ./scripts/build.sh # install to LUCK_INSTALL_DIR
```

Manual equivalent:

```
cargo build --release
cargo test
install -m 0755 target/release/luck /usr/local/bin/luck
ln -sf luck /usr/local/bin/lk
```

Run / compile:

```
luck --version
luck run examples/hello.lk
luck test tests.lk
luck run lucky/opt_s1.lasm
luck compile prog.lk --target rust -o prog.rs && rustc -O prog.rs -o prog
luck build prog.lk --target rust --dir lucky
```

Native self-host compiler:

```
LUCK_TYPED=1 luck compile examples/selfhost/luckc.lk --target rust -o /tmp/luckc.rs
rustc -O /tmp/luckc.rs -o /tmp/luckc
```

## Docs

- `QUICKSTART.md` — install → first `.lk` → compile → selfhost → math examples (English + 中文)
- `SPEC.md` — normative language, builtins, Luck-ASM ISA, error/version spec (English + 中文)
- `ARCHITECTURE.md` — reference vs self-host implementations, backends, support matrix
- `COMPAT.md` — CLI commands, aliases, deprecations
- `MAINTAINING.md` — verification gates, release checklist, cadence
- `docs/EXAMPLES.md` — runnable `.lk` examples index
- `docs/BENCHMARKS.md` — reproducible user-visible compile benchmarks
- `CHANGELOG.md`

## Core traits

- **Exact numbers**: arbitrary-precision rationals, IEEE-754 floats, and complex numbers.
- **Language**: variables and control flow, functions, arrays, structs, tensors,
  modules, plus gravity-control and phase-sector statements. Optional gradual
  type annotations (`let x: number = ...`, `fn f(x: T) -> U`) are checked
  statically when provable and fall back to runtime checks when the static type
  is unknown. `some`/`none`/`ok`/`err` build tagged `Option`/`Result` values,
  statement-level `match` lowers patterns (`Some(v)`, `None`, `Ok(v)`, `Err(e)`,
  literals, `_`, binders) to guarded branches, and `test "name" { ... }` blocks
  run via `luck test` with ordinary `assert` checks.
- **Math**: geometry, determinants, tensors, metrics, spectral/mass calculations,
  PDEs, four-force sectors, phase bottom layer (`phase_canon`, `phase_winding`,
  `phase_order`, `phase_quantized`, `phase_majorana`, `phase_conj`, `phase_diff`,
  `flavor_osc`), P-NP finite structures, and the **integer-as-geometric-energy
  projection** layer (`src/energy.rs`, holographic scale geometry from P-NP):
  a cell has scale `dim = k`, `volume = 2^k`, energy `bars` (count of unit
  energy bars), phase `p = bars / volume`, and `energy = volume * p`.
  `energy_of_int(n)` lifts an integer to its minimal cell geometry,
  `energy_project(g)` projects it back to `sign * bars`; `energy_add` /
  `energy_sub` combine/cancel bars on disjoint cells, `energy_tensor` is the
  tensor product (energy multiplies, scale adds, phase multiplies),
  `energy_branch` is the P-NP event split `E = E_left + E_right`. Cost is
  **scale-based, not Euclidean**: `energy_scale` / `energy_index_cost` /
  `energy_boundary_cost` give the holographic boundary bit cost
  `dim = log2(volume)` (P-NP `indexCost = |S| = log2 2^|S|`;
  `WireIndexRankBoundary` lower bound `log2 d >= |S|`), `energy_boundary_states`
  gives `2^dim`, `energy_block_cut(g, m)` lowers dim by `m` and divides volume
  by `2^m` (phase preserved when the integer density is flat, otherwise an
  error), and `energy_compose_cost(a, b, shared)` charges shared boundary bits
  once (`da + db - shared`).
  Boundary: internal `Number` stays an exact rational for speed; the geometric
  layer is an exact algebraic readout (`examples/energy_projection.lk`), with
  `dim <= 120` and no square-root / Euclidean metric computations.
- **Knowledge hull** (`src/hull.rs`, from P-NP `PhaseFluxHull` /
  `PhaseBiasHull` / `PhaseHullSynthesis` / `PhaseBiasMartingale` /
  `PhaseBoundaryAverage`): `hull_state(e_true, e_false)` gives energy, signed
  flux, bias, hull interval `[-E, E]`, forced/tie/dead flags;
  `hull_dictionary` returns the five equivalent 1-bit readings (higher branch,
  flux sign, frequency compare, Walsh sign, `q >= 1/2`); `hull_band(e, k)`
  gives the three phase bands (dead / middle / above-half); `hull_flux_cell`
  checks the closed 1-form identity; `hull_average` is the boundary-table
  average. The boundary-table/1-bit projection idea is also used by the
  `next_token(s, i)` lexer primitive ([next, text] boundary lookup), which
  shrinks the self-compiled tokenizer and stage2 (current numbers tracked in `docs/BENCHMARKS.md`, not hard-coded in README).
- **Runtime**: static analysis, conservative effect analysis (`src/effects.rs`),
  effect-aware DCE/CSE plus constant-folding optimization (`src/optimizer.rs`,
  `src/constfold.rs`), a verifiable Luck-ASM backend with a pre-linked execution
  IR (`LinkedAsm`, `link_asm`, `run_linked`), and resource limits. DCE/CSE only
  remove or reuse total expressions; I/O, assertions, state writes and any
  potentially failing evaluation (including calls that may hit resource limits)
  are preserved. Strings and arrays are reference-counted
  (O(1) clone); string indexing is O(1) after a lazy char-offset table; the
  compiler lowers `x = x + ...` chains to in-place `ADD_GLOBAL`/`ADD_LOCAL`.
  Self-compiling `luckc.lk` runs on the stack VM (see `docs/BENCHMARKS.md` for
current measured instructions/time). Both compilers use branch-style boolean codegen, superinstructions
(`LOCAL_CMP_*`, `LOCAL_LEN_CMP_*`, `INDEX_LL/GG/LG/GL`, `EQ_STR`, ...),
in-place string/array accumulation (`ADD_*`, `APPEND_*`, copy-on-write safe),
and the VM skips `LABEL` pseudo-instructions at run time. Lexer primitives
`scan_span` / `scan_until` / `index_of` are native builtins. The optimizer has
a state-phase holographic tail-merge pass (`src/holo.rs`: key = viewType +
scope + static stack depth, cost = factorized mass, merge only balanced pure
windows ending in a terminator). Diagnostics: `LUCK_PROFILE=1`,
`LUCK_SAMPLE=1`, `LUCK_HOLO=1`.
Native backend (AOT): `lk compile prog.lk --target rust -o prog.rs` emits Rust
source for the integer/string/array/control-flow subset (covers `luckc.lk`),
then `rustc -O prog.rs -o prog` builds a native binary. Measured timings are
recorded in `docs/BENCHMARKS.md` (no machine-specific numbers in README).
- **Engineering**: pure safe Rust, no `unsafe` (`#![forbid(unsafe_code)]`), no
  third-party crates; build artifacts are textual assembly.
- **I/O**: `read_file(path)` (≤ 64 MB), `write_file(path, text)` → bytes,
  `file_exists(path)`, `env(name)`. `pi`/`tau`/`e` are reserved constants and
  cannot be declared as variables or parameters (static error).

## Build package (`lucky/`) and self-hosting

`luck build <file.lk> [--dir lucky] [--target asm|rust]` writes a
content-addressed build package into `lucky/` (the Luck analogue of Rust's
`target/`): artifacts are `<stem>-<hash16>.lasm` for Luck-ASM or
`<stem>-<hash16>.rs` for native Rust, plus `manifest.tsv`. The cache key is the
SHA-256 of compiler version + target + source bytes + recursively scanned
`import` dependency bytes. A cache hit skips parsing and compilation entirely,
but still validates the manifest artifact digest and, for Luck-ASM, re-runs
`parse_asm` + `verify_asm`; corrupt artifacts are rebuilt. Writes are atomic and
`luck clean [--dir lucky]` removes the package. The `lucky/` integer-cache
hardening files (`hull_v3_*.lasm`) remain separate from this build package.

`examples/selfhost/luckc.lk` is a compiler written in Luck (functions, recursion,
strings, arrays, `and`/`or`/`not`, builtins, file I/O) that compiles a fragment
of Luck to Luck-ASM. Self-hosting fixpoint, run on the server:

```
LUCK_SRC=examples/selfhost/luckc.lk LUCK_OUT=lucky/luckc_s1.lasm LUCK_MAX_STEPS=200000000 \
  lk run examples/selfhost/luckc.lk
LUCK_SRC=examples/selfhost/luckc.lk LUCK_OUT=lucky/luckc_s2.lasm LUCK_MAX_STEPS=500000000 \
  lk run lucky/luckc_s1.lasm
cmp lucky/luckc_s1.lasm lucky/luckc_s2.lasm   # byte-identical fixpoint
```

The fragment excludes structs, tensors, modules, `for`/`break`/`continue`,
`repeat`, phase/field/gravity statements and P-NP/sector builtins; declarations
inside functions are function-scoped; `luckc` is a single-pass code generator
without the Rust pipeline's analyzer/optimizer, and self-compilation takes ~5 s
on the stack VM (hence the raised `LUCK_MAX_STEPS`). `examples/luck_in_luck.lk`
is the smaller level-0 bootstrap (embedded source string).

## Boundaries

- Formulas and sector layers are exact algebraic model checks, not claims of a
  physical experiment or hardware control.
- Float/complex results are approximate; larger eigenproblems use numerical
  Jacobi approximations with reported residuals. The exact layer stays exact
  rational; gradual annotations are conservative (unknown types fall back to
  runtime checks), and `match` is a control-flow lowering without a full
  exhaustiveness checker.
- The assembly backend is a portable stack VM, not native machine-code generation.
- Resource budgets (`LUCK_MAX_STEPS`, `LUCK_MAX_STACK`, `LUCK_MAX_CALL_DEPTH`,
  `LUCK_MAX_OUTPUTS`, `LUCK_MAX_VALUE_BITS`) apply on every execution path,
  including linked-IR execution; optimization never bypasses `verify_asm`.
- P-NP and finite-grid structures stay exact within finite algebra, with explicit
  errors beyond their size limits.

## License

MIT — see [LICENSE](LICENSE).

## Cache / serve hardening
- Cache files: `;LUCK3 <len> <mac32hex>\n<body>` under `lucky/hull_v3_*.lasm`; `mac32hex` = two SipHash-2-4 tags with a per-project random 32-byte key at `lucky/.cache_key` (mode 0600, `lucky/` mode 0700). Reads validate header, byte length and keyed MAC; mismatch/corruption/tamper -> cache miss -> recompile. Writes are atomic (`tmp.<pid>` mode 0600 + rename).
- Threat boundary: protects against other OS users/processes and cache corruption when `lucky/.cache_key` is user-private; a same-UID attacker who can read the key or replace the compiler binary is outside this boundary.
- Cache key: token-stream key is dual 64-bit FNV (128-bit) with token count; `token_key_scan` single-pass normalization for comments/whitespace; cache namespace v3.
- `LUCK_SERVE_SOCKET=/path` exposes serve over a Unix domain socket with mode 0600 (one connection at a time, per-request fresh State); `LUCK_SERVE_ROOT=/dir` confines both src and out paths via canonicalize check; `LUCK_SERVE_MAX_SRC` caps source size (default 16MB). `LUCK_SERVE=1` stdin mode remains for local single-user use.
- Kernel-level sandbox (`LUCK_SERVE_SANDBOX=1`, Linux x86_64): each request is compiled by a child launcher `scripts/luck-sandbox-worker.py` that applies Landlock FS whitelist (only the per-request sandbox dir is writable; /usr,/lib,/lib64,/bin,/sbin,/etc/ld.so.cache read-only; everything else denied), drops to UID/GID 65534 (nobody), sets no_new_privs + seccomp BPF denylist (sockets, mount/namespaces, ptrace, modules, keyring, bpf, io_uring, perf, ...), sets rlimits (CPU/FSIZE/NOFILE/CORE), clears env, execs the compiler on a copy of src, then the parent copies out back after symlink checks. Requires `LUCK_SERVE_ROOT` (canonicalized src/out confinement) and cache is disabled inside the child. Verified: read /etc/hostname -> EACCES, write /tmp -> EACCES (file not created), socket() -> EPERM, normal compile output byte-identical; cost ~19-21ms/request (process+python startup) vs 0.26ms in-process.
- Without the sandbox flag, serve still runs Luck code in the server UID: use `LUCK_SERVE_SANDBOX=1` for untrusted input or run one server per OS user.
