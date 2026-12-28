# Luck Examples Index

Run any `.lk` file with `luck run <file> --no-summary`; assemble with
`luck compile <file> -o /tmp/out.lasm` then `luck run /tmp/out.lasm`.

## Language / general
- `examples/program.lk` — fields/regions/snapshots, functions, assertions, summary output.
- `examples/control_flow.lk` — let/set/if/else/while/branching.
- `examples/repeat.lk` — repeat loops.
- `examples/flat.lk` — flatten/update field statements.
- `examples/geometry_math.lk` — exact geometry / determinants / metrics.
- `examples/modules/main.lk` — modules + `import "mathlib.lk"`.

## Math / research layers
- `examples/energy_projection.lk` — integer-as-geometric-energy projection.
- `examples/knowledge_hull.lk` — knowledge hull states/readings/bands.
- `examples/hull_closure.lk` — convex-hull closure: square triangulation, Bell facets, Doob QV, disjoint join, sphere convex check.
- `examples/phase_vibration.lk` — phase vibration and bottom-layer constructions.
- `examples/phase_bottom.lk` — phase canonicalization/winding/quantization.
- `examples/phase_fields.lk` — phase + field statements.
- `examples/phase_spectrum.lk` — phase spectrum workflows.
- `examples/four_forces.lk` — four-force gauge-sector builtins.
- `examples/overlap.lk`, `examples/overlap_reversed.lk` — overlap constructions.
- `examples/laminar.lk` — laminar flow example.
- `examples/pnp_structures.lk` — finite P-NP structures.
- `examples/pnp_optimizer.lk` — P-NP optimizer example.

## Hardware simulator (experimental)
- `examples/hw_sim.lk` — deterministic `gravity-field-sim` ABI: handle/setpoint/step/read/close, no physical device.
- `examples/goal_sim.lk` — persistent goal + hardware simulator: target/tolerance/status/steps across runs.
- `examples/control_loop.lk` — closed-loop example with `stdlib/control.lk`, persistent goal, and simulator.
- `examples/c_target_control.lk` — control-layer differential probe for the embedded C target (`--target c`): simulator calibration/faults, `stdlib/control.lk`, loops, arrays, strings; run it through `scripts/phase2_accept.sh`.

## Luck App examples (experimental Web/PWA)
- `examples/app/todo.lk` — `luck app build` demo: state, handlers, list, two screens/navigation.

## Assembly examples
- `examples/assembly_demo.asm`, `examples/forces_demo.asm` — run with `luck run <file.asm>`.

## Self-host compiler probes
- `examples/selfhost/luckc.lk` — compiler written in Luck (self-hosting fragment).
- `examples/selfhost/t_add.lk` — minimal function/add case.
- `examples/selfhost/sandbox_*.lk` — probes for the serve sandbox boundary.

## Conformance cases
`conformance/cases/*.lk` with expected `.out`; run `scripts/conformance.sh`.
