# Luck Roadmap: from formal models to gravity-field hardware and software

Status: v0.2.0-rc.1. This document is a direction, not a claim that Luck can already
control hardware. Today's `hw_*` layer is a deterministic simulator contract
only; it does not drive a physical device.

## Current state

- Exact-number language for phase/vibration, gravity-control, and four-force
  formal algebraic models.
- Deterministic VM, verifiable Luck-ASM backend, optional Rust AOT backend,
  self-hosted compiler fragment, conformance suite.
- No real hardware backend, no real-time scheduler, no memory-map/register
  model, no capability manifest, and no hardware-in-the-loop validation.
- Experimental first step: `src/hw.rs` provides a simulator ABI
  (`hw_open`/`hw_write`/`hw_read`/`hw_step`/`hw_close`) and the `HARDWARE`
  effect bit.

## Design rules

1. **Separate the model from the control path.** The exact algebraic layers
   stay exact and side-effect free. Hardware access lives in an explicit,
   effectful control layer; do not hide it inside a math builtin.
2. **Hardware is a capability, not an implicit side effect.** Every device
   access should be visible to the analyzer and to a future capability manifest.
3. **Simulator first, hardware-in-the-loop second, target third.** Prove the
   contract on a deterministic simulator before generating code for an MCU,
   FPGA, or instrument.
4. **Fail closed.** Invalid handle, channel, range, or timestep is an error.
   Do not silently ignore a safety violation.
5. **No physics claims.** A simulator response is a contract test, not
   experimental evidence. The boundary in `README.md` still applies.
6. **Bounded and deterministic.** Control code needs explicit step, stack,
   time, and memory budgets; no hidden allocation in the control path.

## Target layering

```
Layer M  formal model        exact algebra, phase/sectors/P-NP/hull/energy
Layer C  control language    effects, capabilities, bounded loops, time/fixed-point
Layer D  device ABI          open/write/read/step/close + safety envelope + faults
Layer T  targets             simulator -> HIL bridge -> MCU/FPGA/native
```

Layer M is the current language. Layer C and Layer D are the work needed before
Luck is usable for real hardware. Layer T must not change Layer M semantics.

## Phases

### Phase 0 (now): ABI contract and simulator

Implemented in this tree:

- `hw_open("gravity-field-sim")` returns a positive device handle.
- `hw_write(h, "setpoint", x)` accepts a real setpoint in `[-1, 1]`; out-of-range
  writes fail closed.
- `hw_read(h, "field" | "setpoint" | "saturated")` reads the simulator state.
- `hw_step(h, dt)` accepts `dt` in `(0, 1]` and applies a deterministic
  first-order response; saturation is explicit.
- `hw_close(h)` releases the handle; use-after-close is an error.
- `HARDWARE` effect bit: optimizer cannot delete hardware calls as pure; the
  effect report exposes the hardware bit.
- Tests: `tests/hw.rs`, unit tests in `src/hw.rs`, example `examples/hw_sim.lk`.

Acceptance: all tests pass; `hw_sim.lk` runs on the VM and through ASM; native
backend limitation is documented.

### Phase 0.5 (implemented): persistent goal state

- `goal_open(name, target, tolerance)`, `goal_set`, `goal_get`, `goal_step`,
  `goal_reset`, `goal_save`, `goal_exists`, `goal_close`.
- Goal state is a control-layer record: target, tolerance, status (`0` pending,
  `1` achieved), and steps.
- Persistence: `lucky/goals/<name>.goal`, atomic temp-file + `fsync` + rename,
  `0700` directory / `0600` file on Unix, ASCII-only names.
- `PERSIST` effect bit; goal calls cannot be optimized away as pure.
- Fail-closed: malformed state, name mismatch, bad status, negative tolerance,
  path traversal, unknown handle/field are runtime errors.
- Tests: `tests/goal.rs`, unit test in `src/goal.rs`; example
  `examples/goal_sim.lk` combines a persistent goal with the hardware simulator.
- Boundaries: no file lock, no failed state yet, no physical device backend.

### Phase 1: capability-aware control language (implemented: manifest-level first increment)

- Add explicit capability/effect annotations at function and entry level
  (`effect hw`, or a manifest with `capabilities = ["gravity-field-sim"]`).
- Reject hardware calls from functions declared pure; require a declared
  capability for the entry point that touches a device.
- Add CLI report: `luck check --effects` (or JSON) showing hardware capabilities
  and call graph.
- Keep `.lk` syntax small: no hidden device globals.

Implemented first increment: `luck.caps` capability manifest, runtime checks in
`hw_open`/`goal_open`/`goal_exists`, `budget` counters, and
`luck check --effects [--strict]`; see `docs/CAPABILITIES.md`. Function-level
`effect` syntax and a pure-function call-graph gate remain future work.

Acceptance: a program without the required capability fails `luck check`; a
pure math function cannot open/step/read a device.

### Phase 2: targets and resource model (implemented: profile budgets first increment)

- Define target profiles: simulator, HIL bridge, embedded Rust/C, vendor SDK.
- Add memory map / channel types / register widths / fixed-point policy.
- Budgets: max steps per control tick, max stack, max device calls, watchdog
  timeout; reject programs that exceed static limits.
- Extend `typedgen`/native backend or add a dedicated control backend; VM path
  remains reference semantics.

Implemented first increment: `profiles/gravity-field-sim.caps`, per-run
`hw_calls` and `goal_steps` budgets, and runtime enforcement.

Implemented second increment — **acceptance met (software side)**:
`luck compile prog.lk --target c` is the embedded target: C99 output with a
fixed-point Q32.32 policy (`src/cgen.rs`, `CGEN_VERSION` in the compile cache
key) and the `hw_*` contract reimplemented in C. `./scripts/phase2_accept.sh`
(and `tests/c_target.rs`) run `examples/hw_sim.lk` on the VM simulator and on
the compiled C binary and require byte-identical output;
`examples/c_target_control.lk` extends the differential check to the control
stdlib, calibration, fault injection and loops. Unsupported constructs
(`goal_*` persistence, physics/tensor statements) are explicit compile errors.

Still future work: memory maps, register widths, a watchdog, and a real MCU
toolchain profile (the C target is host-compiled, not a board port).

Acceptance: the same `hw_sim.lk` passes on simulator and one embedded target
with identical sample outputs — met by `scripts/phase2_accept.sh`.

### Phase 3: hardware-in-the-loop and calibration (implemented: software-side contract)

- Serial/UART/I2C/SPI bridge with explicit framing and timeouts.
- Calibration records and device profile versions; simulator-vs-device
  conformance cases.
- Fault injection: timeout, saturation, bad checksum, disconnected device;
  every fault maps to a defined error, never a silent state.

Implemented software side: `hw_calibrate`, `hw_inject_fault`, fault-aware reads,
and saturation; protocol is fixed in `docs/HIL_PROTOCOL.md`. A physical
serial/UART/I2C/SPI bridge and HIL conformance run remain future work.

Acceptance: HIL run reproduces simulator contract cases within documented
tolerances; faults fail closed.

### Phase 4: verification and standard library (implemented: control stdlib first increment)

- Units, filters, PID/control primitives, safety monitors, bounded arrays.
- Property tests for safety envelopes and saturation; formal checks where
  practical.
- Reproducible experiment reports: inputs, device profile, calibration, raw
  samples, and residuals.

Implemented first increment: `stdlib/control.lk` (clamp, first-order, within,
deadband, PID step), `examples/control_loop.lk`, and `tests/control.rs`.
Reproducible experiment-report tooling and formal envelope checks remain future
work.

Acceptance: a control program can be checked for envelope safety and replayed
from recorded inputs.

### Phase 5: production (implemented: profile registry + checklist first increment)

- Versioned device profile registry, package layout, release artifacts.
- Documentation for hardware makers: channel map, timing, electrical limits,
  certification checklist.

Implemented first increment: `profiles/gravity-field-sim.caps`,
`profiles/README.md`, and `docs/PRODUCTION.md`. Real hardware maker docs and
release artifacts remain future work.

## Non-goals for now

- General-purpose application language.
- Claiming a physical experiment or a hardware controller before a real device
  backend exists.
- Replacing the VM/ASM reference path with native code generation.
- Hiding safety or device access behind ordinary-looking math calls.
