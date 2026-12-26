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

For the underlying formulas and Lean references, see the source and comments in
[`src/ops.rs`](src/ops.rs), [`src/asm.rs`](src/asm.rs), and the source tree.

## Performance

The compiler and VM are deterministic, and exact arithmetic stays exact up to
the configured `LUCK_MAX_VALUE_BITS` limit.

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
