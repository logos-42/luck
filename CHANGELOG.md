# Changelog

## v0.2.0-rc.2 (release candidate)

### Tooling: `luck app fmt`, `luck lsp` (P1 first increment)

- Add `luck app fmt <file.lk> [--check|--write|--force]`: canonical AST-based
  formatting (order `state` → `fn` → `component` → `screen`), idempotent, with a
  comment-loss guard (`--write` refuses when the file has comment lines unless
  `--force`).
- Add `luck lsp`: experimental stdio JSON-RPC language server (no third-party
  crates) with `textDocument/didOpen|didChange|didClose`, publishDiagnostics for
  core and app files, `textDocument/formatting`, `textDocument/hover`,
  `textDocument/documentSymbol`, `textDocument/completion`.
- Tests: `tests/lsp.rs` (spawns the real binary over stdio), formatter test in
  `tests/cli_app.rs`.

### Embedded C target — Phase 2 acceptance (software side)

- Add `src/cgen.rs` and `luck compile <file.lk> --target c -o out.c`: C99 output
  for the control subset with a fixed-point Q32.32 numeric policy, strings,
  arrays, control flow, functions, and the `hw_*` simulator contract
  reimplemented in C (same safety envelope, saturation, fault and fail-closed
  behaviour as `src/hw.rs`).
- Unsupported constructs (`goal_*` persistence, physics/tensor statements,
  structs, other math builtins) are explicit compile errors, never silent
  fallbacks.
- Add `scripts/phase2_accept.sh` and `tests/c_target.rs`:
  `examples/hw_sim.lk` and `examples/c_target_control.lk` must produce
  byte-identical output on the VM simulator and on the compiled C binary.
- Add `examples/c_target_control.lk` (simulator calibration/faults, control
  stdlib, loops, arrays, strings).
- `clicache::compile_cache_key` now includes `cgen::CGEN_VERSION` so C-backend
  changes invalidate `luck compile` cache entries.
- CI runs the Phase 2 acceptance step.

### Cleanups / fixes

- Clear all 10 library build warnings. The `asm.rs` verifier arm that shadowed
  the local-name checks for `STORE_LOCAL_CMP_J`, `STORE_LOCAL_EQ_STR_J`,
  `INDEX_GET_IMM_STORE`, `INDEX_GG_STORE_EQ_STR_J` and `CHAR_CLASS_STORE_J` was
  reordered, so those checks now actually run; dead fields/methods removed from
  `holo.rs`, `rustgen.rs`, `typedgen.rs`.
- `scripts/test_examples.sh` routes `examples/app/*.lk` through `luck app check`
  instead of `luck run` (this was the single cause of the red CI runs).
- `ROADMAP.md`/`ARCHITECTURE.md` status and the docs support matrix updated
  (C target column, `src/cgen.rs`, `src/lsp.rs`).

## v0.2.0-rc.1 (release candidate)

### Hardware/software track (experimental)

- Add deterministic `gravity-field-sim` ABI in `src/hw.rs`:
  `hw_open`, `hw_write`, `hw_read`, `hw_step`, `hw_close`.
- Add `HARDWARE` effect bit; hardware calls are not optimized away as pure.
- Safety contract: setpoint in `[-1, 1]`, `dt` in `(0, 1]`, explicit saturation,
  fail-closed on unknown handle/channel/profile, use-after-close error.
- Add `tests/hw.rs`, `examples/hw_sim.lk`, `ROADMAP.md`,
  `docs/HARDWARE_ABI.md`; document VM/ASM/selfhost support and native limit.
- This is a simulator contract only; no physical device backend yet.

### Persistent goal (control layer, experimental)

- Add `src/goal.rs`: `goal_open`, `goal_set`, `goal_get`, `goal_step`,
  `goal_reset`, `goal_save`, `goal_exists`, `goal_close`.
- Goal fields: `name`, `target`, `tolerance`, `status` (`0` pending, `1`
  achieved), `steps`.
- Persistence: `lucky/goals/<name>.goal`, one `v1` tab-separated line, atomic
  temp-file + `fsync` + rename, `0700` directory / `0600` file on Unix.
- Add `PERSIST` effect bit; goal calls are never optimized away as pure.
- Fail-closed: malformed state, name mismatch, bad status, negative tolerance,
  ASCII-only name check, path traversal rejection, unknown handle/field.
- Add `tests/goal.rs`, `examples/goal_sim.lk`, `docs/GOAL_ABI.md`, and roadmap
  Phase 0.5.
- Boundaries: one writer, no failed state, no physical device backend; native
  Rust backend does not support `goal_*` yet.

### Capabilities, budgets, control stdlib, profiles (Phase 1–5 first increment)

- Add `src/capabilities.rs`: `luck.caps` manifest with `hw`, `goal`, and
  `budget hw_calls`/`goal_steps`; runtime checks in `hw_open`/`goal_open`/
  `goal_exists`; per-run budget counters.
- Add `luck check --effects [--strict]` and effect fields in `--json`; strict
  mode requires a manifest with matching capabilities for HARDWARE/PERSIST.
- Extend hardware simulator: `hw_calibrate`, `hw_inject_fault`, calibrated
  `field`/`hw_step`, `raw_field`, `gain`, `offset`, `fault`, `fault_code`;
  faults `timeout`/`disconnect`/`bad_checksum` fail closed.
- Add `stdlib/control.lk` (clamp, first_order, within, deadband, pid_step),
  `examples/control_loop.lk`, `tests/control.rs`.
- Add `profiles/gravity-field-sim.caps`, `docs/CAPABILITIES.md`,
  `docs/HIL_PROTOCOL.md`, `docs/PRODUCTION.md`, and a `tests/hw.rs` calibration/
  fault contract.
- HIL physical serial/UART/I2C/SPI bridge is still a protocol/spec; no physical
  device backend yet.

### Luck App Web/PWA MVP (experimental)

- Add `src/app.rs`: app parser (`app`, `state`, `fn`, `screen`, UI nodes) and
  single-file HTML/JS emitter; no npm dependency.
- Add CLI: `luck app new <name>`, `luck app build <file.lk> [--out dist]`,
  `luck app dev <file.lk> [--out dist] [--port N]` (serves and rebuilds on
  request).
- Runtime: state, screens/navigation, input values, list rendering, storage,
  JSON, synchronous HTTP, and array/string helpers.
- Add `examples/app/todo.lk`, `tests/app.rs`, `tests/cli_app.rs`,
  `docs/APP_LANGUAGE.md`, and `APP_ROADMAP.md`.
- Verified with Node JS syntax check and Chromium headless render + add-item
  interaction.
- Boundaries: Web/PWA only; no native Android/iOS packaging, package manager,
  LSP/debugger, closures/classes/async in app code yet.

### Luck App production hardening (P0)

- `luck app build` now emits a multi-file app shell: `index.html`, `app.js`,
  `styles.css`, `manifest.webmanifest`, `sw.js`, `icon-192.png`, `icon-512.png`.
- Strict CSP (`script-src 'self'`, no inline JS/CSS, no `innerHTML`, no `eval`);
  external assets only.
- Runtime: async `fetch` with timeout for `http_get`/`http_post`; async generated
  handlers; visible error region (`role=alert`, `aria-live`) and Promise error
  handling.
- PWA: manifest, service worker network-first cache, offline shell, install
  metadata, 192/512 icons.
- Accessibility: `main` landmark, labeled inputs, `button type=button`,
  `:focus-visible`, semantic list, error live region.
- Dev server: serves app-shell files with MIME types and security headers
  (`CSP`, `X-Content-Type-Options`, `Referrer-Policy`, `X-Frame-Options`,
  `Permissions-Policy`).
- Add `PRODUCTION_ROADMAP.md` with stricter-than-baseline standards and
  P0–P3 gates.
- Verified: Node `--check`, Chromium headless render + add-item interaction,
  dev server header/content-type checks and manifest JSON validation.

### Luck App production hardening (P1–P3 partial)

- App language: `component` declarations/expansion; `map_new/get/set/has/delete/
  keys/values/size` helpers; runtime initialized before state declarations.
- App tooling: `luck app check <file> [--json]` validates duplicate names,
  button handlers, navigate targets, list state names, and component references.
- Dev server: `/dev.js` + `__luck_version` polling live reload; production build
  does not include the dev script.
- Router: hash routes with `history.pushState`, `popstate` back/forward, deep
  links, and first-screen fallback.
- Example: `examples/app/notes.lk` (components, maps, hash routing).
- Tests: 104 passing (app/CLI tests cover components, maps, validation).
- Still not implemented: closures/classes/try-catch/module imports, fmt/test/
  LSP/DAP/package manager, auth/i18n/offline sync, native mobile/desktop
  packaging, CI/Lighthouse/Playwright/SBOM.

## v0.1.4

### Added
- One-line curl installer (`scripts/install.sh`) with prebuilt release asset
  download + `.sha256` verification, source tarball fallback with optional
  `LUCK_TARBALL_SHA256`, rustup bootstrap, `luck` + `lk` install, PATH update.
- `scripts/build.sh` local build helper; `scripts/release.sh` asset builder
  (`dist/luck-<os>-<arch>.tar.gz` + `.sha256`, optional `gh` upload).
- `luck selfhost <file.lk> [-o out.asm]`: embedded Luck-written compiler asm
  (`bootstrap/luckc_boot.lasm`) executed on the VM; no rustc/cargo/target.
- `.lk` source extension everywhere (was `.luck`).
- CLI simplification: `luck run` auto-detects source vs assembly (`.lasm`/`.asm`);
  default `luck compile` target is `asm`; `verify`/`opt`; aliases `r c b s boot sh`;
  legacy `run-asm`/`verify-asm`/`asm-opt` kept as deprecated aliases.
- `luck --version` now prints `luck 0.1.4 (asm-isa 1, cache 3)`; version
  constants in `src/lib.rs`; `rust-version = "1.75"`.
- Explicit `luck selfhost` boundary errors for unsupported fragment constructs.
- `SPEC.md` (English + 中文), `ARCHITECTURE.md`, `COMPAT.md`, `QUICKSTART.md`,
  `MAINTAINING.md`, `docs/EXAMPLES.md`, `docs/BENCHMARKS.md`.
- `conformance/` suite (8 cases × VM/ASM/native/selfhost), `tests/conformance.rs`,
  `tests/robustness.rs` (parser fuzz + cache MAC/permissions/corruption recovery),
  `scripts/conformance.sh`, `scripts/bench_user.py`, `scripts/test_sandbox_smoke.sh`.
- Cache hardening: `;LUCK3 <len> <siphash128>` header, `lucky/.cache_key`
  (0600, `lucky/` 0700), atomic mode-0600 writes, dual 64-bit token hash,
  parallel function cache reads, single-block append.
- Serve sandbox: Unix socket 0600, `LUCK_SERVE_ROOT` path confinement,
  kernel Landlock + uid 65534 + seccomp BPF + rlimits worker.
- CI: conformance, selfhost fixpoint without rustc, example regression,
  sandbox smoke, installer smoke.

### Changed
- `luck compile` default target `plan` → `asm` (`--target plan` still available).
- README machine-specific timing/instruction numbers moved to `docs/BENCHMARKS.md`.
- `luck selfhost` rejects unsupported constructs before invoking the embedded
  compiler.

### Convex-hull closure borrowed from P-NP (post-v0.1.4 master)

- New hull builtins from `PhaseSquareTriangulation`, `PhaseBellPolytope`/
  `Duality`/`Bell3`, `HullFacetCompleteness`, `ScaleQuotientSphere`,
  `FeatureTarget`: square weights/forced weight/sign, Bell/Bell3 facet checks
  and active corners, scaled vertex weights, facet-independence witness, Doob
  quadratic-variation residual/check, frequency quotient (same freq != same
  point), sphere convex-combination check, disjoint-block O(1) join,
  feature classification and odd-energy screening.
- Scalar hull builtins are constant-folded in `src/constfold.rs` (compile-time
  P-NP hull evaluation; measured 5.7x fewer dynamic instructions / ~7.5x faster
  on a constant-hull loop, see `docs/BENCHMARKS.md`).
- Cache identity regression: `token_cache_key` is phase/order sensitive; the
  P-NP frequency-quotient negative result is enforced by a robustness test.
- Tests: `tests/hull_closure.rs` (closure builtins + constant folding),
  `tests/robustness.rs` (phase-sensitive cache key), `examples/hull_closure.lk`.

### Host CLI compile cache (post-v0.1.4 master)

- `luck compile` now has a persistent normalized token-stream cache
  (`lucky/cli_v1_*.lasm`, same `;LUCK3` keyed-MAC format/atomic writes as the
  native cache): comments/whitespace edits hit the same entry, token
  order/phase is part of the key, `--no-cache`/`LUCK_NO_CACHE=1` bypasses,
  `--stats` always runs full pipeline.
- Fixed token count mixing in `token_key_scan`/`normalized_token_key` (was
  mixing source byte length, which broke comment-only cache hits when comment
  length changed).
- Measured on server (load ~180): 1047-line `.lk` cold `luck compile --no-cache`
  9.25 ms median vs warm cache hit 1.81 ms median wall (1.51 ms min; process
  startup floor `luck --version` 1.35 ms median; cache-hit compile work itself
  ~0.3-0.4 ms). `tests/cli_cache.rs` covers hit, comment edit, code edit,
  corruption recovery, permissions, `--no-cache`, `--stats`.

## v0.1.3 and earlier
- Effect-aware optimizer, native caching, gradual typing (`typing.rs`),
  linked ASM execution, holographic optimizer pass, knowledge hull / energy /
  phase / sectors / P-NP builtins, self-hosting `luckc.lk` fixpoint.
