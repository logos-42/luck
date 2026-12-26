# Luck

[English](README.md) | [简体中文](README.zh-CN.md)

Luck is a **phase-vibration-rooted gravity-control and mathematical programming
language** with a verified stack-assembly backend. It supports exact
arbitrary-precision rationals, IEEE-754 floats, and complex numbers, and
provides the `luck` (short alias `lk`) command-line tool.

It is a formal algebra and mathematical-programming language, **not** a hardware
controller or an experimental report.

## Language overview

- **Gravity-control statements**: `field`, `region`, `snapshot`, `mu`, `phase`,
  `param kappa`, `flatten R [on F]`, `update M using R from S [on F]`,
  `shift p by delta`, `repeat N { ... }`.
- **Programming**: `let`/`set` (including `+= -= *= /= %= **=`), `if`/`else`,
  `while`, `for` ranges and iterables, `break`/`continue`, recursive functions,
  arrays, strings, structs, tensors, comments, and assertions.
- **Modules**: `module`, `pub`, `use`/`pub use`, glob imports,
  `self`/`super`/`crate`, and `import "relative/file.luck"`.
- **Numbers**: exact arbitrary-precision rationals, floats, complex numbers,
  transcendentals, and mixed arithmetic promotion.
- **Math**: geometry, determinants up to rank 32, arbitrary-rank tensors,
  Lorentz/Gordon metric helpers, phase-vibration queries, spectral/mass
  calculations, differential geometry, and field PDE helpers.
- **Runtime**: static analysis, semantics-preserving optimizer (including
  compile-time folding of constant P-NP/sector queries), verifiable
  stack-assembly backend, and resource limits.

Core phase-vibration relations:

- `closure(t)` — bosonic (`+1`), fermionic (`-1`), or open (`0`) phase closure.
- `spinor_sign(t)` — half-angle spinor sector (`U(2*pi) = -I`, `U(4*pi) = +I`).
- `rci M = mu / (1 - mu)`, `pass3(mu, sigma)`, `defect_mu(base, coupling, D)`.
- `flow_deviation`, `proper_time`, `gordon_proper_time`, `gordon_tt`.
- `rank2_mass_sq`, `capacity`, `holo_ok`, `min_depth`, `freq_depth`,
  `energy_min`, `min_energy_budget`.

Four-force sector layer (all four interactions as readout sectors of the single
flow field `C`; available as high-level builtins and Luck-ASM opcodes):

- **Gravity = flow inhomogeneity**: `tidal_gradient(v1, v2, d) = (v2 - v1)/d`
  alongside the existing `flatten`/`energy`/`mu`/`gordon_*` layer.
- **EM = U(1)**: `charge_flux(field)`, `flow_electric(prev, next, dt)` for
  `E = -∂t C`, `lorentz_force(q, ex,ey,ez, bx,by,bz, vx,vy,vz)` (3-array),
  `lorentz_power(q, ex,ey,ez, vx,vy,vz)`, `wilson_loop(turns)`,
  `gauge_phase_sum(turns)`, `ab_phase(q, flux, hbar)`.
- **Weak = SU(2)**: `pauli(i)`, `su2_bracket(i, j) = [T_i, T_j]` with
  `T_i = σ_i/2`, `hypercharge(q, t3) = 2*(q - t3)`, `weak_charge(t3, y)`.
- **Strong = SU(3)**: `gell_mann(a)` (exact rational basis, `T_8 = diag(1,1,-2)`
  `= √3·λ_8`), `su3_bracket(a, b)`, `color_triality(r, g, b) = (r+g+b) mod 3`,
  `color_singlet(r, g, b)`.
- **Couplings**: `running_coupling(alpha, beta0, log_mu)`,
  `coupling_ratio(g1, g2)`.
- **ASM opcodes**: `LORENTZ_FORCE`, `LORENTZ_POWER`, `CHARGE_FLUX`,
  `WILSON_LOOP`, `HYPERCHARGE`, `WEAK_CHARGE`, `COLOR_SINGLET`,
  `COLOR_TRIALITY`, `TIDAL_GRADIENT` (stack-checked by `verify-asm`).

Constant folding: the optimizer evaluates pure builtins with constant arguments
(P-NP Walsh/NOR finite-grid masses, branch potentials, `ZMod` cycle phases,
sector algebra) at compile time, so constant branch conditions become literal
jumps, `repeat 0` / `while <const false>` are dropped, and unfolded builtins
disappear from `--stats`. Runtime errors of a folded query are never swallowed
(an erroring query is left unfolded), and `print` labels stay verbatim.

Phase bottom layer (the bottom of the flow-space ontology is phase vibration —
the neutrino phase; all in turns `turns = θ/2π`): `phase_canon(t)` = `t mod 1`,
`phase_winding(t)` = `floor(t)`, `phase_order(t)` = exact order in U(1)
(denominator of the reduced fraction; 0 for non-rational floats),
`phase_quantized(t, q)` = `q·t ∈ ℤ` (ties to P-NP `ZMod q`), `phase_majorana(t)`
= self-conjugate phase `2t ∈ ℤ`, `phase_conj(t)` = `-t mod 1`,
`phase_diff(a, b)`, and `flavor_osc(mixing, phase)` =
`sin²(2π·mixing)·sin²(2π·phase)` (two-flavour neutrino oscillation, exact at
1/8-turn multiples). ASM opcodes: `PHASE_CANON`, `PHASE_WINDING`,
`PHASE_ORDER`, `PHASE_CONJ`, `PHASE_MAJORANA`, `PHASE_DIFF`, `PHASE_QUANTIZED`,
`FLAVOR_OSC`. See `examples/phase_bottom.luck`.

For the underlying formulas and Lean references, see the source and comments in
[`src/ops.rs`](src/ops.rs), [`src/asm.rs`](src/asm.rs), and the source tree.

## Build package (`lucky/`) and memory safety

`luck build <file.luck> [--dir lucky] [--json]` writes a content-addressed build
package into `lucky/` (the Luck analogue of Rust's `target/`):

- cache key = SHA-256 over compiler version + target + parsed, import-resolved
  program text (comments/whitespace do not change it; any statement, literal,
  module or import change does);
- artifact = `<stem>-<hash16>.lasm` (verified Luck-ASM text), index =
  `lucky/manifest.tsv`;
- an up-to-date entry is reused after re-verifying the artifact (`parse_asm` +
  `verify_asm`); a corrupt or hand-edited artifact is rebuilt, never trusted;
  writes are atomic (temp file + rename);
- `luck clean [--dir lucky]` removes the package and refuses directories that
  are not build packages;
- memory safety: `luck` is pure safe Rust — `#![forbid(unsafe_code)]` on the
  library and binary, no third-party crates, so out-of-bounds/use-after-free
  cannot occur without an `unsafe` block (there is none). User-input errors
  (division by zero, domain/size errors, stack underflow, `LUCK_MAX_*` budgets)
  are `Result` errors, not panics. The compiler binary is ~2.4 MB and each
  `.lasm` artifact is a few-to-tens of KB of text (no native code generation),
  so build packages stay small.

## Self-hosting bootstrap (level 0)

`examples/luck_in_luck.luck` is a compiler written in Luck that compiles a
mini-Luck subset (`let`/`set`/`print`/`assert`/`if`/`while`; integer
expressions with `+ - * / %`, comparisons, parentheses, unary minus) into
Luck-ASM text. Run it in the Luck VM, take the text between
`===LUCKASM_BEGIN===` / `===LUCKASM_END===`, then verify and execute it:

```
luck run examples/luck_in_luck.luck --no-summary
luck verify-asm out.lasm
luck run-asm out.lasm
```

The generated ASM for the embedded Fibonacci program prints `a = 55` and
`b + a = 144`. This is bootstrap level 0: the compiler itself is ordinary Luck
(functions, arrays, strings) while the subset it compiles is a strict fragment
of it; full self-hosting would need the subset to cover strings/arrays/functions
and the language to expose file I/O. It is a real end-to-end self-host check of
the pipeline: Luck source → Luck-written compiler running on the Luck VM →
textual Luck-ASM → verified and executed by the same VM.

## Performance

The compiler and VM are deterministic, and exact arithmetic stays exact up to
the configured `LUCK_MAX_VALUE_BITS` limit. `luck build` turns a rebuild into a
cache hit (artifact re-verification) when the program's content hash is
unchanged.

## Boundary

- The phase-vibration and gravity-control formulas are exact algebraic model
  checks; they do not claim that a physical experiment or hardware controller
  realizes the model.
- Float/complex results are approximate IEEE-754 values. Symmetric eigenproblems
  larger than 2×2 use numerical Jacobi approximations with reported residuals.
- The four-force layer is exact matrix/vector algebra in a model readout, not
  a controller: `charge_flux` is a 1D discrete Gauss flux, `flow_electric` a
  finite-difference `-∂t C`, `tidal_gradient` a 1D shear, the SU(3) basis is
  unnormalised (`T_8 = √3·λ_8`), `color_singlet` is the baryon-type equal-colour
  condition, and entries containing `i` use the complex IEEE-754 branch.
- The assembly backend is a portable stack VM, not native machine-code
  generation.
- P-NP and finite-grid structures are exact where finite algebra applies, with
  explicit size limits and errors instead of silent truncation.

## License

MIT — see [LICENSE](LICENSE).
