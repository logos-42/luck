use std::env;
use std::fs;
use std::process;

use luckin::analyzer::analyze;
use luckin::ast::{fmt_field, render_program};
use luckin::asm::{compile_program, parse_asm, render_asm, run_asm};
use luckin::fraction::Fraction;
use luckin::*;

fn usage() -> String {
    [
        "luckin <command> [options]",
        "",
        "Commands:",
        "  run <file.luckin> [--json] [--no-summary] [-v]",
        "  check <file.luckin> [--json]",
        "  compile <file.luckin> [--target plan|asm] [--json] [-o <file>]",
        "  run-asm <file.asm> [--json] [--no-summary]",
        "",
        "Examples:",
        "  luckin run examples/program.luckin",
        "  luckin compile examples/program.luckin --target asm",
        "  luckin run-asm out.asm",
    ]
    .join("\n")
}

fn load(path: &str) -> Result<String, LangError> {
    fs::read_to_string(path).map_err(|e| LangError::new(format!("{path}: {e}")))
}

fn print_summary(fields: &std::collections::BTreeMap<String, Vec<Fraction>>, mus: &std::collections::BTreeMap<String, Fraction>, cost: Fraction, steps: usize) {
    println!("-- final --");
    for (name, values) in fields {
        println!("field {name} = {}", fmt_field(values));
    }
    for (name, mu) in mus {
        println!("mu {name} = {}", mu.display_exact());
        println!("massfactor {name} = {}", (Fraction::one() - *mu).display_exact());
    }
    println!("cost = {}", cost.display_exact());
    println!("steps = {steps}");
}

fn cmd_run(args: &[String]) -> Result<i32, LangError> {
    let file = args.first().ok_or_else(|| LangError::new("run: missing file"))?;
    let json = args.iter().any(|a| a == "--json");
    let no_summary = args.iter().any(|a| a == "--no-summary");
    let verbose = args.iter().any(|a| a == "-v" || a == "--verbose");
    let source = load(file)?;
    let program = parse_source(&source)?;
    let analysis = analyze(&program);
    for w in &analysis.warnings {
        eprintln!("warning: {w}");
    }
    if verbose {
        for info in &analysis.infos {
            eprintln!("info: {info}");
        }
    }
    if !analysis.errors.is_empty() {
        for err in &analysis.errors {
            eprintln!("error: {err}");
        }
        return Ok(2);
    }
    let result = run_program(&program, &analysis)?;
    for w in &result.warnings {
        eprintln!("warning: {w}");
    }
    if json {
        print!("{}", result_to_json(&result));
        return Ok(0);
    }
    for line in &result.outputs {
        println!("{line}");
    }
    if !no_summary {
        print_summary(&result.fields, &result.mus, result.cost, result.steps);
    }
    Ok(0)
}

fn cmd_check(args: &[String]) -> Result<i32, LangError> {
    let file = args.first().ok_or_else(|| LangError::new("check: missing file"))?;
    let json = args.iter().any(|a| a == "--json");
    let source = load(file)?;
    let program = parse_source(&source)?;
    let analysis = analyze(&program);
    let optimized = optimizer::optimize_program(&program);
    if json {
        let mut out = String::new();
        out.push_str("{\n  \"regions\": {");
        let regs: Vec<String> = analysis
            .regions
            .iter()
            .map(|(k, v)| {
                let nums: Vec<String> = v.iter().map(|i| i.to_string()).collect();
                format!("{}: [{}]", json_escape(k), nums.join(", "))
            })
            .collect();
        out.push_str(&regs.join(", "));
        out.push_str("},\n  \"relations\": [");
        let rels: Vec<String> = analysis
            .relations
            .iter()
            .map(|(a, b, rel)| {
                format!(
                    "{{\"a\": \"{}\", \"b\": \"{}\", \"relation\": \"{}\"}}",
                    json_escape(a),
                    json_escape(b),
                    json_escape(rel)
                )
            })
            .collect();
        out.push_str(&rels.join(", "));
        out.push_str(&format!("],\n  \"laminar\": {},\n  \"warnings\": [", analysis.laminar()));
        let ws: Vec<String> = analysis.warnings.iter().map(|w| format!("\"{}\"", json_escape(w))).collect();
        out.push_str(&ws.join(", "));
        out.push_str("],\n  \"infos\": [");
        let is: Vec<String> = analysis.infos.iter().map(|w| format!("\"{}\"", json_escape(w))).collect();
        out.push_str(&is.join(", "));
        out.push_str("],\n  \"errors\": [");
        let es: Vec<String> = analysis.errors.iter().map(|w| format!("\"{}\"", json_escape(w))).collect();
        out.push_str(&es.join(", "));
        out.push_str("],\n  \"optimized\": \"");
        out.push_str(&json_escape(&render_program(&optimized)));
        out.push_str("\"\n}\n");
        print!("{out}");
        return Ok(if analysis.errors.is_empty() { 0 } else { 1 });
    }
    for err in &analysis.errors {
        eprintln!("error: {err}");
    }
    for w in &analysis.warnings {
        println!("warning: {w}");
    }
    for info in &analysis.infos {
        println!("info: {info}");
    }
    if analysis.errors.is_empty() {
        if analysis.laminar() {
            println!("laminar: yes (all flatten controls commute as field maps)");
        } else {
            println!("laminar: no (overlapping controls make order semantic)");
        }
        println!("-- optimized plan --");
        print!("{}", render_program(&optimized));
    }
    Ok(if analysis.errors.is_empty() { 0 } else { 1 })
}

fn cmd_compile(args: &[String]) -> Result<i32, LangError> {
    let file = args.first().ok_or_else(|| LangError::new("compile: missing file"))?;
    let mut target = "plan".to_string();
    let mut json = false;
    let mut output_path: Option<String> = None;
    let mut i = 1usize;
    while i < args.len() {
        match args[i].as_str() {
            "--json" => json = true,
            "--target" | "-t" => {
                i += 1;
                target = args.get(i).cloned().ok_or_else(|| LangError::new("compile: --target needs a value"))?;
            }
            "-o" | "--output" => {
                i += 1;
                output_path = Some(args.get(i).cloned().ok_or_else(|| LangError::new("compile: -o needs a path"))?);
            }
            _ => {}
        }
        i += 1;
    }
    let source = load(file)?;
    let program = parse_source(&source)?;
    let analysis = analyze(&program);
    if !analysis.errors.is_empty() {
        for err in &analysis.errors {
            eprintln!("error: {err}");
        }
        return Ok(2);
    }
    let optimized = optimizer::optimize_program(&program);
    let output = match target.as_str() {
        "plan" | "luckin" | "gca" => render_program(&optimized),
        "asm" | "assembly" => render_asm(&compile_program(&optimized, &analysis)?),
        other => return Err(LangError::new(format!("unknown compile target {other:?}"))),
    };
    if let Some(path) = output_path {
        fs::write(&path, &output).map_err(|e| LangError::new(format!("{path}: {e}")))?;
        return Ok(0);
    }
    if json {
        println!(
            "{{\"target\": \"{}\", \"output\": \"{}\"}}",
            json_escape(&target),
            json_escape(&output)
        );
    } else {
        print!("{output}");
    }
    Ok(0)
}

fn cmd_run_asm(args: &[String]) -> Result<i32, LangError> {
    let file = args.first().ok_or_else(|| LangError::new("run-asm: missing file"))?;
    let json = args.iter().any(|a| a == "--json");
    let no_summary = args.iter().any(|a| a == "--no-summary");
    let source = load(file)?;
    let instrs = parse_asm(&source)?;
    let vm = run_asm(&instrs)?;
    let result = RunResult {
        fields: vm.fields,
        snapshots: vm.snapshots,
        mus: vm.mus,
        cost: vm.cost,
        steps: vm.steps,
        outputs: vm.outputs,
        warnings: vm.warnings,
        ledger: vm.ledger,
        analysis: analyze(&[]),
    };
    for w in &result.warnings {
        eprintln!("warning: {w}");
    }
    if json {
        print!("{}", result_to_json(&result));
        return Ok(0);
    }
    for line in &result.outputs {
        println!("{line}");
    }
    if !no_summary {
        print_summary(&result.fields, &result.mus, result.cost, result.steps);
    }
    Ok(0)
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.is_empty() || args[0] == "-h" || args[0] == "--help" {
        println!("{}", usage());
        return;
    }
    let cmd = args[0].as_str();
    let rest = &args[1..];
    let result = match cmd {
        "run" => cmd_run(rest),
        "check" => cmd_check(rest),
        "compile" => cmd_compile(rest),
        "run-asm" => cmd_run_asm(rest),
        other => Err(LangError::new(format!("unknown command {other:?}\n{}", usage()))),
    };
    match result {
        Ok(code) => process::exit(code),
        Err(e) => {
            eprintln!("error: {e}");
            process::exit(2);
        }
    }
}
