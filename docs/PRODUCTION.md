# Production checklist (Phase 5)

This is the release/deployment checklist for a Luck control-layer build. It
does not claim that a physical device exists; it describes what must be true
before one is shipped.

## Artifacts

- `target/release/luck` plus the `lk` alias (installer/release script).
- `profiles/*.caps`: versioned capability/budget profiles.
- `stdlib/control.lk`: control-layer pure functions.
- `docs/`: ABI, capabilities, HIL protocol, roadmap.
- `CHANGELOG.md`, `SPEC.md`, and `conformance/` updated with the release.

## Profile versioning

- A profile file is named for the target and version, e.g.
  `gravity-field-sim-v1.caps`. Do not edit a released profile in place; add a
  new version and document the change.
- A profile declares allowed `hw` profiles, `goal` names, and budgets. It is not
  a cryptographic certificate.
- Release notes must list every exposed profile and the matching bridge/device
  firmware version.

## Verification gates

1. `cargo test` passes.
2. `luck check --effects --strict` passes with the release profile.
3. `luck run examples/hw_sim.lk`, `goal_sim.lk`, and `control_loop.lk` pass
   through VM, Luck-ASM, and `luck selfhost`.
3b. `./scripts/phase2_accept.sh` passes: the same `hw_sim.lk` (and
   `c_target_control.lk`) produce byte-identical output on the VM simulator and
   on the embedded C target (`luck compile --target c` + `cc`).
4. Fault cases (`timeout`, `disconnect`, `bad_checksum`, `saturation`) fail
   closed or set the documented flag; no silent stale value.
5. A real HIL bridge, if shipped, passes the loopback protocol suite and records
   its calibration and residuals.

## Deployment

- Distribute the binary, the versioned profile, and the control stdlib together.
- Set `LUCK_CAPS` to the deployed profile; do not rely on an undeclared default
  in production.
- Keep `lucky/goals/` private (`0700` dir, `0600` files) and back it up like
  state, not like a cache.
- Native `--target rust` is not a supported control-layer path yet; use the VM,
  Luck-ASM, or selfhost (the same limitation is tracked in `ARCHITECTURE.md`).

## Boundaries

- No physical experiment claim without a reproducible run, raw samples,
  calibration, and residuals.
- A simulator run is a contract test, not a physical result.
- A failing verification gate blocks release; do not downgrade a safety check to
  a warning to make a release pass.
