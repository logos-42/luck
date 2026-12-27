# Device profiles

Versioned capability/target profiles live here. A profile is a `luck.caps`
file used with `LUCK_CAPS=profiles/<name>.caps`.

- `gravity-field-sim.caps` — deterministic simulator profile, v1: allows the
  simulator profile and the example goal names, with `hw_calls` and
  `goal_steps` budgets.

Profiles are data, not code. They declare what a target may do; they do not
implement a physical device backend. A real hardware target needs its own
profile plus a backend/bridge (Phase 3).
