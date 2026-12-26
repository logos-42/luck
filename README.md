# Luck

[English](README.md) | [简体中文](README.zh-CN.md)

Luck is a language and runtime for **phase-vibration, gravity-control, and
four-force gauge-sector** formal algebraic models: exact numbers express and
check algebraic relations, compiled to a statically verifiable stack assembly.

## Positioning

Luck is built for mathematical modeling, formal verification, and language
experiments. It is **not** a general-purpose engineering language, a hardware
controller, or a physics experiment report. It provides the `luck` (alias `lk`)
CLI around a deterministic VM and verifiable assembly backend.

## Core traits

- **Exact numbers**: arbitrary-precision rationals, IEEE-754 floats, and complex numbers.
- **Language**: variables and control flow, functions, arrays, structs, tensors,
  modules, plus gravity-control and phase-sector statements.
- **Math**: geometry, determinants, tensors, metrics, spectral/mass calculations,
  PDEs, four-force sectors, and P-NP finite structures.
- **Runtime**: static analysis, constant-folding optimization, a verifiable
  Luck-ASM backend, and resource limits.
- **Engineering**: pure safe Rust, no `unsafe`, no third-party crates; build
  artifacts are textual assembly.

## Boundaries

- Formulas and sector layers are exact algebraic model checks, not claims of a
  physical experiment or hardware control.
- Float/complex results are approximate; larger eigenproblems use numerical
  Jacobi approximations with reported residuals.
- The assembly backend is a portable stack VM, not native machine-code generation.
- P-NP and finite-grid structures stay exact within finite algebra, with explicit
  errors beyond their size limits.

## License

MIT — see [LICENSE](LICENSE).
