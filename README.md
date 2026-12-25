# GCA-Lang (prototype)

A small, executable programming language for **gravity-field control** built on the
algebra formalized in the ProjectionPhysics repository:

- `ProjectionPhysics/GravityControl.lean` — GCA0–GCA7
- `ProjectionPhysics/MuFieldCoupling.lean` — TD11–TD18

It is a formal control-algebra prototype with exact rational arithmetic. It is
**not** a hardware controller and does **not** close the physical "second input
gap" (where the flattening / active μ power comes from). No new physics claim is
made.

## Quick start

```bash
python3 gca_lang.py run examples/flat.gca
python3 gca_lang.py check examples/overlap.gca
python3 gca_lang.py compile examples/laminar.gca
python3 tests/test_gca_lang.py -v
```

No third-party dependencies; Python 3.10+ standard library only.

## Language

A program declares a finite flow field, named control regions, snapshots, μ
states and an optional cost coefficient, then applies controls sequentially.

```gca
# flat.gca — one flatten control
field flow = [1, 0, 0]      # flow values on cells 0..n-1
region A = {0, 1}           # subset of cells; ranges 0..2 allowed, duplicates collapse
snapshot ref = flow         # copy of current field for progress Q_A(ref)
mu m = 0                    # effective-mass state μ ∈ [0, 1]
param kappa = 1             # cost coefficient κ > 0 (optional, default 1)

flatten A                   # P_A: replace flow on A by its region mean
update m using A from ref   # η = 1 − Q_A(flow)/Q_A(ref); μ ← μ + η(1 − μ)

print field flow            # [1/2, 1/2, 0]
print energy A              # Q_A = 0
print progress A from ref   # η = 1
print mu m                  # 1
print massfactor m          # 1 − μ = 0
print cost                  # κ·Σ Q_A(v_before)/2
print steps                 # number of flatten + update operations
```

### Statements

| Statement | Meaning | Lean / algebra |
|---|---|---|
| `field name = [v0, v1, ...]` | finite flow field on `n` cells (exact integers/rationals) | finite site space |
| `region name = {0, 1, 3..5}` | control subset `A`; indices 0-based | `A ⊆ {0..n-1}` |
| `snapshot name = field` | frozen copy for baseline `Q_A(ref)` | reference field `v₀` |
| `mu name = value` | scalar state μ (normally `[0,1]`) | TD12–TD18 |
| `param kappa = value` | cost coefficient `κ > 0` | GCA7 |
| `flatten R [on F]` | `P_R`: set cells in `R` to their mean | GCA0–GCA2 |
| `update M using R from S [on F]` | `η = 1 − Q_R(F)/Q_R(S)`, `M ← M + η(1−M)` | TD11–TD18 |
| `print expr` | print exact value / field | observability |
| `assert ...` | executable check; failure aborts | tests / proofs-by-run |
| `repeat N { ... }` | execute block `N` times | idempotence demos |
| `# ...` | comment | — |

Expressions: `field F`, `energy R [on F]`, `mu M`, `massfactor M`
(`= 1 − μ`), `progress R from S [on F]`, `cost`, `steps`, numbers, and
comparisons `== != < <= > >=` in assertions.

### Semantics (exact rational arithmetic)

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

### Static checks (`check` / `compile`)

The analyzer computes pairwise relations among all regions used by `flatten`:

- **disjoint** or **nested** ⟹ region family is *laminar*; flatten controls
  commute as field maps (GCA6a/b).
- **partial overlap** ⟹ warning `GCA6c`: order is semantic; the analyzer will
  not reorder them.
- `update` reading a region intersected by a `flatten` ⟹ warning `TD17`:
  moving the update across the flatten changes η and μ.

The optimizer (`compile`) applies only cost-preserving rewrites:

- `P_A; P_A → P_A` (GCA1; second cost is zero)
- `P_A; P_B → P_B; P_A` for disjoint `A, B` (GCA6a)
- adjacent nested `P_A; P_B → P_big` (GCA6b; variance decomposition preserves
  the total ledger cost)

Nested controls separated by a `update` or other statement are never merged.

## Examples

| File | Demonstrates |
|---|---|
| `examples/flat.gca` | one flatten: `Q_A = 0`, `η = 1`, `μ = 1`, `m_eff = 0`, cost `1/4` |
| `examples/overlap.gca` | partial overlap `A={0,1}`, `B={1,2}`: `[1/2,1/4,1/4]`, `η=15/16` |
| `examples/overlap_reversed.gca` | same controls reversed: `[1/2,1/2,0]`, `η=1` |
| `examples/laminar.gca` | disjoint + nested controls commute; absorbs to one big flatten |
| `examples/repeat.gca` | `repeat 2 { flatten A }` — second pass costs 0 |

## Honest boundary

- The GCA/TD theorems are true but elementary finite-dimensional algebra
  identities and order facts; "flatten = gravity off" is an interpretation layer
  matching weak-field GR, and only inside the region (boundary jumps remain).
- `η = 1 − Q/Q₀`, `μ ← μ + η(1−μ)` and `m_eff = s(1−μ)` are model choices of
  the repository, not derived physical laws.
- Active μ generation / the flattening power source (the "second input gap") is
  not addressed by this language. There are no new physical predictions.
