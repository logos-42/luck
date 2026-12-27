# Persistent goal ABI (experimental)

Status: v0.1.x. A persistent goal is a control-layer state record: target,
tolerance, status, and step count. It survives process boundaries by writing a
small state file, but it is not a physical claim or a hardware backend.

## Builtins

| Builtin | Arity | Meaning |
|---|---|---|
| `goal_open(name, target, tolerance)` | 3 | Open or create a named goal; loads an existing file, preserves status when target/tolerance match, resets when they differ; returns a positive handle. |
| `goal_set(handle, target, tolerance)` | 3 | Replace target/tolerance; reset status and steps; save. |
| `goal_get(handle, field)` | 2 | Read `name`, `target`, `tolerance`, `status`, or `steps`. |
| `goal_step(handle, value)` | 2 | Observe a real value; status becomes `1` iff `abs(value - target) <= tolerance`; increments steps; saves. |
| `goal_reset(handle)` | 1 | Reset status to `0` and steps to `0`; save. |
| `goal_save(handle)` | 1 | Force a save. |
| `goal_exists(name)` | 1 | Return `1` if the goal file exists, else `0`. |
| `goal_close(handle)` | 1 | Release the handle; the file remains. |

All failures are runtime errors (exit 2). Handles are process-local; the file is
the cross-process state. If `luck.caps` exists, `goal_open`/`goal_exists`
require a `goal <name>` declaration; see `docs/CAPABILITIES.md`.

## State and semantics

- `status`: `0` pending, `1` achieved. There is no failed state yet.
- `steps`: number of `goal_step` observations since creation, `set`, or `reset`.
- `target` must be a real number; `tolerance` must be a real number `>= 0`.
- `goal_step` recomputes status from the current observed value. It does not
  latch a previous achievement.
- `goal_open` with an existing file and different target/tolerance resets the
  goal; with the same values it preserves status and steps.
- Names are ASCII `[A-Za-z0-9_-]`, length 1..64. Path separators and `..` are
  rejected before any file access.

## Persistence

- Directory: `lucky/goals/` (mode `0700` on Unix).
- File: `lucky/goals/<name>.goal` (mode `0600` on Unix).
- Format: one tab-separated line:
  `v1<TAB>name<TAB>target<TAB>tolerance<TAB>status<TAB>steps`
- Writes use a temporary file in the same directory, `fsync`, then rename.
- Malformed state files, a name mismatch, invalid status, or a negative
  tolerance are errors; they are never silently rewritten.
- There is no cross-process lock yet; treat one writer as the supported mode.
- `lucky/` is already ignored by git.

## Effects

`goal_*` calls report `PERSIST` plus I/O and possible failure. The optimizer
cannot delete them as pure expressions. The effect bit is exposed by
`luck::effects::EffectReport`.

## Example

```luck
let g = goal_open("field-goal", 1/2, 1/10)
assert goal_step(g, 1/4) == 0
assert goal_step(g, 3/5) == 1
assert goal_get(g, "status") == 1
assert goal_close(g) == 1
```

The combined device/goal example is `examples/goal_sim.lk`.

## Boundaries

- Control-layer state only; no real device, calibration, timeout, or failure
  latch yet.
- One writer; no file locking.
- Not a physics model or evidence of a physical effect.
- Native `--target rust` does not support `goal_*`; VM, Luck-ASM, and the
  self-hosted compiler path are the supported paths.
