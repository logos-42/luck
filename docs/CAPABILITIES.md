# Capabilities and budgets (Phase 1/2)

Status: experimental. `luck.caps` is a target/profile manifest for hardware and
persistent-goal access. It is optional for legacy runs; when present, the
runtime enforces the declared capabilities and budgets.

## File

Default path: `luck.caps` in the current working directory. Override with
`LUCK_CAPS=/path/to/profile.caps`.

Format: whitespace-separated lines; `#` or `//` comments.

```text
hw gravity-field-sim
hw other-profile
goal goal-sim-demo
budget hw_calls 100
budget goal_steps 1000
```

- `hw <profile>` allows `hw_open(profile)`. `hw *` is a wildcard.
- `goal <name>` allows `goal_open(name)` and `goal_exists(name)`. `goal *` is a
  wildcard.
- `budget hw_calls <n>` limits hardware builtin calls per run.
- `budget goal_steps <n>` limits `goal_step` calls per run.
- Unknown capability/budget names are errors; malformed files are errors.

When the file is absent, legacy behavior is preserved (no capability or budget
restriction). When the file exists, undeclared hardware profiles/goals are
runtime errors (fail-closed).

## Check

`luck check file.lk --effects` prints the program effect bits, function effect
summaries, and loaded capabilities. `--strict` requires that a program using
`HARDWARE` or `PERSIST` has a manifest with the corresponding capability:

```sh
LUCK_CAPS=profiles/gravity-field-sim.caps luck check examples/goal_sim.lk --strict
```

Native `--target rust` does not support the hardware/goal builtins; check uses
the VM/ASM/selfhost paths.

## Boundaries

- The manifest declares capability classes and names; it is not a cryptographic
  identity or a hardware certificate.
- Budgets count builtin calls at runtime; `hw_open`/`hw_read`/`hw_write`/
  `hw_step`/`hw_close`/`hw_calibrate`/`hw_inject_fault` all count as hardware
  calls.
- There is no cross-process file lock yet; one writer is assumed.
