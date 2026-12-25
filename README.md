# Luckin (Rust implementation)

Luckin is a small executable **phase-vibration-rooted gravity-control and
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

The implementation is **Rust** (stdlib only, no third-party crates) with exact
rational arithmetic. It is a formal algebra / mathematical-programming
prototype, **not** a hardware controller and **not** an experimental report.

## Phase-vibration root

The root object is the phase field. A Luckin program can declare exact rational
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

These are the falsifiable relations from the phase-vibration framework, in
exact rational form:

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

./target/release/luckin run examples/phase_vibration.luckin
./target/release/luckin run examples/flat.luckin
./target/release/luckin check examples/overlap.luckin
./target/release/luckin compile examples/laminar.luckin
./target/release/luckin compile examples/program.luckin --target asm
./target/release/luckin run-asm examples/assembly_demo.asm
```

During development you can use `cargo run -- <command> ...` or
`./target/debug/luckin ...`.

### CLI

| Command | Purpose |
|---|---|
| `run <file.luckin> [--json] [--no-summary] [-v]` | execute a Luckin program |
| `check <file.luckin> [--json]` | run static analysis and show the optimized plan |
| `compile <file.luckin> [--target plan\|asm] [--json] [-o <file>]` | emit optimized Luckin plan or Luckin-ASM |
| `run-asm <file.asm> [--json] [--no-summary]` | assemble and execute Luckin-ASM |

## Luckin

A program declares a finite flow field, named control regions, snapshots, μ
states, phases, optional cost coefficient `kappa`, and then applies controls,
phase shifts, and ordinary scalar/control-flow code.

```luckin
# examples/phase_vibration.luckin (excerpt)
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
| `phase name = expr` | phase variable in turns (`theta / (2*pi)`) | phase-vibration root |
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
| scalar arithmetic | `+ - * /`, unary `-`, parentheses, exact `a/b` and decimal literals |
| variables | `let x = expr` (lexically scoped), `set x = expr` |
| phase variables | `phase p = expr`, `shift p by delta` |
| booleans | comparisons `== != < <= > >=`, `and`/`&&`, `or`/`||`, `not`/`!`, `true`/`false` |
| conditionals | `if cond { ... } else if ... { ... } else { ... }` |
| loops | `while cond { ... }`, fixed `repeat N { ... }`, `for i in a..b { ... }` (half-open), `for i in a..=b { ... }` (inclusive) |
| loop control | `break`, `continue` (inside `while`, `repeat`, or `for`) |
| functions | `fn name(a, b) { ... return expr }`, recursion and nested calls |
| built-in scalar math | `abs(x)`, `min(a, b)`, `max(a, b)`, `pow(base, exp)`, `floor(x)` |
| phase-vibration queries | `closure(t)`, `spinor_sign(t)`, `rci M`, `threshold(sigma)`, `pass3(mu, sigma)`, `defect_mu(base, coupling, D)` |
| space-flow / metric | `flow_deviation(dx, dt, c)`, `proper_time(dt, dx, c)`, `gordon_proper_time(dt, dx, v, c)`, `gordon_tt(v, c)`, `det2(a,b,c,d)` |
| QFTFlow / holography | `rank2_mass_sq(p1x,p1y,p2x,p2y)`, `capacity(q,N)`, `holo_ok(L,d,q,N)`, `min_depth(L,d)`, `freq_depth(R,Omega,c)`, `energy_min(hbar,c,R,N)`, `min_energy_budget(hbar,c,R,L,d)` |
| gravity queries | `energy R [on F]`, `mu M`, `massfactor M`, `progress R from S [on F]`, `cost`, `steps`, `kappa` |

Variables in nested blocks are block-scoped; a `for` loop variable lives only in
its loop body and shadows an outer variable of the same name inside the loop.
Range endpoints are evaluated once, left to right, in the enclosing scope.
Functions see top-level globals; parameters and locals shadow globals. Arithmetic
is exact rational arithmetic (no floating point). Phase variables are also
lexically scoped and are measured in turns, so `1` is a full `2*pi` turn and
`1/2` is `pi`.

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

## Luckin-ASM backend

`compile --target asm` lowers the optimized high-level program to a textual
stack assembly, and `run-asm` executes it on the built-in exact-rational VM.
The high-level `run` command also executes by compiling to Luckin-ASM and running
that VM, so both paths share the same semantics.

The ISA includes:

- declarations: `FIELD`, `REGION`, `SNAPSHOT`, `MU`, `KAPPA`
- gravity-control ops: `FLATTEN`, `UPDATE`, `PUSH_ENERGY`, `PUSH_PROGRESS`,
  `PUSH_MU`, `PUSH_MASSFACTOR`, `PUSH_RCI`, `PUSH_COST`, `PUSH_STEPS`,
  `PUSH_KAPPA`
- exact scalar/stack ops: `PUSH`, `ADD`, `SUB`, `MUL`, `DIV`, `NEG`, `ABS`,
  `MIN`, `MAX`, `POW`, `FLOOR`, `EQ`, `NE`, `LT`, `LE`, `GT`, `GE`, `NOT`,
  `AND`, `OR`
- phase-vibration ops: `CLOSURE`, `SPINOR_SIGN`, `THRESHOLD`, `PASS3`,
  `DEFECT_MU`, `FLOW_DEVIATION`, `PROPER_TIME`, `GORDON_PROPER_TIME`,
  `GORDON_TT`, `DET2`, `RANK2_MASS_SQ`, `CAPACITY`, `HOLO_OK`, `MIN_DEPTH`,
  `FREQ_DEPTH`, `ENERGY_MIN`, `MIN_ENERGY_BUDGET`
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
| `examples/phase_vibration.luckin` | phase closure, half-angle spinor, `R_ci`, 3σ line, defect window, `u`, proper time, Gordon metric, rank-2 mass, holographic capacity and energy budget |
| `examples/flat.luckin` | one flatten: `Q_A = 0`, `η = 1`, `μ = 1`, `m_eff = 0`, cost `1/4` |
| `examples/overlap.luckin` | partial overlap `A={0,1}`, `B={1,2}`: `[1/2,1/4,1/4]`, `η=15/16` |
| `examples/overlap_reversed.luckin` | same controls reversed: `[1/2,1/2,0]`, `η=1` |
| `examples/laminar.luckin` | disjoint + nested controls commute; absorbs to one big flatten |
| `examples/repeat.luckin` | `repeat 2 { flatten A }` — second pass costs 0 |
| `examples/program.luckin` | functions, recursion, loops, conditionals, exact math, and gravity controls |
| `examples/control_flow.luckin` | `for` ranges, `break`/`continue`, nested loops, built-ins, and gravity controls |
| `examples/assembly_demo.asm` | hand-written Luckin-ASM with loop, function call, stack math, phase-vibration ops, assertions, and output |

## Honest boundary

- The GCA/TD theorems are elementary finite-dimensional algebra identities and
  order facts; "flatten = gravity off" is an interpretation layer matching
  weak-field GR, and only inside the region (boundary jumps remain).
- `η = 1 − Q/Q₀`, `μ ← μ + η(1−μ)`, `m_eff = s(1−μ)`, the linear defect law
  `μ(p) = μ_base + cD(p)`, and the holographic/discrete-phase model assumptions
  are model choices of the repository. The phase-vibration framework states
  their falsifiable consequences; Luckin checks the exact algebraic formulas
  and inequalities, not whether nature realizes the model or a given
  experiment passes.
- The assembly backend is a portable stack VM, not a hardware/ISA target.
