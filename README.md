# Luck (Rust implementation)

Luck is a small executable **phase-vibration-rooted gravity-control and
mathematical programming language** plus a stack-assembly backend, built on the
formalizations in the ProjectionPhysics repository:

- `ProjectionPhysics/GravityControl.lean` — GCA0–GCA7
- `ProjectionPhysics/MuFieldCoupling.lean` — TD11–TD18
- `ProjectionPhysics/Explorations/PhaseToMuTransducer.lean` — `R_ci` readout
- `ProjectionPhysics/Explorations/PESLinearDefectMu.lean`,
  `PESDefectSignalWindow.lean` — linear defect window
- `ProjectionPhysics/SpaceMetric.lean`, `SpaceGravity.lean` — `u`, proper time,
  Gordon metric and weak-field matching
- `ProjectionPhysics/Explorations/QFTFlow.lean` — rank-N determinant mass relation
- `ProjectionPhysics/Explorations/PESHolographic*.lean` — capacity, compact
  frequency depth and energy budget
- `docs/whitepapers/phase_mu_unification_whitepaper.tex` — unified
  phase-vibration framework and falsifiable criteria
- local P-NP formalization (`Pnp/FirstCriticalPolarity.lean`,
  `Pnp/CircleInteractionPolarity.lean`, `Pnp/CircleTangentPolygonNoTriangle.lean`,
  `Pnp/HyperspherePhaseResonance.lean`, `Pnp/WalshSpectrum.lean`,
  `Pnp/NORFactorSpectrum.lean`, `Pnp/FactorizedSpectrumMass.lean`,
  `Pnp/FactorizedMassConservation.lean`) — polarity, winding, cycle phase,
  factorized Walsh spectra, and finite-grid mass

The implementation is **Rust** (stdlib only, no third-party crates). Its scalar
tower combines exact arbitrary-precision rationals, IEEE-754 floats, and complex
numbers, with transcendental, vector, determinant, spinor, and spacetime-metric
primitives. It is a formal algebra / mathematical-programming language,
**not** a hardware controller and **not** an experimental report.

## Phase-vibration root

The root object is the phase field. A Luck program can declare exact rational
phases measured in turns (`theta / (2*pi)`), shift them, and check the
phase-vibration predictions as exact algebraic relations:

```
phase closure sign:   closure(t)      # +1 bosonic, -1 fermionic, 0 open
half-angle spinor:    spinor_sign(t)  # U(2*pi) = -I, U(4*pi) = +I
mass-cancellation:    mu M, massfactor M, rci M
3-sigma decision:     threshold(sigma), pass3(mu, sigma)
defect window:        defect_mu(base, coupling, D)
space-flow deviation: flow_deviation(dx, dt, c), proper_time(dt, dx, c)
Gordon metric:        gordon_proper_time(dt, dx, v, c), gordon_tt(v, c)
rank-2 QFTFlow mass:  det2(a,b,c,d), rank2_mass_sq(p1x,p1y,p2x,p2y)
holographic capacity: capacity(q,N), holo_ok(L,d,q,N), min_depth(L,d),
                      freq_depth(R,Omega,c), energy_min(hbar,c,R,N),
                      min_energy_budget(hbar,c,R,L,d)
```

These are the falsifiable relations from the phase-vibration framework, with
exact rational arithmetic used wherever the relation is algebraic:

- **Phase closure / half-angle sector**: `closure(t)` distinguishes integer
  turns (bosonic, `+1`) from half-integer turns (fermionic, `-1`);
  `spinor_sign(t)` encodes the half-angle spinor endpoints
  `U(2*pi) = -I`, `U(4*pi) = I`.
- **`R_ci` readout bridge**:
  `R_ci(mu) = mu / (1 - mu)` and, for `mu' = mu + eta(1-mu)`,
  `R_ci(mu') = (R_ci(mu) + eta) / (1 - eta)`.
  A pure phase shift (`shift p by delta`) changes the phase variable but
  leaves `mu` and `R_ci` unchanged, so it cannot pass the `R_ci` bench.
- **3-sigma decision line**:
  `pass3(mu, sigma)` checks `3*sigma < R_ci(mu)`, equivalently (for
  `mu < 1`, `sigma > 0`) `mu > threshold(sigma)` where
  `threshold(sigma) = 3*sigma / (1 + 3*sigma)`.
- **Linear defect window**: `defect_mu(base, coupling, D)` computes
  `base + coupling * D`, so the pass condition is
  `coupling * D > threshold(sigma)` at zero base.
- **Space-flow deviation and metric**:
  `flow_deviation(dx, dt, c) = dx/dt - c`,
  `proper_time(dt, dx, c) = dt^2 - dx^2/c^2`,
  `gordon_proper_time(dt, dx, v, c) = dt^2 - (dx - v*dt)^2/c^2`,
  `gordon_tt(v, c) = 1 - v^2/c^2 = 1 - 2*Phi/c^2` with `Phi = v^2/2`.
  A photon comoving with the space flow (`dx = c*dt`) has zero proper time;
  a massive mode has positive proper time.
- **QFTFlow rank-2 mass relation**: `rank2_mass_sq` computes
  `|det_2|^2` on the real rational slice; `det2` exposes the underlying
  `2x2` determinant.
- **Holographic capacity and energy budget**:
  `holo_ok(L, d, q, N)` checks `L^d <= q^N`, `min_depth(L, d)` gives the
  smallest `N` with `L^d <= 2^N`, `freq_depth(R, Omega, c)` gives
  `floor(2*R*Omega/c) + 1`, and `min_energy_budget(hbar, c, R, L, d)` gives
  the minimum total-energy lower bound with `N = min_depth(L, d)`.

The language checks these formulas as exact algebraic statements; it does not
assert that a particular experimental apparatus has realized them.

## Build and run

```bash
cargo build --release
cargo test

./target/release/luck run examples/phase_vibration.luck
./target/release/luck run examples/geometry_math.luck
./target/release/luck run examples/phase_fields.luck
./target/release/luck run examples/phase_spectrum.luck
./target/release/luck run examples/modules/main.luck
./target/release/luck run examples/flat.luck
./target/release/luck check examples/overlap.luck
./target/release/luck compile examples/laminar.luck
./target/release/luck compile examples/program.luck --target asm
./target/release/luck compile examples/modules/main.luck --stats
./target/release/luck run-asm examples/assembly_demo.asm
./target/release/luck verify-asm examples/assembly_demo.asm
./target/release/luck fmt examples/geometry_math.luck --check
./target/release/luck bench examples/program.luck --iterations 1000
./target/release/luck repl
```

During development you can use `cargo run -- <command> ...` or
`./target/debug/luck ...`.

### CLI

| Command | Purpose |
|---|---|
| `run <file.luck> [--json] [--no-summary] [-v]` | execute a Luck program |
| `check <file.luck> [--json]` | run static analysis and show the optimized plan |
| `compile <file.luck> [--target plan\|asm] [--json] [--stats] [-o <file>]` | emit optimized Luck plan or Luck-ASM; `--stats` runs the full verified pipeline (parse → expand → analyze → optimize → ASM → verify) and prints per-stage nanosecond timings plus statement/module/function/instruction/label/builtin counts as JSON |
| `run-asm <file.asm> [--json] [--no-summary]` | assemble, verify, and execute Luck-ASM |
| `verify-asm <file.asm> [--json]` | statically verify labels, calls, builtin arities, scopes, field/region/mu/snapshot references, control-flow stack depths, and function returns |
| `asm-opt <file.asm> [-o <file>]` | verify, apply the semantics-preserving Luck-ASM peephole optimizer, verify again, and emit assembly |
| `fmt <file.luck> [--write\|--check]` | canonical formatter / round-trip check |
| `bench <file.luck> [--iterations N] [--json]` | benchmark the optimized Luck-ASM kernel (compile/run timings, steps, outputs) |
| `repl` | interactive read-eval-print loop (`:help`, `:reset`, `:show`, `:quit`) |
| `version` | print the Luck version |

Runtime resource limits are configured with environment variables:
`LUCK_MAX_STEPS` (default 1,000,000 instructions), `LUCK_MAX_STACK`
(65,536 values), `LUCK_MAX_CALL_DEPTH` (512 frames), `LUCK_MAX_OUTPUTS`
(100,000 lines), and `LUCK_MAX_VALUE_BITS` (1,000,000 bits for exact rational
values).

## Luck

A program declares a finite flow field, named control regions, snapshots, μ
states, phases, optional cost coefficient `kappa`, and then applies controls,
phase shifts, and ordinary scalar/control-flow code.

```luck
# examples/phase_vibration.luck (excerpt)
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
assert rci m == 0                # pure phase shift leaves R_ci unchanged

field flow = [0, 1, 0]
region A = {0, 1}
region B = {1, 2}
snapshot ref = flow
flatten A
update m using B from ref
assert mu m == 3/4
assert rci m == 3
assert pass3(3/4, 1) == 0        # boundary is strict
assert pass3(4/5, 1) == 1
```

### Field/control statements

| Statement | Meaning | Lean / algebra |
|---|---|---|
| `field name = [v0, v1, ...]` | finite flow field on `n` cells (exact integers/rationals/decimals) | finite site space |
| `region name = {0, 1, 3..5}` | control subset `A`; indices 0-based | `A ⊆ {0..n-1}` |
| `snapshot name = field` | frozen copy for baseline `Q_A(ref)` | reference field `v₀` |
| `mu name = value` | scalar state μ (normally `[0,1]`) | TD12–TD18 |
| `phase name = expr [along [d0, d1, ...]]` | phase variable in turns (`theta / (2*pi)`), optionally with a vibration direction | phase-vibration root |
| `shift name by delta` | pure phase translation; never changes `mu` or `R_ci` | `shiftPhase` no-response |
| `param kappa = value` | cost coefficient `κ > 0` | GCA7 |
| `flatten R [on F]` | `P_R`: set cells in `R` to their mean | GCA0–GCA2 |
| `update M using R from S [on F]` | `η = 1 − Q_R(F)/Q_R(S)`, `M ← M + η(1−M)` | TD11–TD18 |
| `assert field F == [...]` | exact field assertion | tests / proofs-by-run |
| `print expr` | print exact value / field | observability |
| `repeat N { ... }` | execute block `N` times | idempotence demos |

### Programming language features

| Construct | Syntax |
|---|---|
| scalar arithmetic | `+ - * / % **`, unary `-`, parentheses; exact `a/b`, decimal `0.25`, scientific `1e-3`, and imaginary `4i` literals; constants `pi`, `tau`, `e` |
| numeric tower | exact arbitrary-precision rationals, IEEE-754 floats, and complex numbers; mixed arithmetic promotes safely (rationals stay exact when both operands are rational) |
| variables | `let x = expr` (lexically scoped), `set x = expr`, compound assignments `+= -= *= /= %= **=` (including dotted module paths such as `mod.x += 1`) |
| comments | `// line comments`, nestable `/* block comments */`, and legacy `# line comments` |
| first-class data | arrays `[1, 2, 3]` (index, `len`, `append`, `concat`, `slice`, `range`, `sum`, `mean`, `get`), strings `"text"` (`+`, indexing, slicing), structs `Point { x: 1, y: 2 }` (`.field`, `["field"]`, `keys`, `has_field`, `type`), and `set field F = expr` |
| modules and imports | Rust-style modules: `module math { pub fn square(x) { ... } pub let scale = 3 }` with `math.square(4)` / `math.scale`; nested modules, `pub` visibility, `use` with aliases, nested groups, `self`/`super`/`crate` paths, glob `use module.*`, and `pub use` re-exports; `import "relative/file.luck"` recursively flattens files with cycle detection |
| phase variables | `phase p = expr`, `phase p = expr along [...]`, `shift p by delta`; phase values are first-class and direction-preserving |
| booleans | comparisons `== != < <= > >=`, `and`/`&&`, `or`/`||`, `not`/`!`, `true`/`false` |
| conditionals | `if cond { ... } else if ... { ... } else { ... }` |
| loops | `while cond { ... }`, fixed `repeat N { ... }`, `for i in a..b { ... }` (half-open), `for i in a..=b { ... }` (inclusive), and `for v in iterable { ... }` over arrays, strings, and tensors via `len`/indexing |
| loop control | `break`, `continue` (inside `while`, `repeat`, or `for`) |
| functions | `fn name(a, b) { ... return expr }`, recursion and nested calls |
| real/complex math | `abs`, `min`, `max`, `pow`, `sqrt`, `sin`, `cos`, `tan`, `asin`, `acos`, `atan`, `atan2`, `sinh`, `cosh`, `tanh`, `atanh`, `exp`, `ln`, `floor`, `ceil`, `round`, `sign`; `complex(re, im)`, `polar(r, turns)`, `re`, `im`, `conj`, `arg`, `norm_sq` |
| complex spinors | `cis_turns(t) = exp(2*pi*i*t)`, `spinor_u(t) = exp(pi*i*t)` (so `spinor_u(1) = -1` implements `U(2*pi) = -I`) |
| phase-vibration queries | `closure(t)`, `spinor_sign(t)`, `rci M`, `threshold(sigma)`, `pass3(mu, sigma)`, `defect_mu(base, coupling, D)` |
| Euclidean geometry | `dot2`, `dot3`, `dot_n(n, ...)`, `cross2`, `cross_x/y/z`, `norm2`, `norm3`, `dist2`, `dist3`, `gram_det2`, `det2`, `det3`, `det4`, `det_n(n, ...)` for arbitrary rank up to 32 (exact rational, float, or complex entries) |
| space-flow / metric | `flow_deviation(dx, dt, c)`, `proper_time(dt, dx, c)`, `gordon_proper_time(dt, dx, v, c)`, `gordon_tt(v, c)`, `gordon_tx(v, c)`, `gordon_xx(c)`, `gordon_det(v, c)`, `gamma(v, c)`, `rapidity(v, c)`, `lorentz_t(t, x, v, c)`, `lorentz_x(t, x, v, c)`, `minkowski_dot1(t1,x1,t2,x2,c)`, `minkowski_dot4(t1,x1,y1,z1,t2,x2,y2,z2,c)`, `geodesic_interval(dt,dx,dy,dz,c)`, `newtonian_phi(G,M,r)`, `escape_velocity(G,M,r)`, `orbital_velocity(G,M,r)`, `schwarzschild_radius(G,M,c)` |
| QFTFlow / holography | `rank2_mass_sq(p1x,p1y,p2x,p2y)`, `capacity(q,N)`, `holo_ok(L,d,q,N)`, `min_depth(L,d)`, `freq_depth(R,Omega,c)`, `energy_min(hbar,c,R,N)`, `min_energy_budget(hbar,c,R,L,d)` |
| directional phases / sections | `phase_along(turns, [dx, ...], [amplitude])`, `phase_turns`, `phase_direction`, `phase_amplitude`, `phase_projection(p, normal)`, `phase_rotate(value, turns)`, `section(p, normal)`, `section_phase`, `section_normal`, `combine_phases`, `phase_combine`, `combine_sections` |
| arbitrary-rank tensors | `tensor(shape, flat_data)`, `tensor_shape`, `tensor_rank`, `tensor_data`, `tensor_get` / `t[...]`, `tensor_update`, `tensor_add`, `tensor_scale`, `tensor_transpose`, `tensor_permute(t, axes)`, `tensor_reshape`, `tensor_contract(t, axis_a, axis_b)`, `tensor_dot(a, b)`, `tensor_det`, `tensor_trace`, `tensor_sum`, `tensor_norm`, `matmul`, `outer` |
| field simulation / PDE | `heat_step(field, rate)`, `diffuse(field, rate, steps)`, `pde_heat(field, rate, steps)`, `wave_step(current, previous, c, dt)`, `pde_wave(current, previous, c, dt, steps)`, `advect(field, velocity, dt)`, `advect_2d(field, vx, vy, rows, cols, dt)`, `gradient(field)`, `laplacian(field)`, `laplacian_2d(data, rows, cols)`, `divergence_2d(vx, vy, rows, cols)`, `curl_2d(vx, vy, rows, cols)`, `kinetic_energy(field)` |
| spectral / mass hierarchy | `char_poly(matrix)` (exact rational Faddeev–LeVerrier), `cayley_hamilton_residual(matrix)` (exact), `eigen_sym(matrix)` (symmetric Jacobi eigensolver with residual), `mass_spectrum(matrix)` (sorted eigenvalues, masses, gaps, inertia), `ring_mass_spectrum(n, stiffness, twist)` (phase-twisted ring modes), `mass_ladder(base, ratio, count)` (exact geometric hierarchy) |
| differential geometry / curvature | `christoffel_symbols(g, dg, dim)` (exact rational Gauss-Jordan inverse, returns `Γ^l_{ij}`), `gaussian_curvature(...)`, `scalar_curvature_2d(...)`, `mean_curvature(E,F,G,e,f,g)`, `gaussian_curvature_form(E,F,G,e,f,g)` |
| data validation | `assert_finite(x)`, `assert_len(x, n)`, `assert_in_range(x, lo, hi)`, `assert_shape(t, shape)`, `assert_close(a, b, tol)`, `close(a, b, tol)`, `validate_len(x, n)`, `is_number/string/array/struct/tensor/phase/section`, `is_finite`, `is_nan`, `all_finite` |
| gravity queries | `energy R [on F]`, `mu M`, `massfactor M`, `progress R from S [on F]`, `cost`, `steps`, `kappa` |

Variables in nested blocks are block-scoped; a `for` loop variable lives only in
its loop body and shadows an outer variable of the same name inside the loop.
Range endpoints are evaluated once, left to right, in the enclosing scope.
Functions see top-level globals; parameters and locals shadow globals. Phase
variables are also lexically scoped and are measured in turns, so `1` is a full
`2*pi` turn and `1/2` is `pi`.

### Numeric and geometry model

- Rational literals and rational arithmetic are exact and arbitrary precision
  (`2 ** 100` and `1/3 + 1/6` are exact).
- Decimal, scientific, and transcendental results are IEEE-754 floats; complex
  values arise from imaginary literals, `complex`, `sqrt` of negatives, or
  complex transcendental branches. Mixed rational/float/complex operations
  promote to float/complex; equality across rational/float compares the float
  value. Use rationals for exact proofs and floats/complex for analysis and
  geometry.
- `det_n(n, a11, ..., ann)` takes a row-major `n x n` matrix and works for any
  `0 <= n <= 32`, using exact Gaussian elimination on rationals and pivoted
  elimination on floats/complex values. `dot_n(n, a1, ..., an, b1, ..., bn)` is
  the matching rank-`n` inner product.
- First-class `tensor(shape, data)` values support arbitrary rank (bounded only
  by addressable memory and VM value-size limits): transpose/permute, reshape,
  contraction over any pair of axes, generalized dot, determinant, trace,
  elementwise arithmetic, and indexed updates all execute in the same VM as
  the high-level language.
- Arrays and tensors are immutable values; `append`, `concat`, `tensor_update`,
  and `set field` return/install new values instead of mutating shared state.
  Field simulation is written explicitly with `let`/`set`/loops and
  `heat_step`/`wave_step`/`set field`, keeping the optimizer's field/cost
  semantics untouched.
- Matrix built-ins accept a square rank-2 tensor, a nested square array, or a
  flat array whose length is a perfect square. `char_poly(M)` returns the exact
  monic coefficients `[1, c1, ..., cn]` of `lambda^n + c1*lambda^(n-1) + ... + cn`
  via Faddeev–LeVerrier, and `cayley_hamilton_residual(M)` evaluates `p(M)` by
  exact Horner arithmetic with the identity matrix; for symmetric 2x2 matrices,
  eigenvalues (and masses when square roots are rational) stay exact rational
  values, while general symmetric spectra use Jacobi rotations in IEEE-754 and
  report `residual`.
- `mass_spectrum(M)` treats a symmetric matrix as a squared-mass/coupling
  matrix and returns a `MassSpectrum` struct: sorted `eigenvalues`, their
  `masses = sqrt(lambda)`, consecutive `gaps`, exact `trace`/`determinant`,
  inertia counts `positive`/`zero`/`negative`, `residual`, and `zero_tolerance`.
  Negative eigenvalues produce complex masses via the numeric tower.
- `ring_mass_spectrum(n, stiffness, twist)` models a discrete spatial ring with
  phase twist in turns: `lambda_k = 2*stiffness*(1 - cos(2*pi*(k + twist)/n))`
  for `k = 0..n-1`, sorted together with original mode indices `modes`; its
  trace is exactly `2*stiffness*n`.
- `mass_ladder(base, ratio, count)` returns exact rational geometric levels
  `base * ratio^i` for `i < count` (all levels stay rational). `advect_2d`
  performs semi-Lagrangian bilinear advection on a row-major `rows x cols` grid
  with clamped (Neumann-style) boundaries, staying exact rational for rational
  inputs; `kinetic_energy(field)` returns `1/2 * sum(v_i^2)` over nested data.
- Geometry built-ins are ordinary expressions, so they compose with variables,
  functions, loops, conditionals, and both execution paths (high-level `run`
  and compiled Luck-ASM).

### P-NP mathematical structures

The `pnp_math` layer imports exact algebraic/structural ideas from the local
P-NP project. It is available identically in high-level Luck and Luck-ASM
(via `BUILTIN`), and all finite sums, modular arithmetic, spectrum evaluation,
and mass counts remain exact rationals/integers:

- **Motion phase, chirality, and guided energy**:
  `motion_phase(tx, spin)` returns a `MotionPhase` with `translation`, `spin`,
  and `chirality` (`+1` same / `-1` opposite, determined by sign of the two
  momenta; the P-NP two-direction case). `guided_energy(chirality, base, drift)`
  computes clockwise/counter-clockwise energies
  `(base + drift, base - drift)` for same chirality and swaps them for
  opposite. `flow_polarity(cw, ccw)` is `+1` if `cw > ccw`, `-1` if
  `cw < ccw`, and `0` on a tie. `resonance(tx, spin, base, drift)` requires
  `0 < drift` and combines phase, flow, and polarity in a `Resonance` struct.
  `vibration_mode(polarity)` builds the P-NP positive-drift vibration mode from
  polarity `+1` (same/true) or `-1` (opposite/false): translation `+1`, matching
  spin/chirality, base `0`, drift `1`, and the induced guided energy flow.
- **Circle interaction and winding**:
  `circle_interaction(old_cw, old_ccw, new_cw, new_ccw)` returns net energies,
  imbalance, and polarity (`+1` iff net clockwise is strictly greater, else
  `-1`, matching P-NP `interactionPolarity`). `winding(signs)` sums exact
  `±1` winding signs; `winding_harmony(signs)` is truthy iff the sum is zero.
  Non-`±1` entries are rejected.
- **Hypersphere plane rotation and discrete phase `ZMod q`**:
  `plane_rotate(turns, x, y)` and `hypersphere_step(turns, point)` rotate in
  the first coordinate plane (`x' = c x - s y`, `y' = s x + c y`, with
  `c = cos(2*pi*turns)`, `s = sin(2*pi*turns)`). Quarter-turn multiples stay
  exact rationals; other angles use IEEE-754 trigonometry.
  `multi_frequency_step(frequencies, tick, point)` rotates consecutive pairs
  `(x_i, y_i)` by `frequencies[i] * tick` turns and leaves trailing orthogonal
  coordinates unchanged, preserving the squared norm. `zmod(q, value)`,
  `zmod_phase(q, frequency, tick)`, `total_phase_at(q, frequencies, tick)`, and
  `phase_resonant(q, frequencies)` work in `ZMod q` with exact integer
  remainder. `cycle_phase(n, index, positive)` encodes P-NP's literal phase
  (`index` for positive, `-index` mod `n` for negative), `cycle_step(n, phase)`
  advances by one, and `cycle_phase_spectrum(n)` reports `3 mod n`,
  satisfiability, and the theorem boundary `triangle iff n = 3`
  (P-NP `CircleTangentSpectrum`).
- **Rolling contact**: `rolling_turns(r1, r2, turns1) = turns1 * r1 / r2` and
  `rolling_contact(r1, r2, turns1, turns2)` checks `r1*turns1 = r2*turns2`
  exactly.
- **Walsh/NOR factorized spectra and finite-grid mass**:
  a `SpectrumTerm { mask, coefficient }` evaluates as
  `coefficient * (-1)^(Σ_{i∈mask} bit_i)` (P-NP true = `-1`, false = `+1`).
  `walsh_char(mask, assignment)`, `spectrum_eval(spectrum, assignment)`,
  `factorized_spectrum_eval(factors, assignment)` evaluate exact integer
  polynomials; `factorized_spectrum_expand` expands factors (bounded to 4096
  terms), and `factorized_spectrum_storage` counts stored terms.
  `nor_factor_spectrum(a, b, c)` emits the four P-NP container patterns
  (locked / carries / open), `nor_factor_scale` gives scale `2/4/8`,
  `nor_holds(a, b, c, assignment)` checks `a = ¬(b ∨ c)`, and
  `nor_clause_factors(clauses)` builds per-clause factor spectra.
  `factorized_grid_frequency(n, clauses, partial)` counts exact satisfying
  assignments (`partial` entries `-1` unassigned, `0` false, `1` true);
  `factorized_grid_mass` multiplies by `norFactorScaleProduct`;
  `spectrum_grid_mass` sums the factorized spectrum over the finite grid.
  `factorized_mass_split(n, clauses, partial, var)` returns both branches and
  checks exact additive mass conservation; `factorized_branch_potential` is
  truthy iff the pinned branch has positive mass (P-NP positivity/state
  existence correspondence). `holographic_branch(n, clauses, partial, var)`
  implements P-NP `chosenBranch` (choose true iff the true branch has positive
  mass, otherwise false) and returns both branch masses, positivity flags,
  safety, polarity, and the selected positive-drift `VibrationMode`;
  `fixed_prefix_count(partial)` counts assigned (non-`-1`) entries. Finite-grid
  enumeration explicitly caps free variables at 16 (65,536 assignments) and
  reports an error beyond that rather than silently truncating.

### Semantics

For a region `A` and field `v`:

```
mean_A(v)  = (Σ_{i∈A} v_i) / |A|
P_A(v)_i   = mean_A(v)  if i ∈ A, else v_i
Q_A(v)     = Σ_{i∈A} (v_i − mean_A(v))²
η_A(v; v₀)= 1 − Q_A(v) / Q_A(v₀)        (requires Q_A(v₀) > 0)
μ'         = μ + η(1 − μ)
m_eff/m₀   = 1 − μ                       (AMC1)
R_ci(μ)    = μ / (1 − μ)                 (requires μ ≠ 1)
```

Cost ledger per `flatten`: `κ · Q_A(v_before) / 2` (GCA7). A second flatten of
an already-flat region costs zero; repeating a control is idempotent (GCA1).

### Modules, imports, and benchmarks

A module block is flattened into `module.member` names and resolved statically,
so members participate in the same scoping, analyzer, optimizer, and ASM
pipeline as ordinary top-level declarations. Modules follow Rust's model and
add Luck-specific physical declarations:

- **Items**: modules may declare `fn`, `let`, `phase`, `mu`, `field`, `region`,
  and `snapshot`, plus nested `module` blocks.
- **Visibility**: members are private by default; `pub` makes a function,
  value, module, or `use` re-export visible outside the defining module.
  Private-member access and private default-field leakage are rejected at
  compile time.
- **Paths and `use`**: module members are addressed as `a.b.member` (or
  `crate.a.b.member` from the crate root). `use a.b` binds `b`; `use a.b as c`
  aliases it; grouped and nested groups such as
  `use a.{b as x, c.{d, e as f}}` are supported; `self`/`super` and
  `use module.*` glob imports work; `pub use` re-exports members to callers.
- **Luck-flavored encapsulation**: module-owned `field flow` becomes the
  default field for regions declared in that module when `flatten R`/`energy R`
  omits `on F`; root-level programs still default to top-level `flow`.
  Module `mu`, `phase`, `snapshot`, and region state travel together, so a
  module can expose a physical workspace while keeping implementation helpers
  private.
- **Compile-time checks**: duplicate module members, unresolved `use` paths,
  cycles in alias/import resolution, wildcard imports of non-modules, and
  private access are static errors before optimization or ASM emission.

`import "relative/file.luck"` resolves imports relative to the importing file,
recursively, with cycle detection.

The `bench` CLI command (or `benchmark_file` / `benchmark_source` in the
library) times the compiled Luck-ASM kernel and reports compile time,
total/minimum/mean run time, step count, and output count.

### Compile speed verification

`CompileReport` / `compile_report_source` / `compile_report_file` (or the CLI
`compile <file> --stats`) run and verify the full pipeline and report
structured timing plus program-size metrics:

- stages: `parse`, `expand`, `analyze`, `optimize`, `compile`, `verify`, and
  `total` in nanoseconds;
- counts: source/expanded statements, modules, functions, ASM instructions,
  labels, and builtins;
- `compile_program` always runs `verify_asm` before returning, and `--stats`
  reports `"ok": true, "verified": true` so timing always reflects verified
  output. The integration suite checks deterministic instruction/label counts
  across repeated compilations and a bounded compile budget on a generated
  multi-module program.

### Static checks and optimizer

`check` / `compile` compute pairwise relations among all regions used by
`flatten`:

- **disjoint** or **nested** ⟹ region family is *laminar*; flatten controls
  commute as field maps (GCA6a/b).
- **partial overlap** ⟹ warning `GCA6c`: order is semantic; the analyzer will
  not reorder them.
- `update` reading a region intersected by a `flatten` ⟹ warning `TD17`:
  moving the update across the flatten changes η and μ.

The optimizer applies only field- and cost-preserving rewrites, recursively
through control-flow and function bodies:

- `P_A; P_A → P_A` (GCA1; second cost is zero)
- `P_A; P_B → P_B; P_A` for disjoint `A, B` (GCA6a)
- adjacent nested `P_A; P_B → P_big` (GCA6b; variance decomposition preserves
  the total ledger cost)

Nested controls separated by an `update` or other statement are never merged.
Phase declarations, shifts, and phase-vibration expressions are preserved
unchanged by the optimizer.

At the Luck-ASM layer, `optimize_asm` (used by `compile_program` and exposed
by `asm-opt`) performs only semantics-preserving peephole rewrites on small
exact numeric constants (64-bit folded-value budget), folds adjacent unary/binary
arithmetic, comparisons, logical `NOT`/`AND`/`OR`, and constant `JZ`/`JNZ`
branches whose condition fits that budget, and removes a `JMP` whose target is
the immediately following label. It never reorders, merges, or drops field
controls, phase operations, calls, I/O, assertions, or operations that can
error (division by zero, huge powers, domain errors). Because folding is capped
at 64 bits, a large intermediate such as `2 ** 1000` or a huge constant branch
condition is never hidden from `VmConfig::max_value_bits`; the VM reports the
resource-limit error exactly as in the unoptimized program. `compile_program`
verifies its optimized output before returning it, so a compiler bug cannot
produce unchecked assembly silently.

## Luck-ASM backend

`compile --target asm` lowers the optimized high-level program to a textual
stack assembly, and `run-asm` executes it on the built-in scalar VM (exact
rationals, floats, and complex numbers). The high-level `run` command also
executes by compiling to Luck-ASM and running that VM, so both paths share the
same semantics.

The assembler accepts `LABEL name`, `name:`, and inline labels such as
`loop: PUSH 1` / `done: HALT`. Before execution, `verify-asm` and the library
`verify_asm` check label/function uniqueness and jump/call targets, call arities,
declared builtin names/arities, field length agreement, region bounds, and all
field/region/mu/snapshot references. It also rejects duplicate `KAPPA`
declarations and `ASSERT_FIELD` value-count mismatches. The parser enforces
each instruction's operand count and rejects extra trailing tokens.

Stack and scope verification is control-flow sensitive: every reachable path is
checked for fixed stack underflow, conditional/`CALL`/`BUILTIN` operand depth,
inconsistent stack depths at merged labels, an empty stack at `HALT`, and exactly
one return value at `RET`. Functions may only fall through to `RET` (not `HALT`
or past their `FUNC` definition), and main control flow may not enter a function
definition. `STORE_LOCAL`/`LOAD_LOCAL` are rejected outside functions, and every
`LOAD_LOCAL` must name a parameter or a local assigned by `STORE_LOCAL`; every
`LOAD_GLOBAL` must have a matching `STORE_GLOBAL` assignment somewhere in the
program. Dynamically sized `DET_N`/`DOT_N` stack effects depend on a runtime
dimension: the verifier requires the dimension value to be present, conservatively
treats the resulting depth as unknown, and the VM still performs the exact
dimension/stack checks at runtime.

The ISA includes:

- declarations: `FIELD`, `REGION`, `SNAPSHOT`, `MU`, `KAPPA`
- gravity-control ops: `FLATTEN`, `UPDATE`, `PUSH_ENERGY`, `PUSH_PROGRESS`,
  `PUSH_MU`, `PUSH_MASSFACTOR`, `PUSH_RCI`, `PUSH_COST`, `PUSH_STEPS`,
  `PUSH_KAPPA`
- scalar/stack ops: `PUSH`, `ADD`, `SUB`, `MUL`, `DIV`, `MOD`, `POW_OP`, `NEG`,
  `ABS`, `MIN`, `MAX`, `POW`, `FLOOR`, `CEIL`, `ROUND`, `SIGN`, `SQRT`, `SIN`,
  `COS`, `TAN`, `ASIN`, `ACOS`, `ATAN`, `ATAN2`, `SINH`, `COSH`, `TANH`,
  `ATANH`, `EXP`, `LN`, `COMPLEX`, `POLAR`, `CONJ`, `RE`, `IM`, `ARG`,
  `NORM_SQ`, `CIS_TURNS`, `SPINOR_U`, `EQ`, `NE`, `LT`, `LE`, `GT`, `GE`,
  `NOT`, `AND`, `OR`
- geometry/spacetime ops: `DOT2`, `DOT3`, `DOT_N`, `CROSS2`, `CROSS_X`,
  `CROSS_Y`, `CROSS_Z`, `NORM2`, `NORM3`, `DIST2`, `DIST3`, `GRAM_DET2`,
  `DET2`, `DET3`, `DET4`, `DET_N`, `GAMMA`, `RAPIDITY`, `LORENTZ_T`,
  `LORENTZ_X`, `GORDON_TT`, `GORDON_TX`, `GORDON_XX`, `GORDON_DET`,
  `GORDON_PROPER_TIME`, `MINKOWSKI_DOT1`, `MINKOWSKI_DOT4`,
  `GEODESIC_INTERVAL`, `NEWTONIAN_PHI`, `ESCAPE_VELOCITY`,
  `ORBITAL_VELOCITY`, `SCHWARZSCHILD_RADIUS`
- phase-vibration ops: `CLOSURE`, `SPINOR_SIGN`, `THRESHOLD`, `PASS3`,
  `DEFECT_MU`, `FLOW_DEVIATION`, `PROPER_TIME`, `RANK2_MASS_SQ`, `CAPACITY`,
  `HOLO_OK`, `MIN_DEPTH`, `FREQ_DEPTH`, `ENERGY_MIN`, `MIN_ENERGY_BUDGET`
- runtime safety: instruction fuel, stack bound, call-depth bound, output bound,
  and exact-value bit-length bound, configurable through `VmConfig` or the
  `LUCK_MAX_*` environment variables; division by zero and domain errors are
  reported as errors instead of panicking
- first-class values: `PUSH_STRING`, `LOAD_FIELD`, `MAKE_ARRAY`, `MAKE_STRUCT`,
  `INDEX_GET`, `PHASE_ALONG`, `SET_FIELD`, `BUILTIN name argc` (including
  `det_n`/`dot_n` through the generic builtin path)
- variables: `LOAD_GLOBAL`, `STORE_GLOBAL`, `LOAD_LOCAL`, `STORE_LOCAL`
- control flow: `LABEL`, `JMP`, `JZ`, `JNZ`, `FUNC`, `CALL name argc`, `RET`,
  `HALT`
- observability/checks: `PRINT`, `PRINT_NAMED`, `PRINT_FIELD`, `ASSERT_TRUE`,
  `ASSERT_FIELD`

Example fragment (see `examples/assembly_demo.asm`):

```asm
FIELD flow 1 0 0
REGION A 0 1
FLATTEN A
PUSH_ENERGY A
PUSH 0
EQ
ASSERT_TRUE
ASSERT_FIELD flow EQ 1/2 1/2 0
PUSH 1/2
CLOSURE
PUSH -1
EQ
ASSERT_TRUE
PRINT_FIELD flow
PUSH_COST
PRINT_NAMED "cost"
HALT
```

## Examples

| File | Demonstrates |
|---|---|
| `examples/phase_vibration.luck` | phase closure, half-angle spinor, `R_ci`, 3σ line, defect window, `u`, proper time, Gordon metric, rank-2 mass, holographic capacity and energy budget |
| `examples/geometry_math.luck` | arbitrary-precision rationals, floats, complex numbers, transcendentals, complex spinors, 2D/3D/nD vectors, determinants up to rank-N, Gordon metric, Lorentz transform, and weak-field potentials |
| `examples/phase_fields.luck` | directional phases, sections, arrays/strings/structs, arbitrary-rank tensors, field PDEs, Christoffel symbols, curvature, phase rotation, and validation |
| `examples/phase_spectrum.luck` | exact characteristic polynomials and Cayley–Hamilton, symmetric spectra, mass spectra with complex branches, phase-twisted ring spectra, geometric mass ladders, 2D semi-Lagrangian flow advection, and kinetic energy |
| `examples/pnp_structures.luck` | P-NP motion/resonance polarity, circle interaction, winding, hypersphere/multi-frequency rotation, `ZMod` cycle phase, rolling contact, Walsh/NOR spectra, holographic branch selection/modes, and factorized finite-grid mass conservation |
| `examples/modules/main.luck` + `mathlib.luck` | file imports, Rust-style visibility/`pub use`/`use` groups/glob imports, Luck module-owned `flow`/`region`/`phase`/`mu`, compound assignments, and `for..in` |
| `examples/flat.luck` | one flatten: `Q_A = 0`, `η = 1`, `μ = 1`, `m_eff = 0`, cost `1/4` |
| `examples/overlap.luck` | partial overlap `A={0,1}`, `B={1,2}`: `[1/2,1/4,1/4]`, `η=15/16` |
| `examples/overlap_reversed.luck` | same controls reversed: `[1/2,1/2,0]`, `η=1` |
| `examples/laminar.luck` | disjoint + nested controls commute; absorbs to one big flatten |
| `examples/repeat.luck` | `repeat 2 { flatten A }` — second pass costs 0 |
| `examples/program.luck` | functions, recursion, loops, conditionals, exact math, and gravity controls |
| `examples/control_flow.luck` | `for` ranges, `break`/`continue`, nested loops, built-ins, and gravity controls |
| `examples/assembly_demo.asm` | hand-written Luck-ASM with loop, function call, stack math, phase-vibration ops, assertions, and output |

## Honest boundary

- The GCA/TD theorems are elementary finite-dimensional algebra identities and
  order facts; "flatten = gravity off" is an interpretation layer matching
  weak-field GR, and only inside the region (boundary jumps remain).
- `η = 1 − Q/Q₀`, `μ ← μ + η(1−μ)`, `m_eff = s(1−μ)`, the linear defect law
  `μ(p) = μ_base + cD(p)`, and the holographic/discrete-phase model assumptions
  are model choices of the repository. The phase-vibration framework states
  their falsifiable consequences; Luck checks the exact algebraic formulas
  and inequalities, not whether nature realizes the model or a given
  experiment passes.
- Exact rational arithmetic is used for algebraic identities; float/complex
  results are approximate IEEE-754 values, and mixed rational/float comparisons
  go through float conversion. `det_n`/`dot_n` retain their explicit rank up to
  32; first-class `tensor` values support arbitrary rank bounded by memory and
  VM limits.
- Characteristic polynomials and Cayley–Hamilton residuals are exact over
  rationals. For symmetric eigenproblems larger than 2x2, eigenvalues and
  eigenvectors are numerical Jacobi approximations with a reported residual
  rather than symbolic algebraic numbers; inertia counts use a documented
  `zero_tolerance = 1e-12 * max(1, max|lambda|)`. The ring spectrum uses the
  closed-form cosine dispersion with floating-point trigonometry unless the
  angle is a special value snapped to 0/±1.
- The assembly backend is a portable stack VM, not a native machine-code
  backend. Performance work is currently exposed through the `bench` command
  and library benchmark API rather than a native-code generator.
- The P-NP structural layer is exact where the underlying notions are finite
  algebra: integer/rational energies, `ZMod` residues, cycle phases, Walsh
  polynomial evaluation, NOR satisfaction, and finite-grid counts/masses. The
  reported positivity of `factorized_branch_potential` uses P-NP's finite-grid
  mass positivity correspondence; finite enumeration is bounded to 16 free
  variables and `factorized_spectrum_expand` to 4096 terms, with explicit errors
  rather than silent truncation. Polarity is encoded numerically (`+1`/`-1`, with
  `0` only for the tie case of `flow_polarity`; `circle_interaction` maps "not
  strictly clockwise" to `-1`).
  Modular builtins (`zmod`, `zmod_phase`, `total_phase_at`, `cycle_phase`) require
  exact integers fitting `i128` and reject fractions/floats; plane rotation is
  exact only at quarter-turn multiples and otherwise uses IEEE-754 trig.
- Differential geometry helpers cover Christoffel symbols, Gaussian/mean/scalar
  curvature formulas, and finite-difference 1D/2D PDE operators. They are a
  practical mathematical layer, not a symbolic tensor-calculus proof assistant
  or a general arbitrary-dimensional curvature/PDE solver.
- Modules flatten to qualified names at analysis/compile time; there is no
  package registry, visibility system, or mutually recursive cross-file type
  system. Imports are plain file inclusion with cycle detection.

## License

Released under the [MIT License](LICENSE).
