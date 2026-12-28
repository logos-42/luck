#![forbid(unsafe_code)]

use std::env;
use std::fs;
use std::io::{self, BufRead, Read, Write};
use std::net::TcpListener;
use std::process;

use luck::analyzer::analyze;
use luck::ast::{fmt_field, render_program};
use luck::asm::{compile_program, optimize_asm, parse_asm, render_asm, run_asm, run_asm_with_config, verify_asm, VmConfig};
use luck::fraction::Fraction;
use luck::*;

fn cmd_app(args: &[String]) -> Result<i32, LangError> {
    let sub = args
        .first()
        .ok_or_else(|| LangError::new("app: expected `new`, `check`, `fmt`, `build`, or `dev`"))?;
    match sub.as_str() {
        "new" => {
            let name = args
                .get(1)
                .ok_or_else(|| LangError::new("app new: missing directory name"))?;
            let dir = std::path::Path::new(name);
            fs::create_dir_all(dir)
                .map_err(|e| LangError::new(format!("app new: cannot create {}: {e}", dir.display())))?;
            let file = dir.join("app.lk");
            if file.exists() {
                return Err(LangError::new(format!(
                    "app new: {} already exists",
                    file.display()
                )));
            }
            fs::write(&file, luck::app::app_template(name))
                .map_err(|e| LangError::new(format!("app new: cannot write {}: {e}", file.display())))?;
            println!("created {}", file.display());
            println!("next: {} app build {} --out {}/dist", "luck", file.display(), dir.display());
            Ok(0)
        }
        "check" => {
            let file = args
                .get(1)
                .ok_or_else(|| LangError::new("app check: missing .lk file"))?;
            let json = args.iter().any(|a| a == "--json");
            let src = fs::read_to_string(file)
                .map_err(|e| LangError::new(format!("app check: cannot read {file}: {e}")))?;
            let app = luck::app::parse_app(&src).map_err(LangError::new)?;
            luck::app::validate_app(&app).map_err(LangError::new)?;
            let _ = luck::app::build_app_html(&src).map_err(LangError::new)?;
            if json {
                println!(
                    "{{\"ok\":true,\"name\":{},\"states\":{},\"functions\":{},\"components\":{},\"screens\":{}}}",
                    luck::app::json_string(&app.name),
                    app.states.len(),
                    app.functions.len(),
                    app.components.len(),
                    app.screens.len()
                );
            } else {
                println!(
                    "ok: {} (states={} functions={} components={} screens={})",
                    app.name,
                    app.states.len(),
                    app.functions.len(),
                    app.components.len(),
                    app.screens.len()
                );
            }
            Ok(0)
        }
        "fmt" => {
            let file = args
                .get(1)
                .ok_or_else(|| LangError::new("app fmt: missing .lk file"))?;
            let check = args.iter().any(|a| a == "--check");
            let write = args.iter().any(|a| a == "--write");
            let force = args.iter().any(|a| a == "--force");
            let src = fs::read_to_string(file)
                .map_err(|e| LangError::new(format!("app fmt: cannot read {file}: {e}")))?;
            let formatted = luck::app::format_app_source(&src).map_err(LangError::new)?;
            if check {
                if formatted == src {
                    println!("ok: {file} is formatted");
                    return Ok(0);
                }
                eprintln!("would reformat {file}");
                return Ok(1);
            }
            if write {
                if formatted == src {
                    println!("unchanged {file}");
                    return Ok(0);
                }
                let comments = luck::app::count_comment_lines(&src);
                if comments > 0 && !force {
                    return Err(LangError::new(format!(
                        "app fmt: {file} has {comments} comment line(s) that --write would drop; use --force to accept"
                    )));
                }
                fs::write(file, &formatted)
                    .map_err(|e| LangError::new(format!("app fmt: cannot write {file}: {e}")))?;
                println!("formatted {file}");
                return Ok(0);
            }
            print!("{formatted}");
            Ok(0)
        }
        "build" | "dev" | "serve" => {
            let file = args
                .get(1)
                .ok_or_else(|| LangError::new("app: missing .lk file"))?;
            let mut out = "dist".to_string();
            let mut port: u16 = 8080;
            let mut i = 2usize;
            while i < args.len() {
                match args[i].as_str() {
                    "--out" => {
                        i += 1;
                        out = args
                            .get(i)
                            .ok_or_else(|| LangError::new("app: --out needs a directory"))?
                            .clone();
                    }
                    "--port" => {
                        i += 1;
                        port = args
                            .get(i)
                            .ok_or_else(|| LangError::new("app: --port needs a number"))?
                            .parse()
                            .map_err(|_| LangError::new("app: invalid --port"))?;
                    }
                    other => return Err(LangError::new(format!("app: unknown option {other:?}"))),
                }
                i += 1;
            }
            let built = luck::app::build_app_file(file, &out).map_err(LangError::new)?;
            println!("built {built}");
            if sub == "build" {
                return Ok(0);
            }
            serve_app(file, &out, port)
        }
        other => Err(LangError::new(format!(
            "app: unknown subcommand {other:?}; expected new, check, build, or dev"
        ))),
    }
}

fn serve_app(file: &str, out: &str, port: u16) -> Result<i32, LangError> {
    let listener = TcpListener::bind(("127.0.0.1", port))
        .map_err(|e| LangError::new(format!("app dev: cannot bind 127.0.0.1:{port}: {e}")))?;
    println!("serving http://127.0.0.1:{port}/ (rebuilds on request; Ctrl-C to stop)");
    const CSP: &str = "default-src 'self'; script-src 'self'; style-src 'self'; img-src 'self' data: https:; connect-src 'self' https: http:; object-src 'none'; base-uri 'self'; form-action 'self'; frame-ancestors 'none'";
    for stream in listener.incoming() {
        let Ok(mut stream) = stream else { continue; };
        let mut buf = [0u8; 4096];
        let n = stream.read(&mut buf).unwrap_or(0);
        let req = String::from_utf8_lossy(&buf[..n]);
        let req_path = req
            .lines()
            .next()
            .and_then(|l| l.split_whitespace().nth(1))
            .unwrap_or("/");
        let rel = if req_path == "/" { "index.html".to_string() } else { req_path.trim_start_matches('/').to_string() };
        let rebuilt = luck::app::build_app_file(file, out);
        if rel == "__luck_version" {
            let meta = fs::metadata(file).ok();
            let stamp = meta
                .map(|m| format!("{}:{}", m.len(), m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_nanos()).unwrap_or(0)))
                .unwrap_or_default();
            let header = format!("HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n", stamp.len());
            let _ = stream.write_all(header.as_bytes());
            let _ = stream.write_all(stamp.as_bytes());
            continue;
        }
        if rel == "dev.js" {
            let dev = b"let __luckStamp = null; setInterval(async () => { try { const r = await fetch('./__luck_version'); const t = await r.text(); if (__luckStamp === null) __luckStamp = t; else if (t !== __luckStamp) location.reload(); } catch (e) {} }, 500);";
            let header = format!("HTTP/1.1 200 OK\r\nContent-Type: text/javascript; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n", dev.len());
            let _ = stream.write_all(header.as_bytes());
            let _ = stream.write_all(dev);
            continue;
        }
        let (status, body, ctype) = if rebuilt.is_err() || rel.contains("..") {
            ("500 Internal Server Error", Vec::new(), "text/plain")
        } else {
            let path = std::path::Path::new(out).join(&rel);
            let mut body = fs::read(&path).unwrap_or_default();
            if rel == "index.html" {
                if let Ok(html) = String::from_utf8(body.clone()) {
                    body = html.replacen("</body>", "<script src=\"../dev.js\"></script>\n</body>", 1).into_bytes();
                }
            }
            let ctype = match path.extension().and_then(|e| e.to_str()).unwrap_or("") {
                "html" => "text/html; charset=utf-8",
                "js" => "text/javascript; charset=utf-8",
                "css" => "text/css; charset=utf-8",
                "webmanifest" => "application/manifest+json",
                "png" => "image/png",
                other => {
                    let _ = other;
                    "application/octet-stream"
                }
            };
            if body.is_empty() { ("404 Not Found", b"not found".to_vec(), "text/plain") } else { ("200 OK", body, ctype) }
        };
        let header = format!(
            "HTTP/1.1 {status}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nReferrer-Policy: strict-origin-when-cross-origin\r\nX-Frame-Options: DENY\r\nPermissions-Policy: geolocation=(), microphone=(), camera=()\r\nContent-Security-Policy: {CSP}\r\nConnection: close\r\n\r\n",
            body.len()
        );
        let _ = stream.write_all(header.as_bytes());
        let _ = stream.write_all(&body);
    }
    Ok(0)
}

fn usage() -> String {
    [
        "luck <command> [options]",
        "",
        "Commands:",
        "  run <file.lk|.lasm|.asm> [--json] [--no-summary] [-v]   (source or assembly auto-detect)",
        "  compile <file.lk> [--target asm|plan|rust] [-o <file>] [--json] [--stats] [--no-cache]  (default: asm)",
        "  selfhost <file.lk> [-o <file.asm>]   (embedded Luck compiler; no rustc/cargo)",
        "  verify <file.asm> [--json]",
        "  opt <file.asm> [-o <file>]",
        "  build <file.lk> [--dir lucky] [--target asm|rust] [--json]",
        "  test <file.lk> [--json] [--no-summary]",
        "  check <file.lk> [--json] [--effects] [--strict]",
        "  clean [--dir lucky]",
        "  fmt <file.lk> [--write|--check]",
        "  bench <file.lk> [--iterations N] [--json]",
        "  app new <name> | app check <file.lk> [--json] | app fmt <file.lk> [--write|--check] | app build <file.lk> [--out dir] | app dev <file.lk> [--out dir] [--port N]",
        "  lsp            (experimental stdio language server: diagnostics, formatting, hover, symbols, completion)",
        "  repl",
        "  version",
        "",
        "Aliases: r=run c=compile b=build s/boot/sh=selfhost; legacy run-asm verify-asm asm-opt",
        "",
        "Environment:",
        "  LUCK_MAX_STEPS, LUCK_MAX_STACK, LUCK_MAX_CALL_DEPTH, LUCK_MAX_OUTPUTS,",
        "  LUCK_MAX_VALUE_BITS",
        "",
        "Examples:",
        "  luck run examples/program.lk",
        "  luck compile examples/program.lk -o program.lasm",
        "  luck run program.lasm",
        "  luck selfhost examples/selfhost/t_add.lk -o t_add.lasm",
        "  luck build examples/program.lk",
        "  luck bench examples/program.lk --iterations 1000",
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
        println!("massfactor {name} = {}", (Fraction::one() - mu.clone()).display_exact());
    }
    println!("cost = {}", cost.display_exact());
    println!("steps = {steps}");
}

fn cmd_run(args: &[String]) -> Result<i32, LangError> {
    let file = args.first().ok_or_else(|| LangError::new("run: missing file"))?;
    let json = args.iter().any(|a| a == "--json");
    let no_summary = args.iter().any(|a| a == "--no-summary");
    let verbose = args.iter().any(|a| a == "-v" || a == "--verbose");
    let program = parse_file(file)?;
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
        print_summary(&result.fields, &result.mus, result.cost.clone(), result.steps);
    }
    Ok(0)
}

fn cmd_check(args: &[String]) -> Result<i32, LangError> {
    let file = args.first().ok_or_else(|| LangError::new("check: missing file"))?;
    let json = args.iter().any(|a| a == "--json");
    let effects_flag = args.iter().any(|a| a == "--effects" || a == "--strict");
    let strict = args.iter().any(|a| a == "--strict");
    let program = parse_file(file)?;
    let analysis = analyze(&program);
    let optimized = optimizer::optimize_program(&program);
    let effect_report = if effects_flag {
        Some(luck::effects::analyze_program(&program))
    } else {
        None
    };
    if strict {
        let report = effect_report
            .as_ref()
            .ok_or_else(|| LangError::new("check: internal missing effect report"))?;
        let caps = luck::capabilities::load().map_err(LangError::new)?;
        let bits = report.program.bits();
        let need_hw = bits & luck::effects::HARDWARE != 0;
        let need_goal = bits & luck::effects::PERSIST != 0;
        if (need_hw || need_goal) && !caps.declared {
            return Err(LangError::new(
                "capability check: hardware/goal effects require a luck.caps manifest",
            ));
        }
        if need_hw && !caps.has_hw() {
            return Err(LangError::new(
                "capability check: program uses hardware effects but luck.caps declares no hw capability",
            ));
        }
        if need_goal && !caps.has_goal() {
            return Err(LangError::new(
                "capability check: program uses persistent goal effects but luck.caps declares no goal capability",
            ));
        }
    }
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
        out.push_str("],\n");
        if let Some(r) = &effect_report {
            let bits = r.program.bits();
            out.push_str(&format!(
                "  \"effects\": {{\"bits\": {}, \"hardware\": {}, \"persist\": {}, \"io\": {}, \"assert\": {}, \"may_fail\": {}, \"external\": {}}},\n",
                bits,
                bits & luck::effects::HARDWARE != 0,
                bits & luck::effects::PERSIST != 0,
                bits & luck::effects::IO != 0,
                bits & luck::effects::ASSERT != 0,
                bits & luck::effects::MAY_FAIL != 0,
                bits & luck::effects::EXTERNAL != 0
            ));
        }
        out.push_str("  \"optimized\": \"");
        out.push_str(&json_escape(&render_program(&optimized)));
        out.push_str("\"\n}\n");
        print!("{out}");
        return Ok(if analysis.errors.is_empty() { 0 } else { 1 });
    }
    if let Some(r) = &effect_report {
        let bits = r.program.bits();
        println!(
            "effects: bits={} hardware={} persist={} io={} assert={} may_fail={} external={}",
            bits,
            bits & luck::effects::HARDWARE != 0,
            bits & luck::effects::PERSIST != 0,
            bits & luck::effects::IO != 0,
            bits & luck::effects::ASSERT != 0,
            bits & luck::effects::MAY_FAIL != 0,
            bits & luck::effects::EXTERNAL != 0
        );
        for (name, fe) in &r.functions {
            let fbits = fe.effects.bits();
            println!(
                "  fn {name}: hardware={} persist={} io={} assert={} may_fail={}",
                fbits & luck::effects::HARDWARE != 0,
                fbits & luck::effects::PERSIST != 0,
                fbits & luck::effects::IO != 0,
                fbits & luck::effects::ASSERT != 0,
                fbits & luck::effects::MAY_FAIL != 0
            );
        }
        let caps = luck::capabilities::load().map_err(LangError::new)?;
        println!(
            "capabilities: declared={} hw={:?} goal={:?} max_hw_calls={:?} max_goal_steps={:?}",
            caps.declared, caps.hw, caps.goal, caps.max_hw_calls, caps.max_goal_steps
        );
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
    let mut target = "asm".to_string();
    let mut json = false;
    let mut stats = false;
    let mut output_path: Option<String> = None;
    let mut no_cache = false;
    let mut i = 1usize;
    while i < args.len() {
        match args[i].as_str() {
            "--json" => json = true,
            "--stats" => stats = true,
            "--no-cache" => no_cache = true,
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
    if stats {
        // `--stats` 总是运行完整编译与静态验证管线，输出结构化耗时与规模报告。
        let report = compile_report_file(file)?;
        println!(
            "{{\"ok\": true, \"verified\": true, \"pipeline\": \"parse+expand+analyze+optimize+asm+verify\", \"parse_ns\": {}, \"expand_ns\": {}, \"analyze_ns\": {}, \"optimize_ns\": {}, \"compile_ns\": {}, \"verify_ns\": {}, \"total_ns\": {}, \"source_statements\": {}, \"expanded_statements\": {}, \"modules\": {}, \"functions\": {}, \"instructions\": {}, \"labels\": {}, \"builtins\": {}}}",
            report.parse_ns,
            report.expand_ns,
            report.analyze_ns,
            report.optimize_ns,
            report.compile_ns,
            report.verify_ns,
            report.total_ns,
            report.source_statements,
            report.expanded_statements,
            report.modules,
            report.functions,
            report.instructions,
            report.labels,
            report.builtins
        );
        return Ok(0);
    }
    let cache_on = !no_cache && std::env::var("LUCK_NO_CACHE").unwrap_or_default() != "1";
    let mut cache_key: Option<String> = None;
    let mut output: Option<String> = None;
    if cache_on {
        let src_text = fs::read_to_string(file).map_err(|e| LangError::new(format!("{file}: {e}")))?;
        let key = luck::clicache::compile_cache_key(&target, &src_text);
        let hit = luck::ops::cli_cache_read(&key);
        if !hit.is_empty() {
            output = Some(hit);
        }
        cache_key = Some(key);
    }
    let output = match output {
        Some(o) => o,
        None => {
            let program = parse_file(file)?;
            let analysis = analyze(&program);
            if !analysis.errors.is_empty() {
                for err in &analysis.errors {
                    eprintln!("error: {err}");
                }
                return Ok(2);
            }
            let optimized = optimizer::optimize_program(&program);
            let out = match target.as_str() {
                "plan" | "luck" | "gca" => render_program(&optimized),
                "asm" | "assembly" => render_asm(&compile_program(&optimized, &analysis)?),
                "rust" => emit_rust_target(&optimized)?,
                "c" => luck::emit_c_target(&program)?,
                other => return Err(LangError::new(format!("unknown compile target {other:?}"))),
            };
            if cache_on {
                if let Some(key) = &cache_key {
                    let _ = luck::ops::cli_cache_write(key, &out);
                }
            }
            out
        }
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

fn cmd_test(args: &[String]) -> Result<i32, LangError> {
    let file = args.first().ok_or_else(|| LangError::new("test: missing file"))?;
    let json = args.iter().any(|a| a == "--json");
    let no_summary = args.iter().any(|a| a == "--no-summary");
    let outcome = luck::run_tests_file(file)?;
    let result = &outcome.result;
    for w in &result.warnings {
        eprintln!("warning: {w}");
    }
    if !json {
        for line in &result.outputs {
            println!("{line}");
        }
        println!("ok: {} test(s) passed", outcome.tests);
        if !no_summary {
            print_summary(&result.fields, &result.mus, result.cost.clone(), result.steps);
        }
        return Ok(0);
    }
    let base = result_to_json(result);
    let trimmed = base.trim_end();
    let body = trimmed.strip_suffix('}').unwrap_or(trimmed);
    println!("{body}, \"tests\": {}, \"passed\": true}}", outcome.tests);
    Ok(0)
}

fn cmd_run_asm(args: &[String]) -> Result<i32, LangError> {
    let file = args.first().ok_or_else(|| LangError::new("run-asm: missing file"))?;
    let json = args.iter().any(|a| a == "--json");
    let no_summary = args.iter().any(|a| a == "--no-summary");
    let source = load(file)?;
    let instrs = parse_asm(&source)?;
    verify_asm(&instrs)?;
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
        print_summary(&result.fields, &result.mus, result.cost.clone(), result.steps);
    }
    Ok(0)
}

fn selfhost_unsupported(src: &str) -> Option<String> {
    const UNSUPPORTED: &[&str] = &[
        "struct", "tensor", "module", "for", "repeat", "break", "continue",
        "phase", "field", "region", "snapshot", "mu", "kappa", "flatten",
        "update", "import",
    ];
    let b = src.as_bytes();
    let mut i = 0usize;
    let n = b.len();
    while i < n {
        let c = b[i];
        if c == b'#' {
            while i < n && b[i] != b'\n' { i += 1; }
        } else if c == b'/' && i + 1 < n && b[i + 1] == b'/' {
            while i < n && b[i] != b'\n' { i += 1; }
        } else if c == b'"' {
            i += 1;
            while i < n {
                if b[i] == b'\\' && i + 1 < n { i += 2; }
                else if b[i] == b'"' { i += 1; break; }
                else { i += 1; }
            }
        } else if c.is_ascii_alphabetic() || c == b'_' {
            let st = i;
            while i < n && (b[i].is_ascii_alphanumeric() || b[i] == b'_') { i += 1; }
            let w = &src[st..i];
            if UNSUPPORTED.iter().any(|k| *k == w) {
                return Some(w.to_string());
            }
        } else {
            i += 1;
        }
    }
    None
}

const LUCKC_BOOT: &str = include_str!("../bootstrap/luckc_boot.lasm");

fn cmd_selfhost(args: &[String]) -> Result<i32, LangError> {
    let file = args.first().ok_or_else(|| LangError::new("selfhost: missing file"))?;
    let mut out_path: Option<String> = None;
    let mut i = 1usize;
    while i < args.len() {
        match args[i].as_str() {
            "-o" | "--output" => {
                i += 1;
                out_path = Some(args.get(i).cloned().ok_or_else(|| LangError::new("selfhost: -o needs a path"))?);
            }
            _ => {}
        }
        i += 1;
    }
    if !std::path::Path::new(file).is_file() {
        return Err(LangError::new(format!("{file}: missing source file (.lk)")));
    }
    let src_text = fs::read_to_string(file).map_err(|e| LangError::new(format!("{file}: {e}")))?;
    if let Some(kw) = selfhost_unsupported(&src_text) {
        return Err(LangError::new(format!(
            "selfhost: luckc fragment unsupported construct `{kw}` in {file} (use `luck compile {file} -o out.lasm` for the full language)"
        )));
    }
    let target_path = match &out_path {
        Some(p) => p.clone(),
        None => {
            let stamp = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            std::env::temp_dir()
                .join(format!("luck_selfhost_{}_{}.lasm", std::process::id(), stamp))
                .to_string_lossy()
                .to_string()
        }
    };
    if std::path::Path::new(&target_path).exists() {
        let _ = fs::remove_file(&target_path);
    }
    std::env::set_var("LUCK_SRC", file);
    std::env::set_var("LUCK_OUT", &target_path);
    let instrs = parse_asm(LUCKC_BOOT)?;
    let report = verify_asm(&instrs)?;
    let _ = report;
    let mut cfg = VmConfig::from_env();
    if cfg.max_steps < 100_000_000 {
        cfg.max_steps = 100_000_000;
    }
    let vm = run_asm_with_config(&instrs, &cfg)?;
    let text = fs::read_to_string(&target_path)
        .map_err(|e| LangError::new(format!("selfhost: compiler produced no output at {target_path}: {e}")))?;
    let out_instrs = parse_asm(&text)?;
    verify_asm(&out_instrs).map_err(|e| LangError::new(format!("selfhost: luckc fragment unsupported or codegen mismatch: {e}")))?;
    if out_path.is_none() {
        print!("{text}");
        let _ = fs::remove_file(&target_path);
    } else {
        let _ = vm;
        println!("selfhost: wrote {} ({} instructions)", target_path, out_instrs.len());
    }
    Ok(0)
}

fn cmd_bench(args: &[String]) -> Result<i32, LangError> {
    let file = args.first().ok_or_else(|| LangError::new("bench: missing file"))?;
    let mut iterations = 100usize;
    let mut json = false;
    let mut i = 1usize;
    while i < args.len() {
        match args[i].as_str() {
            "--iterations" | "-n" => {
                i += 1;
                let raw = args.get(i).ok_or_else(|| LangError::new("bench: --iterations needs a value"))?;
                iterations = raw.parse::<usize>().map_err(|_| LangError::new("bench: invalid iteration count"))?;
                if iterations == 0 {
                    return Err(LangError::new("bench: iterations must be >= 1"));
                }
            }
            "--json" => json = true,
            _ => {}
        }
        i += 1;
    }
    let result = benchmark_file(file, iterations)?;
    if json {
        println!(
            "{{\"file\": \"{}\", \"iterations\": {}, \"compile_ns\": {}, \"run_total_ns\": {}, \"run_min_ns\": {}, \"run_mean_ns\": {}, \"steps\": {}, \"instructions\": {}, \"outputs\": {}}}",
            json_escape(file),
            result.iterations,
            result.compile_ns,
            result.run_total_ns,
            result.run_min_ns,
            result.run_mean_ns,
            result.steps,
            result.instructions,
            result.outputs
        );
    } else {
        println!("bench {file}");
        println!("iterations = {}", result.iterations);
        println!("compile_ns = {}", result.compile_ns);
        println!("run_total_ns = {}", result.run_total_ns);
        println!("run_min_ns = {}", result.run_min_ns);
        println!("run_mean_ns = {}", result.run_mean_ns);
        println!("steps = {}", result.steps);
        println!("outputs = {}", result.outputs);
    }
    Ok(0)
}


fn cmd_verify_asm(args: &[String]) -> Result<i32, LangError> {
    let file = args.first().ok_or_else(|| LangError::new("verify-asm: missing file"))?;
    let json = args.iter().any(|a| a == "--json");
    let source = load(file)?;
    let instrs = parse_asm(&source)?;
    let report = verify_asm(&instrs)?;
    if json {
        let bs: Vec<String> = report.builtins.iter().map(|b| format!("\"{}\"", json_escape(b))).collect();
        println!(
            "{{\"file\": \"{}\", \"ok\": true, \"instructions\": {}, \"labels\": {}, \"functions\": {}, \"builtins\": [{}]}}",
            json_escape(file),
            report.instructions,
            report.labels,
            report.functions,
            bs.join(", ")
        );
    } else {
        println!("verified {file}: {} instructions, {} labels, {} functions, {} builtins",
            report.instructions, report.labels, report.functions, report.builtins.len());
    }
    Ok(0)
}


fn cmd_asm_opt(args: &[String]) -> Result<i32, LangError> {
    let file = args.first().ok_or_else(|| LangError::new("asm-opt: missing file"))?;
    let mut output_path: Option<String> = None;
    let mut i = 1usize;
    while i < args.len() {
        match args[i].as_str() {
            "-o" | "--output" => {
                i += 1;
                output_path = Some(
                    args.get(i)
                        .cloned()
                        .ok_or_else(|| LangError::new("asm-opt: -o needs a path"))?,
                );
            }
            _ => {}
        }
        i += 1;
    }
    let source = load(file)?;
    let instrs = parse_asm(&source)?;
    verify_asm(&instrs)?;
    let optimized = optimize_asm(&instrs);
    verify_asm(&optimized)?;
    let rendered = render_asm(&optimized);
    if let Some(path) = output_path {
        fs::write(&path, &rendered).map_err(|e| LangError::new(format!("{path}: {e}")))?;
    } else {
        print!("{rendered}");
    }
    Ok(0)
}

fn cmd_fmt(args: &[String]) -> Result<i32, LangError> {
    let file = args.first().ok_or_else(|| LangError::new("fmt: missing file"))?;
    let write = args.iter().any(|a| a == "--write" || a == "-w");
    let check = args.iter().any(|a| a == "--check");
    let source = load(file)?;
    let program = parse_source(&source)?;
    let formatted = render_program(&program);
    if check {
        if source == formatted {
            Ok(0)
        } else {
            eprintln!("{file}: would be reformatted");
            Ok(1)
        }
    } else if write {
        fs::write(file, &formatted).map_err(|e| LangError::new(format!("{file}: {e}")))?;
        Ok(0)
    } else {
        print!("{formatted}");
        Ok(0)
    }
}

fn arg_value(args: &[String], flag: &str) -> Option<String> {
    let idx = args.iter().position(|a| a == flag)?;
    args.get(idx + 1).cloned()
}

fn cmd_build(args: &[String]) -> Result<i32, LangError> {
    let mut file: Option<String> = None;
    let mut dir = luck::cache::DEFAULT_CACHE_DIR.to_string();
    let mut target = luck::cache::TARGET_ASM.to_string();
    let mut json = false;
    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "--json" => json = true,
            "--dir" => {
                i += 1;
                dir = args
                    .get(i)
                    .cloned()
                    .ok_or_else(|| LangError::new("build: --dir needs a value"))?;
            }
            "--target" | "-t" => {
                i += 1;
                target = args
                    .get(i)
                    .cloned()
                    .ok_or_else(|| LangError::new("build: --target needs a value"))?;
            }
            other if !other.starts_with('-') && file.is_none() => {
                file = Some(other.to_string());
            }
            _ => {}
        }
        i += 1;
    }
    let file = file.ok_or_else(|| LangError::new("build: missing file.lk"))?;
    let out = luck::cache::build_file_for_target(&file, std::path::Path::new(&dir), &target)?;
    if json {
        println!(
            "{{\"ok\": true, \"source\": \"{}\", \"target\": \"{}\", \"hash\": \"{}\", \"artifact\": \"{}\", \"cached\": {}, \"bytes\": {}, \"compile_ns\": {}, \"total_ns\": {}}}",
            json_escape(&out.source),
            json_escape(&out.target),
            out.hash,
            json_escape(&out.artifact),
            out.cached,
            out.bytes,
            out.compile_ns,
            out.total_ns
        );
    } else {
        println!(
            "{} {} -> {}/{} ({} bytes, target {}, compile {:.3} ms, total {:.3} ms)",
            if out.cached { "cached" } else { "compiled" },
            out.source,
            dir.trim_end_matches('/'),
            out.artifact,
            out.bytes,
            out.target,
            out.compile_ns as f64 / 1e6,
            out.total_ns as f64 / 1e6
        );
    }
    Ok(0)
}

fn cmd_clean(args: &[String]) -> Result<i32, LangError> {
    let dir = arg_value(args, "--dir").unwrap_or_else(|| luck::cache::DEFAULT_CACHE_DIR.to_string());
    let removed = luck::cache::clean_cache(std::path::Path::new(&dir))?;
    if removed {
        println!("removed {dir}");
    } else {
        println!("nothing to clean at {dir}");
    }
    Ok(0)
}

fn is_statement_start(line: &str) -> bool {
    let first = line.split_whitespace().next().unwrap_or("");
    matches!(
        first,
        "field" | "region" | "snapshot" | "mu" | "param" | "phase" | "shift"
            | "let" | "set" | "flatten" | "update" | "print" | "assert" | "repeat"
            | "for" | "if" | "while" | "break" | "continue" | "return" | "fn"
            | "module" | "import" | "use" | "pub" | "match" | "test"
    )
}

fn is_incomplete_parse(e: &LangError) -> bool {
    e.message.contains("unterminated")
        || e.message.contains("expected '}'")
        || e.message.contains("expected expression, got Eof")
        || e.message.contains("expected end of statement, got Eof")
}

fn cmd_repl() -> Result<i32, LangError> {
    let stdin = io::stdin();
    let mut stdout = io::stdout();
    let mut buffer = String::new();
    let mut printed_outputs = 0usize;
    println!("Luck {} REPL — :help for commands, :quit to exit", env!("CARGO_PKG_VERSION"));
    loop {
        print!("luck> ");
        let _ = stdout.flush();
        let mut line = String::new();
        let n = stdin.lock().read_line(&mut line).map_err(|e| LangError::new(e.to_string()))?;
        if n == 0 {
            break;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        match trimmed {
            ":quit" | ":q" | ":exit" => break,
            ":reset" => {
                buffer.clear();
                printed_outputs = 0;
                println!("reset");
                continue;
            }
            ":show" => {
                print!("{buffer}");
                continue;
            }
            ":help" => {
                println!(":quit  exit   :reset  clear program   :show  print accumulated source");
                println!("Enter statements (blocks may span lines) or a scalar expression to print it.");
                continue;
            }
            _ => {}
        }
        // 表达式简写：针对累积程序求值 `print <line>`。
        if !is_statement_start(trimmed) {
            let candidate = format!("{buffer}print {trimmed}\n");
            if let Ok(program) = parse_source(&candidate) {
                let analysis = analyze(&program);
                if analysis.errors.is_empty() {
                    match run_program(&program, &analysis) {
                        Ok(res) => {
                            for out in res.outputs.iter().skip(printed_outputs) {
                                println!("{out}");
                            }
                            printed_outputs = res.outputs.len();
                            continue;
                        }
                        Err(e) => {
                            eprintln!("error: {e}");
                            continue;
                        }
                    }
                }
            }
        }
        let saved = buffer.clone();
        buffer.push_str(&line);
        if !line.ends_with('\n') {
            buffer.push('\n');
        }
        match parse_source(&buffer) {
            Ok(program) => {
                let analysis = analyze(&program);
                if !analysis.errors.is_empty() {
                    for e in &analysis.errors {
                        eprintln!("error: {e}");
                    }
                    buffer = saved;
                    continue;
                }
                match run_program(&program, &analysis) {
                    Ok(res) => {
                        for w in &res.warnings {
                            eprintln!("warning: {w}");
                        }
                        for out in res.outputs.iter().skip(printed_outputs) {
                            println!("{out}");
                        }
                        printed_outputs = res.outputs.len();
                    }
                    Err(e) => {
                        eprintln!("error: {e}");
                        buffer = saved;
                    }
                }
            }
            Err(e) => {
                if is_incomplete_parse(&e) {
                    print!("... ");
                    let _ = stdout.flush();
                } else {
                    eprintln!("error: {e}");
                    buffer = saved;
                }
            }
        }
    }
    Ok(0)
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.is_empty() || args[0] == "-h" || args[0] == "--help" {
        println!("{}", usage());
        return;
    }
    if args[0] == "-V" || args[0] == "--version" || args[0] == "version" {
        println!(
            "luck {} (asm-isa {}, cache {})",
            LUCK_VERSION, ASM_ISA_VERSION, CACHE_FORMAT_VERSION
        );
        return;
    }
    let cmd = args[0].as_str();
    let rest = &args[1..];
    let result = match cmd {
        "run" | "r" => {
            let low = rest.first().map(|f| f.to_ascii_lowercase()).unwrap_or_default();
            if low.ends_with(".lasm") || low.ends_with(".asm") {
                cmd_run_asm(rest)
            } else {
                cmd_run(rest)
            }
        }
        "test" => cmd_test(rest),
        "check" => cmd_check(rest),
        "compile" | "c" => cmd_compile(rest),
        "selfhost" | "s" | "boot" | "sh" => cmd_selfhost(rest),
        "run-asm" => cmd_run_asm(rest),
        "verify" | "verify-asm" => cmd_verify_asm(rest),
        "opt" | "asm-opt" => cmd_asm_opt(rest),
        "build" | "b" => cmd_build(rest),
        "clean" | "distclean" => cmd_clean(rest),
        "fmt" => cmd_fmt(rest),
        "bench" | "benchmark" => cmd_bench(rest),
        "app" => cmd_app(rest),
        "lsp" => luck::lsp::serve_stdio().map_err(LangError::new).map(|_| 0),
        "repl" => cmd_repl(),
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
