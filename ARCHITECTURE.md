# Luck Architecture

Status: v0.2.0-rc.1. Normative language details live in `SPEC.md`; CLI aliases in
`COMPAT.md`.

## Layering (single semantic source of truth)

```
.lk source
   │
   ├─ Rust host (reference implementation, src/*.rs)
   │    parser → analyzer → optimizer → asm compiler → verify-asm → VM
   │    ├─ `luck run` / `luck compile --target asm` / `luck run-asm`  (VM + Luck-ASM)
   │    ├─ `luck compile --target rust` (experimental AOT native backend:
   │    │    typedgen.rs default, rustgen.rs legacy fallback with LUCK_TYPED=0;
   │    │    emits Rust source, then external rustc)
   │    └─ `luck compile --target c` (embedded fixed-point target, src/cgen.rs:
   │         Q32.32 numbers + the hw_* simulator contract; needs a C compiler)
   │
   └─ Second implementation: Luck-written compiler
        examples/selfhost/luckc.lk  → bootstrap/luckc_boot.lasm
        `luck selfhost file.lk -o out.lasm` runs embedded asm on the VM
        (self-hosting fragment only; explicit unsupported-construct error)
```

- **Reference implementation**: Rust host (`parser.rs`, `analyzer.rs`,
  `optimizer.rs`, `asm.rs`). All semantic changes land here first and must be
  added to `SPEC.md` + `conformance/cases/`.
- **Second implementation**: `examples/selfhost/luckc.lk` covers the
  self-hosting fragment (functions/recursion/strings/arrays/control flow/
  builtins). It is kept byte-identical with `bootstrap/luckc_boot.lasm`
  (fixpoint test). New language features are *not* required to land in
  `luckc.lk` immediately; when they do, extend the conformance matrix.
- **Backend status**:
  - VM + Luck-ASM (`src/asm.rs`): default, verifiable, portable.
  - `typedgen.rs` (`--target rust`): static typed Rust emission, default native
    path; every backend must pass `conformance` cases marked `native` in
    `conformance/manifest.tsv`.
  - `rustgen.rs`: legacy/an experimental fallback selected by `LUCK_TYPED=0`.
    It is not the primary path; bug fixes go to `typedgen.rs` first.
- **Shared logic policy**: semantics live in Rust reference + `luckc.lk`;
  native emitters `typedgen.rs`/`rustgen.rs` duplicate codegen intentionally
  and are guarded by differential tests (`conformance`, `scripts/test_examples.sh`).
  Before adding a new backend or new semantic rule, add a conformance case and
  mark which paths must support it.

## Support matrix (features × paths)

| Feature | VM(`run` .lk) | ASM(`compile`→`run`) | native(`--target rust`) | selfhost | C(`--target c`) |
|---|---|---|---|---|---|
| exact arithmetic / strings / arrays | yes | yes | yes (subset) | yes | fixed-point Q32.32 |
| functions / recursion / if / while | yes | yes | yes | yes | yes |
| structs / tensors / modules / for / repeat | yes | yes | partial | no (explicit error) | for/repeat yes, structs no |
| phase / sectors / P-NP / hull builtins | yes | yes | fallback to rustgen/unsupported | no (explicit error) | no (explicit error) |
| hardware simulator (`hw_*` ABI) | yes | yes | no | yes | yes (C reimplementation) |
| persistent goal (`goal_*` ABI) | yes | yes | no | yes | no (explicit error) |
| serve cache (`LUCK_SERVE=1`, socket, sandbox) | n/a | native luckc generated binary only (experimental, opt-in) | | |
| Luck App (`luck app` Web/PWA) | separate frontend (`src/app.rs`); not a VM/ASM backend | | | |

## Experimental / optional subsystems (not core language)

- `src/hw.rs`: deterministic `gravity-field-sim` ABI (`hw_open`/`hw_write`/
  `hw_read`/`hw_step`/`hw_close`) with a `HARDWARE` effect bit. Simulator only;
  no physical device backend. See `ROADMAP.md` and `docs/HARDWARE_ABI.md`.
- `src/goal.rs`: persistent control-layer goal state (`goal_open`/`goal_set`/
  `goal_get`/`goal_step`/`goal_reset`/`goal_save`/`goal_exists`/`goal_close`)
  with `PERSIST`; atomic file `lucky/goals/<name>.goal`. See
  `docs/GOAL_ABI.md`.
- `src/capabilities.rs`: `luck.caps` capability/budget manifest; checked by
  `luck check --effects --strict` and enforced by `hw_*`/`goal_*` builtins.
  See `docs/CAPABILITIES.md` and `profiles/`.
- `src/cgen.rs`: embedded C target (`luck compile --target c`): fixed-point
  Q32.32 values, `hw_*` contract in C, explicit errors for everything outside
  the control subset. Acceptance: `scripts/phase2_accept.sh`, `tests/c_target.rs`.
- `src/lsp.rs`: experimental stdio language server (`luck lsp`): diagnostics
  (core + app), formatting, hover, document symbols, completion. No `goto`,
  rename or incremental sync yet.
- `src/app.rs`: experimental Luck App Web/PWA frontend (`luck app new|build|dev`),
  app DSL (`app`/`state`/`fn`/`screen`/UI nodes), inline HTML/JS runtime. This
  is separate from the formal/control VM path; see `docs/APP_LANGUAGE.md` and
  `APP_ROADMAP.md`.
- `LUCK_SERVE=1` / `LUCK_SERVE_SOCKET` / `LUCK_SERVE_SANDBOX=1` cache-heavy
  resident compile path (documented in README; requires generated native
  `luckc` binary, Linux Landlock + python3 for sandbox). Keep off by default.
- Caching: `lucky/hull_v3_*.lasm`, `;LUCK3 <len> <siphash128>` with per-project
  `lucky/.cache_key` (0600). Bump `CACHE_FORMAT_VERSION` on format changes.
- Performance budgets and profiling: `scripts/bench_user.py`,
  `LUCK_PROFILE=1`, `LUCK_SAMPLE=1`; results recorded in `docs/BENCHMARKS.md`.

## Repository map

- `src/` — Rust host (parser, analyzer, optimizer, asm, typedgen/rustgen,
  phase/sectors/pnp/energy/hull layers).
- `examples/` — `.lk` programs; `examples/selfhost/` self-host compiler and
  sandbox probes.
- `stdlib/` — control-layer standard library (`control.lk`).
- `profiles/` — versioned `luck.caps` target profiles.
- `bootstrap/luckc_boot.lasm` — checked-in self-host compiler asm (fixpoint).
- `conformance/` — cross-backend cases + expected outputs + manifest.
- `tests/` — Rust unit/integration (`lang.rs`), conformance driver,
  robustness/fuzz tests.
- `scripts/` — install, build, release, conformance, example regression,
  sandbox, benchmark, serve experiments.
- `docs/` — architecture, benchmarks, experimental design notes.
