use std::collections::BTreeMap;
use std::fmt;

pub mod analyzer;
pub mod asm;
pub mod ast;
pub mod fraction;
pub mod optimizer;
pub mod parser;

use crate::analyzer::{analyze, analyze_or_error, Analysis};
use crate::ast::*;
use crate::asm::{compile_program, parse_asm, render_asm, run_asm, VmResult};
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

pub fn analyze_source(source: &str) -> Result<Analysis, LangError> {
    let program = parse_source(source)?;
    Ok(analyze(&program))
}

pub fn run_program(program: &[Stmt], analysis: &Analysis) -> Result<RunResult, LangError> {
    let instrs = compile_program(program, analysis)?;
    let vm = run_asm(&instrs)?;
    Ok(run_result_from_vm(vm, analysis.clone()))
}

pub fn run_source(source: &str) -> Result<RunResult, LangError> {
    let program = parse_source(source)?;
    let analysis = analyze_or_error(&program)?;
    run_program(&program, &analysis)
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
        "plan" | "luckin" | "gca" => Ok(render_program(&optimized)),
        "asm" | "assembly" => {
            let instrs = compile_program(&optimized, &analysis)?;
            Ok(render_asm(&instrs))
        }
        other => Err(LangError::new(format!("unknown compile target {other:?}"))),
    }
}

pub fn run_asm_source(source: &str) -> Result<RunResult, LangError> {
    let instrs = parse_asm(source)?;
    let vm = run_asm(&instrs)?;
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
