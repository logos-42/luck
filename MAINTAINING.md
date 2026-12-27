# Maintaining / Contributing to Luck

## Cadence and commit rules (item 15 of the maintenance plan)

- One topic per commit; small diffs. Keep the message explaining *what changed,
  what is verified, what is left*.
- Before editing files that another agent may share, run `git status` and
  re-read the file; never `git add` whole directories when parallel work may
  exist — list files explicitly.
- Every 5–10 commits do a **subtraction pass**: remove dead code, unused
  aliases, superseded experiment code (per the project's "减法优先" rule).
- No new CLI aliases: add commands to `COMPAT.md` and freeze them; deprecate
  old ones rather than multiplying names.
- When modifying the tokenizer or comment syntax, update `token_key_scan`
  normalization and the cache tests together.

## Required verification gates

Run on the server (or CI) after any semantic/compiler change:

1. `cargo test --release` — unit + integration + conformance (`tests/conformance.rs`)
   + robustness (`tests/robustness.rs`, parser fuzz + cache corruption).
2. `scripts/conformance.sh` — VM, ASM, native (`--target rust`), selfhost.
3. `scripts/test_examples.sh` — full example regression + selfhost fixpoint.
4. Selfhost fixpoint without Rust on PATH:
   `env -i PATH=/usr/bin:/bin luck selfhost examples/selfhost/luckc.lk -o /tmp/b.lasm && cmp /tmp/b.lasm bootstrap/luckc_boot.lasm`.
5. `scripts/test_sandbox_smoke.sh` (Linux, root) for Landlock+uid+seccomp.
6. `scripts/bench_user.py` — user-visible budget (cold 1000-line compile < 50ms,
   edit < 15ms); record results in `docs/BENCHMARKS.md` when changing the
   compiler front-end.
7. Installer smoke: build a tarball, run `scripts/install.sh` with
   `LUCK_TARBALL_URL=file://...` and `LUCK_TARBALL_SHA256=...`.

If you change `examples/selfhost/luckc.lk` in a way that changes output, rebuild
`bootstrap/luckc_boot.lasm` and verify the fixpoint (`cmp`), otherwise CI fails.

## Where to change what

| Change | Files | Tests |
|---|---|---|
| language syntax/semantics | `SPEC.md`, `src/parser.rs`/`analyzer.rs`/`ops.rs` | `tests/lang.rs`, conformance case |
| compiler to ASM | `src/asm.rs` | `verify-asm`, conformance `asm` |
| native backend | `src/typedgen.rs` (default), `src/rustgen.rs` (legacy) | conformance `native` |
| Luck-written compiler (fragment) | `examples/selfhost/luckc.lk` + `bootstrap/luckc_boot.lasm` | selfhost fixpoint + conformance `selfhost` |
| cache format/MAC | `src/ops.rs`, `src/typedgen.rs`, `src/rustgen.rs` | `tests/robustness.rs` |
| CLI commands | `src/main.rs` | `COMPAT.md` |
| performance | `scripts/bench_user.py`, `docs/BENCHMARKS.md` | budget pass |
| sandbox/serve | `scripts/luck-sandbox-worker.py`, generated main | `scripts/test_sandbox_smoke.sh` |
| release/install | `Cargo.toml`, `scripts/install.sh`, `scripts/release.sh` | CI installer smoke |

## Error-message and boundary rules

- `luck selfhost` rejects unsupported constructs early with
  `selfhost: luckc fragment unsupported construct \`X\` ...`; do not let it
  fail later with a raw assembly verification error.
- Keep `luck run` auto-detection (`.lasm`/`.asm` → assembly, else source) as
  the single assembly entry point; legacy `run-asm` remains only as a deprecated alias.
- Update `SPEC.md` (English + 中文) whenever semantics, builtins, ISA, or error
  classes change; bump `ASM_ISA_VERSION` / `CACHE_FORMAT_VERSION` in `src/lib.rs`
  when applicable.

## Release checklist

1. `cargo test --release` + conformance + examples + selfhost fixpoint + installer smoke.
2. `./scripts/release.sh` builds `dist/luck-<os>-<arch>.tar.gz` + `.sha256`.
   `LUCK_UPLOAD=1 ./scripts/release.sh` uploads via `gh` to tag `v<version>`.
3. `git tag v<version> && git push origin v<version>`.
4. Update `CHANGELOG.md` and `docs/BENCHMARKS.md` with fresh measurements.
