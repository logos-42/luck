# Experimental hardware ABI (simulator only)

Status: v0.1.x experiment. This is the first contract for the
hardware/software direction described in `ROADMAP.md`. It is **not** a physical
simulation and does **not** drive real hardware.

## Builtins

| Builtin | Arity | Meaning |
|---|---|---|
| `hw_open(profile)` | 1 | Open a device profile; currently only `"gravity-field-sim"`; returns a positive handle. |
| `hw_write(handle, channel, value)` | 3 | Write a real setpoint to `"setpoint"`; allowed range `[-1, 1]`; returns `1`. |
| `hw_read(handle, channel)` | 2 | Read `"field"`, `"setpoint"`, or `"saturated"` (0/1). |
| `hw_step(handle, dt)` | 2 | Advance the simulator by `dt` in `(0, 1]`; returns the calibrated field. |
| `hw_calibrate(handle, gain, offset)` | 3 | Set nonzero gain and real offset; `"field"` and `hw_step` apply `field * gain + offset`; `"raw_field"` bypasses it. |
| `hw_inject_fault(handle, kind)` | 2 | Inject `"timeout"`, `"disconnect"`, `"bad_checksum"`, `"saturation"`, or clear with `"none"`. |
| `hw_close(handle)` | 1 | Close the handle; returns `1`. |

All failures are runtime errors (exit 2). There is no implicit retry, no silent
clamp on a setpoint, and no use-after-close.

## Simulator model

- One scalar field channel, initially `0`.
- `setpoint` is a scalar in `[-1, 1]`.
- `hw_step(h, dt)` applies `field += (setpoint - field) * min(dt, 1)` using exact
  rational arithmetic. The field is clamped to `[-1, 1]`; crossing a bound sets
  the `saturated` flag.
- `hw_calibrate` sets `gain`/`offset`; `hw_read("field")` and `hw_step` return
  `field * gain + offset`; `hw_read("raw_field")` returns the internal field.
- Fault injection: `timeout`, `disconnect`, and `bad_checksum` make `hw_step` and
  ordinary reads fail with `hardware fault: <kind>`; `hw_read("fault")` and
  `hw_read("fault_code")` remain available. `saturation` sets the saturation flag;
  `none` clears the fault.
- Handles are process-local and not stable across runs.

This is deliberately small. It exists to test device handles, safety envelopes,
deterministic stepping, and effect tracking before a real backend exists.

## Effects

`hw_*` builtins report the `HARDWARE` effect bit (plus I/O and possible
failure). The optimizer therefore cannot delete them as pure expressions.
The bit is exposed by `luck::effects::EffectReport` for tooling; a future CLI
capability report is Phase 1 of the roadmap.

## Example

```luck
let h = hw_open("gravity-field-sim")
assert hw_write(h, "setpoint", 1/2) == 1
assert hw_step(h, 1/2) == 1/4
assert hw_read(h, "field") == 1/4
assert hw_close(h) == 1
```

Run it with `luck run examples/hw_sim.lk`.

## Boundaries and next steps

- Not yet supported by the native Rust backend (it rejects `hw_open` with an
  explicit error). The VM, Luck-ASM, and `luck selfhost` paths run the
  simulator example.
- Capability/budget declarations live in `luck.caps`; see
  `docs/CAPABILITIES.md`.
- Real HIL (serial/UART/I2C/SPI) is not implemented; the software-side fault
  and calibration contract is. See `docs/HIL_PROTOCOL.md`.
