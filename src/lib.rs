#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::fmt;

/// Stable language/CLI version shown by `luck --version`.
pub const LUCK_VERSION: &str = env!("CARGO_PKG_VERSION");
/// Luck-ASM instruction set version (see SPEC.md).
pub const ASM_ISA_VERSION: &str = "1";
/// Content-addressed cache format version (`lucky/hull_v3_*`, `;LUCK3` header).
pub const CACHE_FORMAT_VERSION: &str = "3";

pub mod analyzer;
pub mod app;
pub mod asm;
pub mod ast;
pub mod cache;
pub mod capabilities;
pub mod cgen;
pub mod clicache;
pub mod constfold;
pub mod effects;
pub mod energy;
pub mod fraction;
pub mod goal;
pub mod holo;
pub mod hull;
pub mod hw;
pub mod lsp;
pub mod rustgen;
pub mod typedgen;
pub mod typing;
pub mod ops;
pub mod pnp_math;
pub mod sectors;
pub mod modules;
pub mod optimizer;
pub mod parser;
pub mod phase;
pub mod value;

use crate::analyzer::{analyze, analyze_or_error, Analysis};
use crate::ast::*;
use crate::asm::{compile_program, parse_asm, render_asm, verify_asm, VmResult};
use crate::fraction::Fraction;

#[derive(Clone, Debug)]
pub struct LangError {
    pub message: String,
    pub line: Option<usize>,
}

impl LangError {
    pub fn new(message: impl Into<String>) -> Self {
        Self { message: message.into(), line: None }
    }

    pub fn at(line: usize, message: impl Into<String>) -> Self {
        Self { message: message.into(), line: Some(line) }
    }
}

impl fmt::Display for LangError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.line {
            Some(line) => write!(f, "line {line}: {}", self.message),
            None => write!(f, "{}", self.message),
        }
    }
}

impl std::error::Error for LangError {}

#[derive(Clone, Debug)]
pub struct RunResult {
    pub fields: BTreeMap<String, Vec<Fraction>>,
    pub snapshots: BTreeMap<String, Vec<Fraction>>,
    pub mus: BTreeMap<String, Fraction>,
    pub cost: Fraction,
    pub steps: usize,
    pub outputs: Vec<String>,
    pub warnings: Vec<String>,
    pub ledger: Vec<BTreeMap<String, String>>,
    pub analysis: Analysis,
}

pub fn parse_source(source: &str) -> Result<Vec<Stmt>, LangError> {
    parser::parse_source(source)
}

/// 解析源文件，递归解析 `import "relative.lk"`
/// 语句（相对导入文件路径），然后展平模块。
pub fn parse_file(path: &str) -> Result<Vec<Stmt>, LangError> {
    let abs = std::path::PathBuf::from(path);
    let source = std::fs::read_to_string(&abs)
        .map_err(|e| LangError::new(format!("{path}: {e}")))?;
    let program = parser::parse_source(&source)?;
    let base = abs.parent().unwrap_or_else(|| std::path::Path::new("."));
    let mut stack = vec![std::fs::canonicalize(&abs).unwrap_or(abs.clone())];
    resolve_imports(&program, base, &mut stack)
}

fn resolve_imports(
    program: &[Stmt],
    base: &std::path::Path,
    stack: &mut Vec<std::path::PathBuf>,
) -> Result<Vec<Stmt>, LangError> {
    let mut out = Vec::new();
    for st in program {
        match st {
            Stmt::Import { path, line } => {
                let target = base.join(path);
                let canonical = std::fs::canonicalize(&target).map_err(|e| {
                    LangError::at(*line, format!("cannot import {path:?}: {e}"))
                })?;
                if stack.contains(&canonical) {
                    return Err(LangError::at(*line, format!("cyclic import involving {path:?}")));
                }
                let source = std::fs::read_to_string(&canonical)
                    .map_err(|e| LangError::at(*line, format!("cannot read import {path:?}: {e}")))?;
                let imported = parser::parse_source(&source)?;
                let parent = canonical
                    .parent()
                    .map(|p| p.to_path_buf())
                    .unwrap_or_else(|| base.to_path_buf());
                stack.push(canonical);
                let resolved = resolve_imports(&imported, &parent, stack)?;
                stack.pop();
                out.extend(resolved);
            }
            Stmt::Module { name, body, line } => {
                let resolved_body = resolve_imports(body, base, stack)?;
                out.push(Stmt::Module { name: name.clone(), body: resolved_body, line: *line });
            }
            other => out.push(other.clone()),
        }
    }
    Ok(out)
}

pub fn check_file(path: &str) -> Result<(Analysis, Vec<Stmt>), LangError> {
    let program = parse_file(path)?;
    let analysis = analyze(&program);
    let optimized = optimizer::optimize_program(&program);
    Ok((analysis, optimized))
}

pub fn run_file(path: &str) -> Result<RunResult, LangError> {
    let program = parse_file(path)?;
    let analysis = analyze_or_error(&program)?;
    run_program(&program, &analysis)
}

pub fn compile_file(path: &str, target: &str) -> Result<String, LangError> {
    let program = parse_file(path)?;
    let analysis = analyze_or_error(&program)?;
    let optimized = optimizer::optimize_program(&program);
    match target {
        "plan" | "luck" | "gca" => Ok(render_program(&optimized)),
        "asm" | "assembly" => Ok(render_asm(&compile_program(&optimized, &analysis)?)),
        other => Err(LangError::new(format!("unknown compile target {other:?}"))),
    }
}

pub fn analyze_source(source: &str) -> Result<Analysis, LangError> {
    let program = parse_source(source)?;
    Ok(analyze(&program))
}

pub fn run_program(program: &[Stmt], analysis: &Analysis) -> Result<RunResult, LangError> {
    crate::capabilities::begin_run();
    let instrs = compile_program(program, analysis)?;
    let link = asm::link_verified(&instrs);
    let vm = asm::run_linked(&link)?;
    Ok(run_result_from_vm(vm, analysis.clone()))
}

/// 生成原生 Rust 目标：优先渐进类型生成器，不能覆盖的构造回退到标准 Rust 后端。
pub fn emit_rust_target(program: &[Stmt]) -> Result<String, LangError> {
    let use_typed = std::env::var("LUCK_TYPED").unwrap_or_default() != "0";
    match if use_typed {
        typedgen::emit_rust_typed(program)
    } else {
        Err("disabled".to_string())
    } {
        Ok(src) => Ok(src),
        Err(e) => {
            if std::env::var("LUCK_TYPED_DEBUG").unwrap_or_default() == "1" {
                eprintln!("typedgen fallback: {e}");
            }
            rustgen::emit_rust(program).map_err(LangError::new)
        }
    }
}

pub fn run_source(source: &str) -> Result<RunResult, LangError> {
    let program = parse_source(source)?;
    let analysis = analyze_or_error(&program)?;
    run_program(&program, &analysis)
}

/// 测试块执行结果：`tests` 为找到的 `test "name" { ... }` 数量。
#[derive(Clone, Debug)]
pub struct TestOutcome {
    pub tests: usize,
    pub result: RunResult,
}

fn inject_test_calls(stmts: &[Stmt], counter: &mut usize) -> Vec<Stmt> {
    let mut out = Vec::with_capacity(stmts.len() + 1);
    let mut calls = Vec::new();
    for st in stmts {
        match st {
            Stmt::Module { name, body, line } => out.push(Stmt::Module {
                name: name.clone(),
                body: inject_test_calls(body, counter),
                line: *line,
            }),
            Stmt::FnDef(f) if f.name.starts_with("__luck_test_") => {
                out.push(st.clone());
                let id = *counter;
                *counter += 1;
                calls.push(Stmt::Let {
                    name: format!("__luck_test_call_{id}"),
                    expr: Expr::Call { name: f.name.clone(), args: Vec::new(), line: f.line },
                    line: f.line,
                });
            }
            other => out.push(other.clone()),
        }
    }
    out.extend(calls);
    out
}

fn run_test_program(program: &[Stmt]) -> Result<TestOutcome, LangError> {
    let mut counter = 0usize;
    let augmented = inject_test_calls(program, &mut counter);
    if counter == 0 {
        return Err(LangError::new("no test blocks found"));
    }
    let analysis = analyze_or_error(&augmented)?;
    let result = run_program(&augmented, &analysis)?;
    Ok(TestOutcome { tests: counter, result })
}

/// 运行源码中的全部 `test` 块（测试体用普通 `assert` 校验，任一失败即返回错误）。
pub fn run_tests_source(source: &str) -> Result<TestOutcome, LangError> {
    let program = parse_source(source)?;
    run_test_program(&program)
}

/// 运行文件中的全部 `test` 块（支持相对 `import`）。
pub fn run_tests_file(path: &str) -> Result<TestOutcome, LangError> {
    let program = parse_file(path)?;
    run_test_program(&program)
}

pub fn check_source(source: &str) -> Result<(Analysis, Vec<Stmt>), LangError> {
    let program = parse_source(source)?;
    let analysis = analyze(&program);
    let optimized = optimizer::optimize_program(&program);
    Ok((analysis, optimized))
}

pub fn compile_source(source: &str, target: &str) -> Result<String, LangError> {
    let program = parse_source(source)?;
    let analysis = analyze_or_error(&program)?;
    let optimized = optimizer::optimize_program(&program);
    match target {
        "plan" | "luck" | "gca" => Ok(render_program(&optimized)),
        "asm" | "assembly" => {
            let instrs = compile_program(&optimized, &analysis)?;
            Ok(render_asm(&instrs))
        }
        "rust" => crate::rustgen::emit_rust(&optimized).map_err(LangError::new),
        "c" => emit_c_target(&program),
        other => Err(LangError::new(format!("unknown compile target {other:?}"))),
    }
}

/// 嵌入式 C 目标（定点 Q32.32）：先展平模块，再按展开后的程序生成。
pub fn emit_c_target(program: &[Stmt]) -> Result<String, LangError> {
    let expanded = modules::expand_modules(program)?;
    let analysis = analyzer::analyze_flat(&expanded);
    if !analysis.errors.is_empty() {
        return Err(LangError::new(analysis.errors.join("; ")));
    }
    let optimized = optimizer::optimize_program(&expanded);
    crate::cgen::emit_c(&optimized).map_err(LangError::new)
}

pub fn run_asm_source(source: &str) -> Result<RunResult, LangError> {
    let instrs = parse_asm(source)?;
    verify_asm(&instrs)?;
    let link = asm::link_verified(&instrs);
    let vm = asm::run_linked(&link)?;
    Ok(run_result_from_vm(vm, Analysis::default()))
}

fn run_result_from_vm(vm: VmResult, analysis: Analysis) -> RunResult {
    RunResult {
        fields: vm.fields,
        snapshots: vm.snapshots,
        mus: vm.mus,
        cost: vm.cost,
        steps: vm.steps,
        outputs: vm.outputs,
        warnings: vm.warnings,
        ledger: vm.ledger,
        analysis,
    }
}


/// 编译管线的分阶段耗时与结构统计。
///
/// 用于在 CI 或本地验证“解析 → 模块展开 → 静态分析 → 优化 →
/// Luck-ASM 生成 → 静态验证”各阶段均成功且编译速度可度量。
#[derive(Clone, Debug)]
pub struct CompileReport {
    pub parse_ns: u128,
    pub expand_ns: u128,
    pub analyze_ns: u128,
    pub optimize_ns: u128,
    pub compile_ns: u128,
    pub verify_ns: u128,
    pub total_ns: u128,
    pub source_statements: usize,
    pub expanded_statements: usize,
    pub modules: usize,
    pub functions: usize,
    pub instructions: usize,
    pub labels: usize,
    pub builtins: usize,
}

fn count_stmts(stmts: &[Stmt]) -> usize {
    let mut total = 0usize;
    for st in stmts {
        total += 1;
        match st {
            Stmt::Repeat { body, .. }
            | Stmt::For { body, .. }
            | Stmt::ForEach { body, .. }
            | Stmt::While { body, .. } => total += count_stmts(body),
            Stmt::If { then_body, else_body, .. } => {
                total += count_stmts(then_body) + count_stmts(else_body);
            }
            Stmt::FnDef(f) => total += count_stmts(&f.body),
            Stmt::Module { body, .. } => total += count_stmts(body),
            Stmt::Export { inner, .. } => total += count_stmts(std::slice::from_ref(inner.as_ref())),
            _ => {}
        }
    }
    total
}

fn count_modules(stmts: &[Stmt]) -> usize {
    let mut total = 0usize;
    for st in stmts {
        match st {
            Stmt::Module { body, .. } => {
                total += 1 + count_modules(body);
            }
            Stmt::Export { inner, .. } => total += count_modules(std::slice::from_ref(inner.as_ref())),
            _ => {}
        }
    }
    total
}

fn compile_report_for_program(
    program: &[Stmt],
    parse_ns: u128,
    total_start: std::time::Instant,
) -> Result<CompileReport, LangError> {
    use std::time::Instant;
    let expand_start = Instant::now();
    let expanded = modules::expand_modules(program)?;
    let expand_ns = expand_start.elapsed().as_nanos();

    let analyze_start = Instant::now();
    let analysis = analyzer::analyze_flat(&expanded);
    let analyze_ns = analyze_start.elapsed().as_nanos();
    if !analysis.errors.is_empty() {
        return Err(LangError::new(analysis.errors.join("; ")));
    }

    let optimize_start = Instant::now();
    let optimized = optimizer::optimize_program(&expanded);
    let optimize_ns = optimize_start.elapsed().as_nanos();

    let compile_start = Instant::now();
    let instrs = asm::compile_program_expanded_unverified(&optimized, &analysis)?;
    let compile_ns = compile_start.elapsed().as_nanos();

    let verify_start = Instant::now();
    let asm_report = verify_asm(&instrs)?;
    let verify_ns = verify_start.elapsed().as_nanos();

    let total_ns = total_start.elapsed().as_nanos();
    let functions = optimized
        .iter()
        .filter(|st| matches!(st, Stmt::FnDef(_)))
        .count();
    Ok(CompileReport {
        parse_ns,
        expand_ns,
        analyze_ns,
        optimize_ns,
        compile_ns,
        verify_ns,
        total_ns,
        source_statements: count_stmts(program),
        expanded_statements: count_stmts(&expanded),
        modules: count_modules(program),
        functions,
        instructions: asm_report.instructions,
        labels: asm_report.labels,
        builtins: asm_report.builtins.len(),
    })
}

/// 测量并静态验证一段 Luck 源码的完整编译管线。
pub fn compile_report_source(source: &str) -> Result<CompileReport, LangError> {
    use std::time::Instant;
    let total_start = Instant::now();
    let parse_start = Instant::now();
    let program = parse_source(source)?;
    let parse_ns = parse_start.elapsed().as_nanos();
    compile_report_for_program(&program, parse_ns, total_start)
}

/// 测量并静态验证一个 Luck 源文件的完整编译管线（含相对导入解析）。
pub fn compile_report_file(path: &str) -> Result<CompileReport, LangError> {
    use std::time::Instant;
    let total_start = Instant::now();
    let parse_start = Instant::now();
    let program = parse_file(path)?;
    let parse_ns = parse_start.elapsed().as_nanos();
    compile_report_for_program(&program, parse_ns, total_start)
}

#[derive(Clone, Debug)]
pub struct BenchResult {
    pub iterations: usize,
    pub compile_ns: u128,
    pub run_total_ns: u128,
    pub run_min_ns: u128,
    pub run_mean_ns: u128,
    pub steps: usize,
    pub instructions: usize,
    pub outputs: usize,
}

fn benchmark_program(program: &[Stmt], analysis: &Analysis, iterations: usize) -> Result<BenchResult, LangError> {
    use std::time::Instant;
    let iters = iterations.max(1);
    let compile_start = Instant::now();
    let optimized = optimizer::optimize_program(program);
    let instrs = compile_program(&optimized, analysis)?;
    let compile_ns = compile_start.elapsed().as_nanos();

    // 验证/链接一次，后续所有迭代复用预解析跳转与函数入口。
    let link = asm::link_asm(&instrs)?;
    let warm = asm::run_linked(&link)?;
    let mut total = 0u128;
    let mut min = u128::MAX;
    let mut last_steps = warm.steps;
    let mut last_instructions = warm.instructions;
    let mut last_outputs = warm.outputs.len();
    for _ in 0..iters {
        let start = Instant::now();
        let res = asm::run_linked(&link)?;
        let elapsed = start.elapsed().as_nanos();
        total += elapsed;
        min = min.min(elapsed);
        last_steps = res.steps;
        last_instructions = res.instructions;
        last_outputs = res.outputs.len();
    }
    Ok(BenchResult {
        iterations: iters,
        compile_ns,
        run_total_ns: total,
        run_min_ns: min,
        run_mean_ns: total / iters as u128,
        steps: last_steps,
        instructions: last_instructions,
        outputs: last_outputs,
    })
}

pub fn benchmark_source(source: &str, iterations: usize) -> Result<BenchResult, LangError> {
    let program = parse_source(source)?;
    let analysis = analyze_or_error(&program)?;
    benchmark_program(&program, &analysis, iterations)
}

pub fn benchmark_file(path: &str, iterations: usize) -> Result<BenchResult, LangError> {
    let program = parse_file(path)?;
    let analysis = analyze_or_error(&program)?;
    benchmark_program(&program, &analysis, iterations)
}

pub fn json_escape(s: &str) -> String {
    let mut out = String::new();
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

fn json_str(s: &str) -> String {
    format!("\"{}\"", json_escape(s))
}

pub fn result_to_json(result: &RunResult) -> String {
    let mut out = String::new();
    out.push_str("{\n  \"fields\": {");
    let mut first = true;
    for (name, vals) in &result.fields {
        if !first { out.push(','); }
        first = false;
        let exact: Vec<String> = vals.iter().map(|v| json_str(&v.display_exact())).collect();
        out.push_str(&format!("\n    {}: {{\"exact\": [{}]}}", json_str(name), exact.join(", ")));
    }
    out.push_str("\n  },\n  \"snapshots\": {");
    first = true;
    for (name, vals) in &result.snapshots {
        if !first { out.push(','); }
        first = false;
        let exact: Vec<String> = vals.iter().map(|v| json_str(&v.display_exact())).collect();
        out.push_str(&format!("\n    {}: {{\"exact\": [{}]}}", json_str(name), exact.join(", ")));
    }
    out.push_str("\n  },\n  \"mus\": {");
    let mus_parts: Vec<String> = result
        .mus
        .iter()
        .map(|(k, v)| format!("{}: {}", json_str(k), json_str(&v.display_exact())))
        .collect();
    out.push_str(&mus_parts.join(", "));
    out.push_str("},\n  \"massfactor\": {");
    let mf_parts: Vec<String> = result
        .mus
        .iter()
        .map(|(k, v)| format!("{}: {}", json_str(k), json_str(&(Fraction::one() - v.clone()).display_exact())))
        .collect();
    out.push_str(&mf_parts.join(", "));
    out.push_str(&format!("}},\n  \"cost\": {},\n  \"steps\": {},", json_str(&result.cost.display_exact()), result.steps));
    out.push_str("\n  \"outputs\": [");
    let outputs: Vec<String> = result.outputs.iter().map(|s| json_str(s)).collect();
    out.push_str(&outputs.join(", "));
    out.push_str("],\n  \"warnings\": [");
    let warnings: Vec<String> = result.warnings.iter().map(|s| json_str(s)).collect();
    out.push_str(&warnings.join(", "));
    out.push_str("],\n  \"ledger\": [");
    for (i, entry) in result.ledger.iter().enumerate() {
        if i > 0 { out.push(','); }
        out.push('{');
        let fields: Vec<String> = entry
            .iter()
            .map(|(k, v)| format!("{}: {}", json_str(k), json_str(v)))
            .collect();
        out.push_str(&fields.join(", "));
        out.push('}');
    }
    out.push_str("],\n  \"analysis\": {\n    \"regions\": {");
    let region_parts: Vec<String> = result
        .analysis
        .regions
        .iter()
        .map(|(k, v)| {
            let nums: Vec<String> = v.iter().map(|i| i.to_string()).collect();
            format!("{}: [{}]", json_str(k), nums.join(", "))
        })
        .collect();
    out.push_str(&region_parts.join(", "));
    out.push_str("},\n    \"relations\": [");
    let rel_parts: Vec<String> = result
        .analysis
        .relations
        .iter()
        .map(|(a, b, rel)| {
            format!(
                "{{\"a\": {}, \"b\": {}, \"relation\": {}}}",
                json_str(a),
                json_str(b),
                json_str(rel)
            )
        })
        .collect();
    out.push_str(&rel_parts.join(", "));
    out.push_str(&format!("],\n    \"laminar\": {},\n    \"warnings\": [", result.analysis.laminar()));
    let aw: Vec<String> = result.analysis.warnings.iter().map(|s| json_str(s)).collect();
    out.push_str(&aw.join(", "));
    out.push_str("],\n    \"infos\": [");
    let ai: Vec<String> = result.analysis.infos.iter().map(|s| json_str(s)).collect();
    out.push_str(&ai.join(", "));
    out.push_str("]\n  }\n}\n");
    out
}
