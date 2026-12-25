# Luckin (Rust implementation)

A small executable **gravity-field control language** plus a stack-assembly
backend, built on the finite-dimensional control algebra formalized in the
ProjectionPhysics repository:

- `ProjectionPhysics/GravityControl.lean` — GCA0–GCA7
- `ProjectionPhysics/MuFieldCoupling.lean` — TD11–TD18

The implementation is **Rust** (stdlib only, no third-party crates) with exact
rational arithmetic. It is a formal control-algebra / mathematical-programming
prototype, **not** a hardware controller. It does **not** close the physical
"second input gap" (where the flattening / active μ power comes from), and it
makes no new physics prediction.

## Build and run

```bash
cargo build --release
cargo test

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
states, optional cost coefficient `kappa`, and then applies controls and
ordinary scalar/control-flow code.

```gca
# examples/program.luckin (excerpt)
field flow = [2, 0, 0, 0]
region A = {0, 1}
region B = {2, 3}
snapshot ref = flow
mu m = 0

fn triangular(n) {
  let sum = 0
  let i = 1
  while i <= n {
    set sum = sum + i
    set i = i + 1
  }
  return sum
}

let t = triangular(6)
assert t == 21

flatten A
update m using A from ref
assert progress A from ref == 1
assert mu m == 1
assert massfactor m == 0
```

### Field/control statements

| Statement | Meaning | Lean / algebra |
|---|---|---|
| `field name = [v0, v1, ...]` | finite flow field on `n` cells (exact integers/rationals/decimals) | finite site space |
| `region name = {0, 1, 3..5}` | control subset `A`; indices 0-based | `A ⊆ {0..n-1}` |
| `snapshot name = field` | frozen copy for baseline `Q_A(ref)` | reference field `v₀` |
| `mu name = value` | scalar state μ (normally `[0,1]`) | TD12–TD18 |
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
| booleans | comparisons `== != < <= > >=`, `and`/`&&`, `or`/`||`, `not`/`!`, `true`/`false` |
| conditionals | `if cond { ... } else if ... { ... } else { ... }` |
| loops | `while cond { ... }`, fixed `repeat N { ... }`, `for i in a..b { ... }` (half-open), `for i in a..=b { ... }` (inclusive) |
| loop control | `break`, `continue` (inside `while`, `repeat`, or `for`) |
| functions | `fn name(a, b) { ... return expr }`, recursion and nested calls |
| built-in scalar math | `abs(x)`, `min(a, b)`, `max(a, b)` (exact rationals) |
| built-in scalar queries | `energy R [on F]`, `mu M`, `massfactor M`, `progress R from S [on F]`, `cost`, `steps`, `kappa` |

Variables in nested blocks are block-scoped; a `for` loop variable lives only in
its loop body and shadows an outer variable of the same name inside the loop.
Range endpoints are evaluated once, left to right, in the enclosing scope.
Functions see top-level globals; parameters and locals shadow globals. Arithmetic
is exact rational arithmetic (no floating point).

### Semantics

For a region `A` and field `v`:

```
mean_A(v)  = (Σ_{i∈A} v_i) / |A|
P_A(v)_i   = mean_A(v)  if i ∈ A, else v_i
Q_A(v)     = Σ_{i∈A} (v_i − mean_A(v))²
η_A(v; v₀)= 1 − Q_A(v) / Q_A(v₀)        (requires Q_A(v₀) > 0)
μ'         = μ + η(1 − μ)
m_eff/m₀   = 1 − μ                       (AMC1)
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

## Luckin-ASM backend

`compile --target asm` lowers the optimized high-level program to a textual
stack assembly, and `run-asm` executes it on the built-in exact-rational VM.
The high-level `run` command also executes by compiling to Luckin-ASM and running
that VM, so both paths share the same semantics.

The ISA includes:

- declarations: `FIELD`, `REGION`, `SNAPSHOT`, `MU`, `KAPPA`
- gravity-control ops: `FLATTEN`, `UPDATE`, `PUSH_ENERGY`, `PUSH_PROGRESS`,
  `PUSH_MU`, `PUSH_MASSFACTOR`, `PUSH_COST`, `PUSH_STEPS`, `PUSH_KAPPA`
- exact scalar/stack ops: `PUSH`, `ADD`, `SUB`, `MUL`, `DIV`, `NEG`, `ABS`,
  `MIN`, `MAX`, `EQ`, `NE`, `LT`, `LE`, `GT`, `GE`, `NOT`, `AND`, `OR`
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
PRINT_FIELD flow
PUSH_COST
PRINT_NAMED "cost"
HALT
```

## Examples

| File | Demonstrates |
|---|---|
| `examples/flat.luckin` | one flatten: `Q_A = 0`, `η = 1`, `μ = 1`, `m_eff = 0`, cost `1/4` |
| `examples/overlap.luckin` | partial overlap `A={0,1}`, `B={1,2}`: `[1/2,1/4,1/4]`, `η=15/16` |
| `examples/overlap_reversed.luckin` | same controls reversed: `[1/2,1/2,0]`, `η=1` |
| `examples/laminar.luckin` | disjoint + nested controls commute; absorbs to one big flatten |
| `examples/repeat.luckin` | `repeat 2 { flatten A }` — second pass costs 0 |
| `examples/program.luckin` | functions, recursion, loops, conditionals, exact math, and gravity controls |
| `examples/control_flow.luckin` | `for` ranges, `break`/`continue`, nested loops, built-ins, and gravity controls |
| `examples/assembly_demo.asm` | hand-written Luckin-ASM with loop, function call, stack math ops, assertions, and output |

## Honest boundary

- The GCA/TD theorems are elementary finite-dimensional algebra identities and
  order facts; "flatten = gravity off" is an interpretation layer matching
  weak-field GR, and only inside the region (boundary jumps remain).
- `η = 1 − Q/Q₀`, `μ ← μ + η(1−μ)` and `m_eff = s(1−μ)` are model choices of
  the repository, not derived physical laws.
- Active μ generation / the flattening power source (the "second input gap") is
  not addressed by this language. There are no new physical predictions.
- The assembly backend is a portable stack VM, not a hardware/ISA target.
