# Luck

[English](README.md) | [简体中文](README.zh-CN.md)

Luck is a small Rust implementation of a **phase-vibration-rooted gravity-control
and mathematical programming language**, with a verified stack-assembly backend.
It has no third-party dependencies, and uses exact arbitrary-precision rationals
alongside IEEE-754 floats and complex numbers.

It is a formal algebra and mathematical-programming language, **not** a hardware
controller or an experimental report.

## Build and run

Requires Rust (stdlib only, no external crates).

```bash
cargo build --release
cargo test

./target/release/luck run examples/program.luck
./target/release/luck check examples/overlap.luck
./target/release/luck compile examples/program.luck --target asm
./target/release/luck run-asm examples/assembly_demo.asm
./target/release/luck run examples/four_forces.luck
./target/release/luck run-asm examples/forces_demo.asm
./target/release/luck bench examples/program.luck --iterations 1000
```

### CLI

| Command | Purpose |
|---|---|
| `run <file.luck> [--json] [--no-summary] [-v]` | execute a program |
| `check <file.luck> [--json]` | static analysis and optimized plan |
| `compile <file.luck> [--target plan\|asm] [--json] [--stats] [-o <file>]` | emit plan or Luck-ASM |
| `run-asm <file.asm>` | verify and execute Luck-ASM |
| `verify-asm <file.asm>` | statically verify Luck-ASM |
| `asm-opt <file.asm> [-o <file>]` | semantics-preserving ASM peephole optimizer |
| `fmt <file.luck> [--write\|--check]` | formatter / round-trip check |
| `bench <file.luck> [--iterations N] [--json]` | benchmark compilation and execution |
| `repl` | interactive REPL (`:help`, `:reset`, `:show`, `:quit`) |
| `version` | print version |

Runtime limits are controlled with `LUCK_MAX_STEPS`, `LUCK_MAX_STACK`,
`LUCK_MAX_CALL_DEPTH`, `LUCK_MAX_OUTPUTS`, and `LUCK_MAX_VALUE_BITS`.

## Quick example

```luck
phase p = 0
mu m = 0

assert closure(p) == 1
shift p by 1/2
assert closure(p) == -1
assert spinor_sign(p) == 0
shift p by 1/2
assert spinor_sign(p) == -1      # U(2*pi) = -I
shift p by 1
assert spinor_sign(p) == 1       # U(4*pi) = +I

field flow = [0, 1, 0]
region A = {0, 1}
region B = {1, 2}
snapshot ref = flow

flatten A
update m using B from ref
assert mu m == 3/4
assert rci m == 3
```

## Language overview

- **Gravity-control statements**: `field`, `region`, `snapshot`, `mu`, `phase`,
  `param kappa`, `flatten R [on F]`, `update M using R from S [on F]`,
  `shift p by delta`, `repeat N { ... }`.
- **Programming**: `let`/`set` (including `+= -= *= /= %= **=`), `if`/`else`,
  `while`, `for` ranges and iterables, `break`/`continue`, recursive functions,
  arrays, strings, structs, tensors, comments, and assertions.
- **Modules**: Rust-style `module`, `pub`, `use`/`pub use`, glob imports,
  `self`/`super`/`crate`, and `import "relative/file.luck"`.
- **Numbers**: exact arbitrary-precision rationals, floats, complex numbers,
  transcendentals, and mixed arithmetic promotion.
- **Math**: geometry, determinants up to rank 32, arbitrary-rank tensors,
  Lorentz/Gordon metric helpers, phase-vibration queries, spectral/mass
  calculations, differential geometry, and field PDE helpers.
- **Runtime**: static analysis, semantics-preserving optimizer (including
  compile-time folding of constant P-NP/sector queries), verifiable
  stack-assembly backend, resource limits, and `bench`/`compile --stats`.

Core phase-vibration relations:

- `closure(t)` — bosonic (`+1`), fermionic (`-1`), or open (`0`) phase closure.
- `spinor_sign(t)` — half-angle spinor sector (`U(2*pi) = -I`, `U(4*pi) = +I`).
- `rci M = mu / (1 - mu)`, `pass3(mu, sigma)`, `defect_mu(base, coupling, D)`.
- `flow_deviation`, `proper_time`, `gordon_proper_time`, `gordon_tt`.
- `rank2_mass_sq`, `capacity`, `holo_ok`, `min_depth`, `freq_depth`,
  `energy_min`, `min_energy_budget`.

Four-force sector layer (all four interactions as readout sectors of the single
flow field `C`; both high-level builtins and Luck-ASM opcodes):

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
jumps, `repeat 0` / `while <const false>` are dropped, and `--stats` shows
unfolded builtins gone. Runtime errors of a folded query are never swallowed
(an erroring query is left unfolded), and `print` labels stay verbatim.

For the underlying formulas and Lean references, see the source and comments in
[`src/ops.rs`](src/ops.rs), [`src/asm.rs`](src/asm.rs), and the example programs.

## Examples

| File | Demonstrates |
|---|---|
| `examples/phase_vibration.luck` | phase closure, spinor, `R_ci`, 3σ line, defect window, metric and holographic relations |
| `examples/geometry_math.luck` | exact numbers, complex math, vectors, determinants, Lorentz/Gordon metrics |
| `examples/phase_fields.luck` | directional phases, structs, tensors, PDEs, curvature |
| `examples/phase_spectrum.luck` | characteristic polynomials, spectra, mass ladders, flow advection |
| `examples/pnp_structures.luck` | P-NP polarity, winding, cycle phase, Walsh/NOR spectra, finite-grid mass |
| `examples/modules/main.luck` | modules, visibility, `use`, Luck-flavored module state |
| `examples/program.luck` | functions, recursion, loops, conditionals, exact math, gravity controls |
| `examples/control_flow.luck` | `for` ranges, `break`/`continue`, nested loops, built-ins |
| `examples/assembly_demo.asm` | hand-written Luck-ASM with loops, calls, assertions, output |
| `examples/four_forces.luck` | four-force sectors: gravity flow shear, EM Lorentz force/Wilson loop, SU(2) hypercharge, SU(3) commutators and colour, couplings |
| `examples/pnp_optimizer.luck` | compile-time folding of P-NP finite-grid branch potentials and `ZMod` phases; dead-branch elimination |
| `examples/forces_demo.asm` | hand-written Luck-ASM using the four-force sector opcodes |

## Performance

Run benchmarks in release mode:

```bash
cargo build --release
./target/release/luck bench examples/program.luck --iterations 1000
```

The compiler and VM are deterministic, and exact arithmetic stays exact up to
the configured `LUCK_MAX_VALUE_BITS` limit. Use `compile --stats` for per-stage
compilation timings.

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
