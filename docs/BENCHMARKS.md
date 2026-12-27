# Luck Benchmarks

Machine-specific numbers live here (not in README) and are generated with
`scripts/bench_user.py`. Re-run on the target host before making performance
claims.

## User-visible compile budget

Budget: cold compile of a ~1000-line `.lk` with `luck compile --target asm`
must be **< 50 ms**; a single-line edit compile must be **< 15 ms** (includes
process startup; measured through the CLI, not the resident serve experiment).

Latest run (server Linux x86_64, shared host — note high loadavg):

```
## Luck user-visible compile benchmark

- Luck: `luck 0.1.4 (asm-isa 1, cache 3)` (rev ``)
- Host: Linux 6.8.0-111-generic / x86_64 / INTEL(R) XEON(R) SILVER 4510 / loadavg 19.84
- Program: 1047 lines, 16002 bytes (generated)
- Cold compile (`luck compile --target asm`): median **12.06 ms** (min 10.54, budget < 50.0 ms)
- Single-line edit compile: median **10.15 ms** (min 7.16, budget < 15.0 ms)
- Budget: PASS
```

Reproduce:

```sh
python3 scripts/bench_user.py            # human-readable Markdown report
python3 scripts/bench_user.py --json     # machine-readable
```

## Profiling tools

- `LUCK_PROFILE=1` — per-PC execution counts (VM).
- `LUCK_SAMPLE=1` — coarse time attribution to hot PCs.
- `LUCK_HOLO=1` — holographic optimizer tail-merge diagnostics.
- `luck bench <file.lk> --iterations N --json` — compile/run min/mean ns and
  instruction count for a single file.

## Self-host and experimental paths

The self-hosted compiler (`luck selfhost`) runs `bootstrap/luckc_boot.lasm` on
the VM; its fixpoint (`luck selfhost examples/selfhost/luckc.lk -o out` then
`cmp` against bootstrap) is verified in `cargo test`/CI and is byte-identical.
The resident serve/cache experiments (`LUCK_SERVE=1`, `LUCK_SERVE_SOCKET`,
`LUCK_SERVE_SANDBOX=1`) were measured separately during development and are
opt-in research paths, not part of the user-visible budget above.

## Hull-closure constant folding (P-NP convex-hull closure)

Borrowing the closed-form P-NP hull results (facet weights, square/cube
triangulation, disjoint component factorization) into `src/hull.rs` adds
scalar builtins that `src/constfold.rs` now evaluates at compile time. On a
20000-iteration loop calling 4 constant hull builtins (server Linux x86_64,
load ~20):

| variant | statically compiled instructions | VM dynamic instructions | run min |
|---|---|---|---|
| constant hull args (folded at compile time) | 17 | 120,009 | 9.6 ms |
| args loaded from an array (runtime builtins) | 51 | 680,015 | 72.3 ms |

=> 0 `BUILTIN hull_*` calls in the compiled asm, 5.7x fewer dynamic
instructions and ~7.5x faster run on this microbenchmark. Reproduce with the
programs in this section's git history (`/tmp/hb_fold.lk` vs `/tmp/hb_dyn.lk`).

## Host CLI compile cache (1047-line `.lk`)

Measured on server (Linux x86_64, shared host load ~180):

| path | wall min | wall median |
|---|---|---|
| `luck --version` (process/startup floor) | 1.23 ms | 1.35 ms |
| `luck compile --no-cache` (cold full pipeline) | 7.09 ms | 9.25 ms |
| `luck compile` cached hit | 1.51 ms | 1.81 ms |

The cached compile returns the asm after a normalized token-key scan + MAC
validation, so the compile work itself is ~0.3-0.4 ms (difference over the
startup floor); wall time below 1 ms is limited by OS process startup on this
loaded host (even `/bin/true` is ~0.8-1.1 ms). Use the resident serve/daemon
path when measuring in-process request latency.
