# Luck CLI Compatibility & Deprecation Contract

Version: v0.2.0-rc.2 (`luck --version` → `luck 0.2.0-rc.2 (asm-isa 1, cache 3)`).
Source files use `.lk`. Policy: **no new aliases**; aliases are frozen here and
old ones are removed only at a major/minor deprecation boundary (planned v0.2).

## Primary commands (stable)

| Command | Meaning |
|---|---|
| `luck run <file.lk>` | run source on the VM |
| `luck run <file.lasm\|.asm>` | run assembly on the VM (auto-detected by extension) |
| `luck test <file.lk>` | run test blocks (`assert` checks) |
| `luck check <file.lk>` | static analysis |
| `luck compile <file.lk> [-o out] [--no-cache]` | compile to Luck-ASM (default target `asm`); persistent normalized token cache under `lucky/cli_v1_*` (disable with `--no-cache` / `LUCK_NO_CACHE=1`; `--stats` bypasses cache) |
| `luck compile <file.lk> --target plan` | pretty-printed optimized program |
| `luck compile <file.lk> --target rust -o out.rs` | optional native Rust emitter (needs rustc) |
| `luck compile <file.lk> --target c -o out.c` | embedded C target, fixed-point Q32.32 control subset (needs a C compiler to build) |
| `luck selfhost <file.lk> [-o out.asm]` | embedded Luck-written compiler on VM (no rustc/cargo) |
| `luck verify <file.asm>` | verify Luck-ASM |
| `luck opt <file.asm> [-o out.asm]` | optimize Luck-ASM |
| `luck build <file.lk> [--dir lucky]` | content-addressed build package |
| `luck clean [--dir lucky]` | remove build package |
| `luck fmt <file.lk> [--write\|--check]` | format source (core language, AST canonical) |
| `luck lsp` | experimental stdio language server (diagnostics, formatting, hover, symbols, completion) |
| `luck app fmt <file.lk> [--write\|--check\|--force]` | format an app file |
| `luck bench <file.lk> [--iterations N] [--json]` | benchmark source |
| `luck repl`, `luck version` / `--version` | REPL / version |

## Aliases (frozen)

Short aliases: `r`=`run`, `c`=`compile`, `b`=`build`, `s`/`boot`/`sh`=`selfhost`.

## Deprecated compatibility aliases (remove in v0.2)

| Old command | Use instead | Status |
|---|---|---|
| `luck run-asm <file.asm>` | `luck run <file.asm>` | deprecated, kept for v0.1.x |
| `luck verify-asm <file.asm>` | `luck verify <file.asm>` | deprecated, kept for v0.1.x |
| `luck asm-opt <file.asm>` | `luck opt <file.asm>` | deprecated, kept for v0.1.x |
| `luck clean` (`distclean`) | `luck clean` | `distclean` deprecated |
| `luck build` (`benchmark`) | `luck bench` | `benchmark` deprecated |

CLI behavior contracts:
- Exit codes: `0` success; `2` usage/parse/analysis/runtime/limit/IO/verify error.
- stdout is data (print output, asm, JSON with `--json`); diagnostics are on stderr.
- `run` auto-detects `.lasm`/`.asm` vs source; unknown extensions are treated as source.
- `selfhost` rejects unsupported constructs with
  `selfhost: luckc fragment unsupported construct ...` (use `compile --target asm`).
- Cache/serve environment variables (`LUCK_CACHE`, `LUCK_SERVE*`, `LUCK_SERVE_SANDBOX`,
  `LUCK_TYPED=0`, `LUCK_PARALLEL=1`, `LUCK_PROFILE`, `LUCK_SAMPLE`, `LUCK_MAX_*`)
  are experimental/opt-in and may change; they are not part of the stable CLI.

## Experimental app commands

`luck app new|build|dev` are an experimental Web/PWA frontend; not part of the
stable VM/ASM CLI contract. See `docs/APP_LANGUAGE.md` and `APP_ROADMAP.md`.

## Versioning policy

- `Cargo.toml` version is the language/CLI version.
- `ASM_ISA_VERSION` (in `src/lib.rs`) bumps when instruction semantics change.
- `CACHE_FORMAT_VERSION` (in `src/lib.rs`) bumps with cache format; old
  `hull_v*` files are ignored.
- Source extension `.lk` is stable.
- Any SPEC change updates `SPEC.md` (English + 中文) and adds a conformance case
  when behavior is testable.
