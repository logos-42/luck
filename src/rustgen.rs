//! 原生后端（AOT）：把 Luck 的一个整数/字符串/数组/控制流子集转译成 Rust 源码，
//! 由系统 rustc 编译成本机二进制。目标：让 "用 Luck 写的编译器" 以原生速度
//! 编译自身（与 Rust 版 `lk` 同量级），而不必把栈式 VM 的每条指令都跑一遍解释器。
//!
//! 支持的子集（足够覆盖 examples/selfhost/luckc.luck）：
//! - 语句：let/set（含 `x = x + e` 就地累加、`x = append(x, e)` 就地 push）、
//!   print/assert/return/if/while/break/continue、顶层语句与 fn 定义。
//! - 表达式：整数（i128）、字符串、数组字面量、变量、a[i]、一元负、+ - * %、
//!   用户函数调用、内建：len/append/str/slice/index_of/ord/chr/scan_span/
//!   scan_until/env/read_file/write_file/file_exists。
//! - 条件：比较/truthy/not/and/or（短路语义与 VM 一致）。
//! 不在子集内的一律返回编译错误，不静默降级。

use std::collections::BTreeMap;

use crate::ast::*;

pub fn emit_rust(program: &[Stmt]) -> Result<String, String> {
    let mut gen = Gen::new();
    gen.collect_globals(program);
    gen.collect_functions(program)?;
    let mut out = String::new();
    out.push_str(PRELUDE);
    out.push_str("\n");
    // State struct with globals
    out.push_str("struct State {\n");
    for g in &gen.globals {
        out.push_str(&format!("    g_{}: V,\n", g));
    }
    out.push_str("}\nimpl State {\n    fn new() -> Self {\n        State {\n");
    for g in &gen.globals {
        out.push_str(&format!("            g_{}: V::Nil,\n", g));
    }
    out.push_str("        }\n    }\n");
    // functions
    let funcs = gen.functions.clone();
    for f in &funcs {
        out.push_str(&gen.emit_function(f)?);
    }
    // main
    let top: Vec<Stmt> = program
        .iter()
        .filter(|s| !matches!(s, Stmt::FnDef(_) | Stmt::Export { .. }))
        .cloned()
        .collect();
    out.push_str("    fn run(&mut self) -> Result<(), String> {\n");
    gen.locals.clear();
    for st in &top {
        out.push_str(&gen.indent_stmt(st, 2)?);
    }
    out.push_str("        Ok(())\n    }\n}\n");
    out.push_str("fn lits_init() {\n");
    for l in &gen.lits {
        out.push_str(&format!("    lits_push({});\n", rust_str_escape(l)));
    }
    out.push_str("}\n");
    out.push_str(
        "fn main() {\n    lits_init();\n    let mut st = State::new();\n    if let Err(e) = st.run() {\n        eprintln!(\"error: {e}\");\n        std::process::exit(1);\n    }\n}\n",
    );
    Ok(out)
}

struct Gen {
    in_fn: bool,
    lits: Vec<String>,
    lit_ids: BTreeMap<String, usize>,
    globals: Vec<String>,
    functions: Vec<Function>,
    locals: Vec<String>,
    temp: usize,
    indent: usize,
}

impl Gen {
    fn new() -> Self {
        Gen {
            in_fn: false,
            lits: Vec::new(),
            lit_ids: BTreeMap::new(),
            globals: Vec::new(),
            functions: Vec::new(),
            locals: Vec::new(),
            temp: 0,
            indent: 0,
        }
    }

    fn collect_globals(&mut self, program: &[Stmt]) {
        for st in program {
            match st {
                Stmt::Let { name, .. } | Stmt::Set { name, .. } => {
                    if !self.globals.contains(name) {
                        self.globals.push(name.clone());
                    }
                }
                _ => {}
            }
        }
    }

    fn collect_functions(&mut self, program: &[Stmt]) -> Result<(), String> {
        for st in program {
            match st {
                Stmt::FnDef(f) => self.functions.push(f.clone()),
                Stmt::Export { inner, .. } => {
                    if let Stmt::FnDef(f) = inner.as_ref() {
                        self.functions.push(f.clone());
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn ind(&self, n: usize) -> String {
        "    ".repeat(n)
    }

    fn func_name(name: &str) -> String {
        format!("f_{}", mangle(name))
    }

    fn emit_function(&mut self, f: &Function) -> Result<String, String> {
        self.in_fn = true;
        self.locals.clear();
        for p in &f.params {
            self.locals.push(p.clone());
        }
        // hoist all let targets in body (function-scoped codegen)
        let mut names: Vec<String> = Vec::new();
        collect_let_names(&f.body, &mut names);
        for n in names {
            if !self.locals.contains(&n) {
                self.locals.push(n);
            }
        }
        let mut out = String::new();
        let params: Vec<String> = f
            .params
            .iter()
            .map(|p| format!("l_{}: V", mangle(p)))
            .collect();
        out.push_str(&format!(
            "    fn {}(&mut self{}) -> V {{\n",
            Gen::func_name(&f.name),
            if params.is_empty() {
                String::new()
            } else {
                format!(", {}", params.join(", "))
            }
        ));
        for n in &self.locals {
            if !f.params.contains(n) {
                out.push_str(&format!("        let mut l_{}: V = V::Nil;\n", mangle(n)));
            }
        }
        for st in &f.body {
            out.push_str(&self.indent_stmt(st, 2)?);
        }
        out.push_str("        return vi(0);\n    }\n");
        self.in_fn = false;
        Ok(out)
    }

    fn indent_stmt(&mut self, st: &Stmt, depth: usize) -> Result<String, String> {
        let pad = self.ind(depth);
        let mut out = String::new();
        match st {
            Stmt::Let { name, expr, line } => {
                // 顶层（run）的 let 落成全局字段；函数内的 let 是局部变量
                if !self.in_fn {
                    out.push_str(&format!("{}self.g_{} = {};\n", pad, mangle(name), self.expr(expr, *line)?));
                } else {
                    out.push_str(&format!("{}l_{} = {};\n", pad, mangle(name), self.expr(expr, *line)?));
                }
            }
            Stmt::Set { name, expr, line } => {
                let target = self.var_ref(name, *line)?;
                // 就地优化：x = append(x, e)
                if let Some(elem) = append_self_arg(name, expr) {
                    let tmp = self.next_temp();
                    out.push_str(&format!(
                        "{}let t{tmp} = {};\n{}append_self(&mut {}, t{tmp});\n",
                        pad,
                        self.expr(elem, *line)?,
                        pad,
                        target
                    ));
                    return Ok(out);
                }
                // 就地优化：x = x + t1 + t2 ...（先求各项再累加；各项不引用 x 时语义一致）
                if let Some(terms) = add_chain_terms(name, expr) {
                    let mut tmps = Vec::new();
                    for term in terms {
                        let tmp = self.next_temp();
                        out.push_str(&format!("{}let t{tmp} = {};\n", pad, self.expr(term, *line)?));
                        tmps.push(format!("t{tmp}"));
                    }
                    for t in tmps {
                        out.push_str(&format!("{}add_self(&mut {}, {});\n", pad, target, t));
                    }
                    return Ok(out);
                }
                out.push_str(&format!("{}{} = {};\n", pad, target, self.expr(expr, *line)?));
            }
            Stmt::Print { expr, line } => {
                let label = render_expr(expr);
                out.push_str(&format!(
                    "{}println!(\"{{}} = {{}}\", {}, disp(&{}));\n",
                    pad,
                    rust_str_escape(&label),
                    self.expr(expr, *line)?
                ));
            }
            Stmt::Assert { cond, line } => {
                out.push_str(&format!(
                    "{}if !({}) {{ return Err(\"assertion failed at line {}\".to_string()); }}\n",
                    pad,
                    self.bool_expr(cond)?,
                    line
                ));
            }
            Stmt::Return { expr, line } => {
                out.push_str(&format!("{}return {};\n", pad, self.expr(expr, *line)?));
            }
            Stmt::Break { .. } => out.push_str(&format!("{}break;\n", pad)),
            Stmt::Continue { .. } => out.push_str(&format!("{}continue;\n", pad)),
            Stmt::If { cond, then_body, else_body, .. } => {
                out.push_str(&format!("{}if {} {{\n", pad, self.bool_expr(cond)?));
                for s in then_body {
                    out.push_str(&self.indent_stmt(s, depth + 1)?);
                }
                out.push_str(&format!("{}}} else {{\n", pad));
                for s in else_body {
                    out.push_str(&self.indent_stmt(s, depth + 1)?);
                }
                out.push_str(&format!("{}}}\n", pad));
            }
            Stmt::While { cond, body, .. } => {
                out.push_str(&format!("{}while {} {{\n", pad, self.bool_expr(cond)?));
                for s in body {
                    out.push_str(&self.indent_stmt(s, depth + 1)?);
                }
                out.push_str(&format!("{}}}\n", pad));
            }
            other => {
                return Err(format!(
                    "native backend: unsupported statement at line {}: {}",
                    other.line(),
                    render_stmt(other, 0).trim()
                ));
            }
        }
        Ok(out)
    }

    fn lit(&mut self, text: &str) -> String {
        if let Some(id) = self.lit_ids.get(text) {
            return format!("v_lit({id})");
        }
        let id = self.lits.len();
        self.lits.push(text.to_string());
        self.lit_ids.insert(text.to_string(), id);
        format!("v_lit({id})")
    }

    fn next_temp(&mut self) -> usize {
        self.temp += 1;
        self.temp
    }

    fn var_ref(&self, name: &str, line: usize) -> Result<String, String> {
        if self.locals.contains(&name.to_string()) {
            return Ok(format!("l_{}", mangle(name)));
        }
        if self.globals.contains(&name.to_string()) {
            return Ok(format!("self.g_{}", mangle(name)));
        }
        Err(format!("native backend: unknown variable {name:?} at line {line}"))
    }

    /// 以表达式形式取变量（用于读）。
    fn var_expr(&self, name: &str, line: usize) -> Result<String, String> {
        if self.locals.contains(&name.to_string()) {
            return Ok(format!("l_{}.clone()", mangle(name)));
        }
        if self.globals.contains(&name.to_string()) {
            return Ok(format!("self.g_{}.clone()", mangle(name)));
        }
        Err(format!("native backend: unknown variable {name:?} at line {line}"))
    }

    fn expr(&mut self, e: &Expr, line: usize) -> Result<String, String> {
        match e {
            Expr::Number(f, _) => {
                if !f.is_integer() {
                    return Err(format!(
                        "native backend: only integer literals supported (got {}) at line {line}",
                        f.display_exact()
                    ));
                }
                let v: i128 = f
                    .display_exact()
                    .parse()
                    .map_err(|_| format!("native backend: integer out of i128 range at line {line}"))?;
                Ok(format!("vi({v}i128)"))
            }
            Expr::String(s, _) => Ok(self.lit(s)),
            Expr::Array(items, _) => {
                let mut parts = Vec::new();
                for it in items {
                    parts.push(self.expr(it, line)?);
                }
                Ok(format!("V::arr(vec![{}])", parts.join(", ")))
            }
            Expr::Var(name, l) => self.var_expr(name, *l),
            Expr::Neg(inner, _) => Ok(format!("neg_v({})", self.expr(inner, line)?)),
            Expr::Binary { op, left, right, .. } => {
                let l = self.expr(left, line)?;
                let r = self.expr(right, line)?;
                match op {
                    BinOp::Add => Ok(format!("add_v({l}, {r})")),
                    BinOp::Sub => Ok(format!("sub_v({l}, {r})")),
                    BinOp::Mul => Ok(format!("mul_v({l}, {r})")),
                    BinOp::Mod => Ok(format!("mod_v({l}, {r})")),
                    BinOp::Div => Ok(format!("div_v({l}, {r})")),
                    BinOp::Pow => Ok(format!("pow_v({l}, {r})")),
                }
            }
            Expr::Index { target, index, .. } => Ok(format!(
                "index_v({}, {})",
                self.expr(target, line)?,
                self.expr(index, line)?
            )),
            Expr::Call { name, args, line: l } => {
                // 用户函数优先
                if self.functions.iter().any(|f| &f.name == name) {
                    // 先把实参求值到临时变量，再调用方法：避免嵌套调用对 &mut self 的二次借用。
                    let mut block = String::from("{ ");
                    let mut names = Vec::new();
                    for (i, a) in args.iter().enumerate() {
                        let tmp = format!("__a{i}");
                        block.push_str(&format!("let {tmp} = {}; ", self.expr(a, *l)?));
                        names.push(tmp);
                    }
                    block.push_str(&format!(
                        "self.{}({}) }}",
                        Gen::func_name(name),
                        names.join(", ")
                    ));
                    return Ok(block);
                }
                if args.len() > 8 {
                    return Err(format!("native backend: builtin {name} with >8 args unsupported"));
                }
                let mut parts = Vec::new();
                for a in args {
                    parts.push(self.expr(a, *l)?);
                }
                match name.as_str() {
                    "ord" if args.len() == 1 => {
                        if let Expr::Index { target, index, .. } = &args[0] {
                            return Ok(format!(
                                "ord_index(&{}, &{})",
                                self.expr(target, *l)?,
                                self.expr(index, *l)?
                            ));
                        }
                        Ok(format!("bi_ord({})", parts[0]))
                    }
                    "len" | "append" | "str" | "slice" | "index_of" | "ord" | "chr"
                    | "scan_span" | "scan_until" | "env" | "read_file" | "write_file"
                    | "file_exists" | "to_string" | "char_class" | "char_class_at" | "next_token" | "brace_pairs" | "join_str" | "in_list" | "tokenize_all" | "hash_str" | "cache_get" | "cache_put" | "split_str" | "fn_span_key" | "cache_get_many" | "fn_cache_blocks" | "fn_cache_save" | "parallel_available" | "token_key_scan" => {
                        Ok(format!("bi_{}({})", name, parts.join(", ")))
                    }
                    other => Err(format!("native backend: builtin {other:?} unsupported at line {l}")),
                }
            }
            other => Err(format!(
                "native backend: unsupported expression at line {line}: {:?}",
                std::mem::discriminant(other)
            )),
        }
    }

    fn bool_expr(&mut self, b: &BoolExpr) -> Result<String, String> {
        match b {
            BoolExpr::Compare { left, op, right, line } => {
                let l = self.expr(left, *line)?;
                let r = self.expr(right, *line)?;
                let f = match op {
                    CmpOp::Eq => "eq_v",
                    CmpOp::Ne => "ne_v",
                    CmpOp::Lt => "lt_v",
                    CmpOp::Le => "le_v",
                    CmpOp::Gt => "gt_v",
                    CmpOp::Ge => "ge_v",
                };
                Ok(format!("{f}(&{l}, &{r})"))
            }
            BoolExpr::Truthy { expr, line } => Ok(format!("truthy(&{})", self.expr(expr, *line)?)),
            BoolExpr::Not(inner, _) => Ok(format!("!({})", self.bool_expr(inner)?)),
            BoolExpr::And(a, b, _) => {
                // 右侧可能含函数调用/副作用：用块表达式保证短路求值且不重复求值
                let bl = self.bool_expr(a)?;
                let br = self.bool_expr(b)?;
                Ok(format!(
                    "if {bl} {{ {br} }} else {{ false }}"
                ))
            }
            BoolExpr::Or(a, b, _) => {
                let bl = self.bool_expr(a)?;
                let br = self.bool_expr(b)?;
                Ok(format!(
                    "if {bl} {{ true }} else {{ {br} }}"
                ))
            }
        }
    }
}

fn mangle(name: &str) -> String {
    let mut out = String::new();
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            out.push(ch);
        } else {
            out.push('_');
        }
    }
    if out.chars().next().map(|c| c.is_ascii_digit()).unwrap_or(true) {
        out.insert(0, 'v');
    }
    out
}

fn rust_str_escape(s: &str) -> String {
    let mut out = String::from("\"");
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 32 => out.push_str(&format!("\\u{{{:x}}}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn collect_let_names(stmts: &[Stmt], out: &mut Vec<String>) {
    for st in stmts {
        match st {
            Stmt::Let { name, .. } => {
                if !out.contains(name) {
                    out.push(name.clone());
                }
            }
            Stmt::If { then_body, else_body, .. } => {
                collect_let_names(then_body, out);
                collect_let_names(else_body, out);
            }
            Stmt::While { body, .. } | Stmt::Repeat { body, .. } | Stmt::For { body, .. } => {
                collect_let_names(body, out);
            }
            Stmt::ForEach { body, .. } => collect_let_names(body, out),
            _ => {}
        }
    }
}

fn append_self_arg<'a>(name: &str, expr: &'a Expr) -> Option<&'a Expr> {
    if let Expr::Call { name: cname, args, .. } = expr {
        if cname == "append" && args.len() == 2 {
            if let Expr::Var(v, _) = &args[0] {
                if v == name {
                    return Some(&args[1]);
                }
            }
        }
    }
    None
}

/// 识别 x = x + t1 + t2 ...（左结合加法链，最左是同一个变量 x，且各项不引用 x）。
fn add_chain_terms<'a>(name: &str, expr: &'a Expr) -> Option<Vec<&'a Expr>> {
    let mut terms: Vec<&Expr> = Vec::new();
    let mut cur = expr;
    loop {
        match cur {
            Expr::Binary { op: BinOp::Add, left, right, .. } => {
                terms.push(right.as_ref());
                cur = left.as_ref();
            }
            Expr::Var(v, _) if v == name => {
                if terms.is_empty() {
                    return None;
                }
                if terms.iter().any(|t| mentions_var(t, name)) {
                    return None;
                }
                terms.reverse();
                return Some(terms);
            }
            _ => return None,
        }
    }
}

fn mentions_var(e: &Expr, name: &str) -> bool {
    match e {
        Expr::Var(v, _) => v == name,
        Expr::Binary { left, right, .. } => mentions_var(left, name) || mentions_var(right, name),
        Expr::Neg(inner, _) => mentions_var(inner, name),
        Expr::Index { target, index, .. } => mentions_var(target, name) || mentions_var(index, name),
        Expr::Call { args, .. } => args.iter().any(|a| mentions_var(a, name)),
        Expr::Array(items, _) => items.iter().any(|a| mentions_var(a, name)),
        _ => false,
    }
}

const PRELUDE: &str = r#"#![allow(unused, non_snake_case, non_fmt_panics)]
use std::rc::Rc;
use std::cell::RefCell;
use std::cmp::Ordering;
use std::convert::TryFrom;

#[derive(Clone)]
pub enum V {
    I(i64),
    Big(Box<i128>),
    S(Rc<Sd>),
    A(Rc<Vec<V>>),
    Nil,
}

fn vi(n: i128) -> V {
    if let Ok(x) = i64::try_from(n) {
        V::I(x)
    } else {
        V::Big(Box::new(n))
    }
}

fn num_i(v: &V) -> Option<i128> {
    match v {
        V::I(n) => Some(*n as i128),
        V::Big(n) => Some(**n),
        _ => None,
    }
}

thread_local! {
    static LITS: RefCell<Vec<V>> = RefCell::new(Vec::new());
    static CHARS: RefCell<Vec<Option<V>>> = RefCell::new(vec![None; 256]);
}

fn lits_push(text: &str) {
    LITS.with(|l| l.borrow_mut().push(V::s_raw(text)));
}

fn v_lit(id: usize) -> V {
    LITS.with(|l| l.borrow()[id].clone())
}

fn char_v(b: u8) -> V {
    CHARS.with(|c| {
        let mut v = c.borrow_mut();
        if v[b as usize].is_none() {
            let ch = (b as char).to_string();
            v[b as usize] = Some(V::s_raw(&ch));
        }
        v[b as usize].clone().unwrap()
    })
}

#[derive(Clone)]
pub struct Sd {
    text: String,
    ascii: bool,
    offs: RefCell<Option<Vec<u32>>>,
}

impl Sd {
    fn new(t: String) -> Self {
        let a = t.is_ascii();
        Sd { text: t, ascii: a, offs: RefCell::new(None) }
    }
    fn clen(&self) -> usize {
        if self.ascii {
            self.text.len()
        } else {
            self.ensure_offs();
            let o = self.offs.borrow();
            o.as_ref().unwrap().len() - 1
        }
    }
    fn ensure_offs(&self) {
        if self.offs.borrow().is_none() {
            let mut v: Vec<u32> = self.text.char_indices().map(|(b, _)| b as u32).collect();
            v.push(self.text.len() as u32);
            *self.offs.borrow_mut() = Some(v);
        }
    }
    fn slice_chars(&self, s: usize, e: usize) -> String {
        if self.ascii {
            let mut out = String::with_capacity(e - s);
            out.push_str(&self.text[s.min(self.text.len())..e.min(self.text.len())]);
            out
        } else {
            self.ensure_offs();
            let o = self.offs.borrow();
            let o = o.as_ref().unwrap();
            if e > o.len() - 1 {
                panic!("slice end {} out of bounds (length {})", e, o.len() - 1);
            }
            self.text[o[s] as usize..o[e] as usize].to_string()
        }
    }
    /// 第 idx 个字符（非 ASCII 用偏移表 O(1)）。
    fn char_at(&self, idx: usize) -> Option<char> {
        if self.ascii {
            return self.text.as_bytes().get(idx).map(|b| *b as char);
        }
        self.ensure_offs();
        let o = self.offs.borrow();
        let o = o.as_ref().unwrap();
        if idx + 1 >= o.len() {
            return None;
        }
        self.text[o[idx] as usize..o[idx + 1] as usize].chars().next()
    }
    fn scan(&self, start: usize, set: &Sd, want_in: bool) -> usize {
        if self.ascii && set.ascii {
            let bytes = self.text.as_bytes();
            let mut mask = [false; 256];
            for b in set.text.bytes() {
                mask[b as usize] = true;
            }
            let mut j = start.min(bytes.len());
            while j < bytes.len() && mask[bytes[j] as usize] == want_in {
                j += 1;
            }
            return j;
        }
        // 通用路径：惰性 char 偏移表
        self.ensure_offs();
        let offs = self.offs.borrow();
        let offs = offs.as_ref().unwrap();
        let total = offs.len() - 1;
        let setc: Vec<char> = set.text.chars().collect();
        let mut j = start.min(total);
        while j < total {
            let ch = self.text[offs[j] as usize..offs[j + 1] as usize].chars().next().unwrap();
            if setc.contains(&ch) == want_in {
                j += 1;
            } else {
                break;
            }
        }
        j
    }

    fn scan_str(&self, start: usize, set: &str, want_in: bool) -> usize {
        if self.ascii && set.is_ascii() {
            let bytes = self.text.as_bytes();
            let mut mask = [false; 256];
            for b in set.bytes() {
                mask[b as usize] = true;
            }
            let mut j = start.min(bytes.len());
            while j < bytes.len() && mask[bytes[j] as usize] == want_in {
                j += 1;
            }
            return j;
        }
        self.ensure_offs();
        let offs = self.offs.borrow();
        let offs = offs.as_ref().unwrap();
        let total = offs.len() - 1;
        let ascii_set = set.is_ascii();
        let mut mask = [false; 256];
        if ascii_set {
            for b in set.bytes() {
                mask[b as usize] = true;
            }
        }
        let setc: Vec<char> = if ascii_set {
            Vec::new()
        } else {
            set.chars().collect()
        };
        let mut j = start.min(total);
        while j < total {
            let ch = self.text[offs[j] as usize..offs[j + 1] as usize]
                .chars()
                .next()
                .unwrap();
            let in_set = if ascii_set {
                let o = ch as u32;
                o < 256 && mask[o as usize]
            } else {
                setc.contains(&ch)
            };
            if in_set == want_in {
                j += 1;
            } else {
                break;
            }
        }
        j
    }
}

impl V {
    fn s(t: impl Into<String>) -> V {
        V::S(Rc::new(Sd::new(t.into())))
    }
    fn s_raw(t: &str) -> V {
        V::S(Rc::new(Sd::new(t.to_string())))
    }
    fn arr(items: Vec<V>) -> V {
        V::A(Rc::new(items))
    }
    fn as_i(&self) -> i128 {
        match self {
            V::I(n) => *n as i128,
            V::Big(n) => **n,
            other => panic!("expected number, got {}", type_of(other)),
        }
    }
}

fn type_of(v: &V) -> &'static str {
    match v {
        V::I(_) | V::Big(_) => "number",
        V::S(_) => "string",
        V::A(_) => "array",
        V::Nil => "nil",
    }
}

fn truthy(v: &V) -> bool {
    match v {
        V::I(n) => *n != 0,
        V::Big(n) => **n != 0,
        V::S(s) => !s.text.is_empty(),
        V::A(a) => !a.is_empty(),
        V::Nil => false,
    }
}

fn disp(v: &V) -> String {
    match v {
        V::I(n) => n.to_string(),
        V::Big(n) => n.to_string(),
        V::S(s) => s.text.clone(),
        V::A(_) => "[array]".to_string(),
        V::Nil => "[nil]".to_string(),
    }
}

fn add_v(a: V, b: V) -> V {
    if let (Some(x), Some(y)) = (num_i(&a), num_i(&b)) {
        return vi(x + y);
    }
    match (a, b) {
        (V::S(mut x), V::S(y)) => {
            if Rc::strong_count(&x) == 1 {
                if let Some(sd) = Rc::get_mut(&mut x) {
                    sd.text.push_str(&y.text);
                    return V::S(x);
                }
            }
            let mut t = String::with_capacity(x.text.len() + y.text.len());
            t.push_str(&x.text);
            t.push_str(&y.text);
            V::s(t)
        }
        (V::A(x), V::A(y)) => {
            let mut v = (*x).clone();
            v.extend(y.iter().cloned());
            V::arr(v)
        }
        (a, b) => panic!("cannot add {} and {}", type_of(&a), type_of(&b)),
    }
}

fn sub_v(a: V, b: V) -> V {
    if let (Some(x), Some(y)) = (num_i(&a), num_i(&b)) {
        return vi(x - y);
    }
    panic!("cannot subtract {} and {}", type_of(&a), type_of(&b));
}

fn mul_v(a: V, b: V) -> V {
    if let (Some(x), Some(y)) = (num_i(&a), num_i(&b)) {
        return vi(x * y);
    }
    panic!("cannot multiply {} and {}", type_of(&a), type_of(&b));
}

fn div_v(a: V, b: V) -> V {
    if let (Some(x), Some(y)) = (num_i(&a), num_i(&b)) {
        return vi(x / y);
    }
    panic!("cannot divide {} by {}", type_of(&a), type_of(&b));
}

fn mod_v(a: V, b: V) -> V {
    if let (Some(x), Some(y)) = (num_i(&a), num_i(&b)) {
        return vi(x % y);
    }
    panic!("cannot modulo {} by {}", type_of(&a), type_of(&b));
}

fn pow_v(a: V, b: V) -> V {
    if let (Some(x), Some(y)) = (num_i(&a), num_i(&b)) {
        return vi(x.pow(y as u32));
    }
    panic!("pow needs integers");
}

fn neg_v(a: V) -> V {
    if let Some(x) = num_i(&a) {
        return vi(-x);
    }
    panic!("cannot negate {}", type_of(&a));
}

fn eq_v(a: &V, b: &V) -> bool {
    if let (Some(x), Some(y)) = (num_i(a), num_i(b)) {
        return x == y;
    }
    match (a, b) {
        (V::S(x), V::S(y)) => x.text == y.text,
        (V::A(x), V::A(y)) => {
            x.len() == y.len() && x.iter().zip(y.iter()).all(|(p, q)| eq_v(p, q))
        }
        _ => false,
    }
}

fn ne_v(a: &V, b: &V) -> bool {
    !eq_v(a, b)
}

fn ord_v(a: &V, b: &V) -> Ordering {
    if let (Some(x), Some(y)) = (num_i(a), num_i(b)) {
        return x.cmp(&y);
    }
    match (a, b) {
        (V::S(x), V::S(y)) => x.text.cmp(&y.text),
        _ => panic!("values are not comparable"),
    }
}

fn lt_v(a: &V, b: &V) -> bool {
    ord_v(a, b) == Ordering::Less
}
fn le_v(a: &V, b: &V) -> bool {
    ord_v(a, b) != Ordering::Greater
}
fn gt_v(a: &V, b: &V) -> bool {
    ord_v(a, b) == Ordering::Greater
}
fn ge_v(a: &V, b: &V) -> bool {
    ord_v(a, b) != Ordering::Less
}

fn index_v(target: V, index: V) -> V {
    let idx_i = num_i(&index);
    match (&target, idx_i) {
        (V::A(a), Some(ii)) => a
            .get(ii as usize)
            .cloned()
            .unwrap_or_else(|| panic!("array index {} out of bounds", ii)),
        (V::S(s), Some(ii)) => {
            let i = ii as usize;
            if s.ascii {
                if i >= s.text.len() {
                    panic!("string index {} out of bounds", i);
                }
                char_v(s.text.as_bytes()[i])
            } else {
                match s.char_at(i) {
                    Some(c) => V::s(c.to_string()),
                    None => panic!("string index {} out of bounds", i),
                }
            }
        }
        _ => panic!("cannot index {}", type_of(&target)),
    }
}

fn append_self(slot: &mut V, elem: V) {
    match slot {
        V::A(a) => Rc::make_mut(a).push(elem),
        other => panic!("append requires an array, got {}", type_of(other)),
    }
}

fn add_self(slot: &mut V, rhs: V) {
    if let (Some(x), Some(y)) = (num_i(slot), num_i(&rhs)) {
        *slot = vi(x + y);
        return;
    }
    match (slot, rhs) {
        (V::S(cur), V::S(y)) => Rc::make_mut(cur).text.push_str(&y.text),
        (slot @ V::A(_), V::A(y)) => {
            if let V::A(a) = slot {
                let owned = Rc::make_mut(a);
                owned.extend(y.iter().cloned());
            }
        }
        (other, _) => panic!("cannot add into {}", type_of(other)),
    }
}

fn bi_len(v: V) -> V {
    match v {
        V::S(s) => vi(s.clen() as i128),
        V::A(a) => vi(a.len() as i128),
        other => panic!("len is not defined for {}", type_of(&other)),
    }
}
fn bi_str(v: V) -> V {
    V::s(disp(&v))
}
fn bi_to_string(v: V) -> V {
    V::s(disp(&v))
}
fn bi_append(a: V, e: V) -> V {
    match a {
        V::A(arr) => {
            let mut v = (*arr).clone();
            v.push(e);
            V::arr(v)
        }
        other => panic!("append requires an array, got {}", type_of(&other)),
    }
}
fn bi_slice(x: V, start: V, end: V) -> V {
    let s = start.as_i() as usize;
    let e = end.as_i() as usize;
    match x {
        V::A(a) => V::arr(a[s..e].to_vec()),
        V::S(t) => {
            if e > t.clen() {
                panic!("slice end {e} out of bounds (length {})", t.clen());
            }
            V::s(t.slice_chars(s, e))
        }
        other => panic!("slice requires an array or string, got {}", type_of(&other)),
    }
}
fn bi_index_of(hay: V, needle: V) -> V {
    match (&hay, &needle) {
        (V::A(a), n) => {
            let idx = a.iter().position(|v| eq_v(v, n)).map(|i| i as i128).unwrap_or(-1);
            vi(idx as i128)
        }
        (V::S(s), V::S(n)) => {
            if n.text.is_empty() {
                return vi(0);
            }
            let idx = s
                .text
                .find(&n.text)
                .map(|b| s.text[..b].chars().count() as i128)
                .unwrap_or(-1);
            vi(idx as i128)
        }
        _ => panic!("index_of requires an array or string"),
    }
}
fn cc_of(c: char) -> i128 {
    let o = c as u32;
    if o == 32 || o == 9 || o == 10 || o == 13 || o == 59 {
        0
    } else if (97..=122).contains(&o) || (65..=90).contains(&o) || o == 95 {
        1
    } else if (48..=57).contains(&o) {
        2
    } else if o == 34 {
        3
    } else if o == 47 {
        4
    } else if o == 35 {
        5
    } else {
        6
    }
}

fn bi_char_class(v: V) -> V {
    match v {
        V::S(s) => {
            let cls = s.text.chars().next().map(cc_of).unwrap_or(0);
            vi(cls as i128)
        }
        other => panic!("char_class requires a string, got {}", type_of(&other)),
    }
}

fn bi_char_class_at(t: V, i: V) -> V {
    let idx = i.as_i() as usize;
    match t {
        V::S(s) => {
            if s.ascii {
                let cls = s.text.as_bytes().get(idx).map(|b| cc_of(*b as char)).unwrap_or(0);
                vi(cls as i128)
            } else {
                let cls = s.char_at(idx).map(cc_of).unwrap_or(0);
                vi(cls as i128)
            }
        }
        other => panic!("char_class_at requires a string, got {}", type_of(&other)),
    }
}

fn ord_index(t: &V, i: &V) -> V {
    let idx = i.as_i() as usize;
    match t {
        V::S(s) => {
            if s.ascii {
                if idx >= s.text.len() {
                    panic!("string index {} out of bounds", idx);
                }
                vi(s.text.as_bytes()[idx] as i128)
            } else {
                match s.char_at(idx) {
                    Some(c) => vi(c as i128),
                    None => panic!("string index {} out of bounds", idx),
                }
            }
        }
        other => panic!("expected string, got {}", type_of(other)),
    }
}

fn bi_ord(v: V) -> V {
    match v {
        V::S(s) => {
            let mut it = s.text.chars();
            let c = it.next().unwrap_or_else(|| panic!("ord requires a one-character string"));
            if it.next().is_some() {
                panic!("ord requires a one-character string");
            }
            vi(c as i128)
        }
        other => panic!("ord requires a string, got {}", type_of(&other)),
    }
}
fn bi_chr(n: V) -> V {
    let c = n.as_i() as u32;
    match char::from_u32(c) {
        Some(ch) => V::s(ch.to_string()),
        None => panic!("chr: {} is not a Unicode scalar value", c),
    }
}
fn bi_scan_span(s: V, start: V, set: V) -> V {
    match (&s, &set) {
        (V::S(t), V::S(c)) => vi(t.scan(start.as_i() as usize, c, true) as i128),
        _ => panic!("scan_span requires strings"),
    }
}
fn bi_scan_until(s: V, start: V, set: V) -> V {
    match (&s, &set) {
        (V::S(t), V::S(c)) => vi(t.scan(start.as_i() as usize, c, false) as i128),
        _ => panic!("scan_until requires strings"),
    }
}
fn bi_next_token(sv: V, start: V) -> V {
    let s = match &sv {
        V::S(t) => t.clone(),
        other => panic!("next_token requires a string, got {}", type_of(other)),
    };
    let n = s.clen();
    let mut i = (start.as_i() as usize).min(n);
    loop {
        if i >= n {
            return V::arr(vec![vi(n as i128), V::s_raw(""), vi(23)]);
        }
        let cl = s.char_at(i).map(cc_of).unwrap_or(0);
        if cl == 0 {
            i = s.scan_str(i, " \t\n\r;", true);
        } else if cl == 5 {
            i = s.scan_str(i, "\n", false);
        } else if cl == 4 {
            if i + 1 < n && s.char_at(i + 1).map(cc_of) == Some(4) {
                i = s.scan_str(i, "\n", false);
            } else {
                return V::arr(vec![vi((i + 1) as i128), V::s_raw("/"), vi(12)]);
            }
        } else {
            break;
        }
    }
    let cl = s.char_at(i).map(cc_of).unwrap_or(6);
    if cl == 1 {
        let j = s.scan_str(
            i,
            "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789_",
            true,
        );
        return V::arr(vec![
            vi(j as i128),
            V::s(s.slice_chars(i, j)),
            vi(0),
        ]);
    }
    if cl == 2 {
        let j = s.scan_str(i, "0123456789", true);
        return V::arr(vec![
            vi(j as i128),
            V::s(s.slice_chars(i, j)),
            vi(1),
        ]);
    }
    if cl == 3 {
        let mut t = String::from("\"");
        let mut j = i + 1;
        while j < n {
            let k = s.scan_str(j, "\"\\", false);
            t.push_str(&s.slice_chars(j, k));
            if k >= n {
                j = k;
                break;
            }
            if s.char_at(k) == Some('\\') && k + 1 < n {
                t.push_str(&s.slice_chars(k, k + 2));
                j = k + 2;
            } else {
                j = k;
                break;
            }
        }
        t.push('"');
        return V::arr(vec![vi((j + 1) as i128), V::s(t), vi(2)]);
    }
    let c1 = s.char_at(i).map(|c| c.to_string()).unwrap_or_default();
    if i + 1 < n {
        let c2 = s.char_at(i + 1).map(|c| c.to_string()).unwrap_or_default();
        let two = format!("{c1}{c2}");
        let two_kind = match two.as_str() {
            "==" => Some(3),
            "!=" => Some(4),
            "<=" => Some(6),
            ">=" => Some(8),
            _ => None,
        };
        if let Some(kd) = two_kind {
            return V::arr(vec![vi((i + 2) as i128), V::s(two), vi(kd)]);
        }
    }
    let kd = match c1.as_str() {
        "<" => 5,
        ">" => 7,
        "+" => 9,
        "-" => 10,
        "*" => 11,
        "/" => 12,
        "%" => 13,
        "(" => 14,
        ")" => 15,
        "[" => 16,
        "]" => 17,
        "{" => 18,
        "}" => 19,
        "," => 20,
        "." => 21,
        "=" => 22,
        _ => 23,
    };
    V::arr(vec![vi((i + 1) as i128), V::s(c1), vi(kd)])
}

fn bi_in_list(arr: V, needle: V) -> V {
    let items = match &arr {
        V::A(a) => a.clone(),
        other => panic!("in_list requires an array, got {}", type_of(other)),
    };
    let found = items.iter().any(|v| eq_v(v, &needle));
    vi(if found { 1 } else { 0 })
}

fn bi_join_str(items: V, sep: V) -> V {
    let arr = match &items {
        V::A(a) => a.clone(),
        other => panic!("join_str requires an array, got {}", type_of(other)),
    };
    let sep = match &sep {
        V::S(t) => t.text.clone(),
        other => panic!("join_str separator must be a string, got {}", type_of(other)),
    };
    let mut out = String::new();
    for (i, v) in arr.iter().enumerate() {
        if i > 0 {
            out.push_str(&sep);
        }
        match v {
            V::S(t) => out.push_str(&t.text),
            other => panic!("join_str expects string elements, got {}", type_of(other)),
        }
    }
    V::s(out)
}

fn tokenize_all_sd(sv: &Sd) -> V {
    let n = sv.clen();
    let mut toks: Vec<V> = Vec::new();
    let mut kinds: Vec<V> = Vec::new();
    let mut ends: Vec<i128> = Vec::new();
    let mut stack: Vec<usize> = Vec::new();
    let mut i = 0usize;
    while i < n {
        loop {
            if i >= n {
                break;
            }
            let cl = sv.char_at(i).map(cc_of).unwrap_or(0);
            if cl == 0 {
                i = sv.scan_str(i, " \t\n\r;", true);
            } else if cl == 5 {
                i = sv.scan_str(i, "\n", false);
            } else if cl == 4 {
                if i + 1 < n && sv.char_at(i + 1).map(cc_of) == Some(4) {
                    i = sv.scan_str(i, "\n", false);
                } else {
                    break;
                }
            } else {
                break;
            }
        }
        if i >= n {
            break;
        }
        let cl = sv.char_at(i).map(cc_of).unwrap_or(6);
        let next: usize;
        let tok: String;
        let kd: i128;
        if cl == 1 {
            let j = sv.scan_str(
                i,
                "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789_",
                true,
            );
            next = j;
            tok = sv.slice_chars(i, j);
            kd = 0;
        } else if cl == 2 {
            let j = sv.scan_str(i, "0123456789", true);
            next = j;
            tok = sv.slice_chars(i, j);
            kd = 1;
        } else if cl == 3 {
            let mut t = String::from("\"");
            let mut j = i + 1;
            while j < n {
                let k = sv.scan_str(j, "\"\\", false);
                t.push_str(&sv.slice_chars(j, k));
                if k >= n {
                    j = k;
                    break;
                }
                if sv.char_at(k) == Some('\\') && k + 1 < n {
                    t.push_str(&sv.slice_chars(k, k + 2));
                    j = k + 2;
                } else {
                    j = k;
                    break;
                }
            }
            t.push('"');
            next = j + 1;
            tok = t;
            kd = 2;
        } else {
            let c1 = sv.char_at(i).map(|c| c.to_string()).unwrap_or_default();
            let mut done = false;
            let mut nx = i + 1;
            let mut tk = c1.clone();
            let mut k = 22i128;
            if i + 1 < n {
                let c2 = sv.char_at(i + 1).map(|c| c.to_string()).unwrap_or_default();
                let two = format!("{c1}{c2}");
                let two_kind = match two.as_str() {
                    "==" => Some(3),
                    "!=" => Some(4),
                    "<=" => Some(6),
                    ">=" => Some(8),
                    _ => None,
                };
                if let Some(kv) = two_kind {
                    nx = i + 2;
                    tk = two;
                    k = kv;
                    done = true;
                }
            }
            if !done {
                k = match c1.as_str() {
                    "<" => 5,
                    ">" => 7,
                    "+" => 9,
                    "-" => 10,
                    "*" => 11,
                    "/" => 12,
                    "%" => 13,
                    "(" => 14,
                    ")" => 15,
                    "[" => 16,
                    "]" => 17,
                    "{" => 18,
                    "}" => 19,
                    "," => 20,
                    "." => 21,
                    "=" => 22,
                    _ => 23,
                };
            }
            next = nx;
            tok = tk;
            kd = k;
        }
        let idx = toks.len();
        if tok == "{" {
            stack.push(idx);
        } else if tok == "}" {
            if let Some(open) = stack.pop() {
                ends[open] = idx as i128;
            }
        }
        ends.push(-1);
        toks.push(V::s(tok));
        kinds.push(vi(kd));
        i = next;
    }
    V::arr(vec![
        V::arr(toks),
        V::arr(kinds),
        V::arr(ends.into_iter().map(|x| vi(x as i128)).collect()),
    ])
}

fn bi_parallel_available() -> V { V::I(0) }

fn bi_split_str(sv: V, sep: V) -> V {
    let text = match &sv {
        V::S(s) => s.text.clone(),
        other => panic!("split_str requires a string, got {}", type_of(other)),
    };
    let sep_s = match &sep {
        V::S(s) => s.text.clone(),
        other => panic!("split_str separator must be a string, got {}", type_of(other)),
    };
    if sep_s.is_empty() {
        return V::arr(vec![V::s_raw(&text)]);
    }
    let parts: Vec<V> = text.split(&sep_s).map(|p| V::s_raw(p)).collect();
    V::arr(parts)
}

fn bi_fn_span_key(toks: V, start: V, end: V, extra: V) -> V {
    let arr = match &toks {
        V::A(a) => a.clone(),
        other => panic!("fn_span_key requires token array, got {}", type_of(other)),
    };
    let st = start.as_i() as usize;
    let en = end.as_i() as usize;
    let extra_s = match &extra {
        V::S(s) => s.text.clone(),
        other => panic!("fn_span_key extra must be a string, got {}", type_of(other)),
    };
    let mut buf = String::new();
    buf.push_str(&extra_s);
    buf.push('\u{1f}');
    let e = en.min(arr.len());
    let s0 = st.min(e);
    for idx in s0..e {
        if let V::S(t) = &arr[idx] {
            buf.push_str(&t.text);
        }
        buf.push('\u{1e}');
    }
    V::s(fnv_hex_str(&buf))
}

fn bi_cache_get_many(keys: V) -> V {
    let arr = match &keys {
        V::A(a) => a.clone(),
        other => panic!("cache_get_many requires an array, got {}", type_of(other)),
    };
    let enabled = std::env::var("LUCK_CACHE").unwrap_or_default() == "1";
    let mut out: Vec<V> = Vec::with_capacity(arr.len());
    for k in arr.iter() {
        if !enabled {
            out.push(V::s_raw(""));
            continue;
        }
        match k {
            V::S(t) => {
                let path = format!("lucky/hull_v3_{}.lasm", fnv_hex_str(&t.text));
                out.push(V::s(cache_read_r(&path)));
            }
            _ => out.push(V::s_raw("")),
        }
    }
    V::arr(out)
}

fn fn_key_for_native(toks: &[V], start: usize, end: usize, sig: &str) -> String {
    let mut buf = String::new();
    buf.push_str(sig);
    buf.push('\u{1f}');
    let e = end.min(toks.len());
    let s0 = start.min(e);
    for idx in s0..e {
        if let V::S(t) = &toks[idx] {
            buf.push_str(&t.text);
        }
        buf.push('\u{1e}');
    }
    format!("fnv1:{}", fnv_hex_str(&buf))
}

fn bi_fn_cache_blocks(toks: V, names: V, params: V, starts: V, ends: V) -> V {
    let toks_a = match &toks { V::A(a) => a.clone(), other => panic!("fn_cache_blocks toks must be array, got {}", type_of(other)) };
    let names_a = match &names { V::A(a) => a.clone(), other => panic!("fn_cache_blocks names must be array, got {}", type_of(other)) };
    let params_a = match &params { V::A(a) => a.clone(), other => panic!("fn_cache_blocks params must be array, got {}", type_of(other)) };
    let starts_a = match &starts { V::A(a) => a.clone(), other => panic!("fn_cache_blocks starts must be array, got {}", type_of(other)) };
    let ends_a = match &ends { V::A(a) => a.clone(), other => panic!("fn_cache_blocks ends must be array, got {}", type_of(other)) };
    let n = names_a.len();
    let enabled = std::env::var("LUCK_CACHE").unwrap_or_default() == "1";
    let mut out: Vec<V> = Vec::with_capacity(n);
    for i in 0..n {
        if !enabled {
            out.push(V::s_raw(""));
            continue;
        }
        let name_s = match &names_a[i] { V::S(t) => t.text.clone(), _ => String::new() };
        let mut sig = String::from("FUNC ");
        sig.push_str(&name_s);
        if let Some(psv) = params_a.get(i) {
            if let V::A(ps) = psv {
                for p in ps.iter() {
                    if let V::S(t) = p {
                        sig.push(' ');
                        sig.push_str(&t.text);
                    }
                }
            }
        }
        let st = match starts_a.get(i) { Some(V::I(x)) => *x as usize, Some(V::Big(x)) => **x as usize, _ => 0 };
        let en = match ends_a.get(i) { Some(V::I(x)) => *x as usize, Some(V::Big(x)) => **x as usize, _ => 0 };
        let key = fn_key_for_native(&toks_a, st, en, &sig);
        let path = format!("lucky/hull_v3_{}.lasm", fnv_hex_str(&key));
        out.push(V::s(cache_read_r(&path)));
    }
    V::arr(out)
}

fn bi_fn_cache_save(toks: V, name: V, params: V, start: V, end: V, block: V) -> V {
    let toks_a = match &toks { V::A(a) => a.clone(), other => panic!("fn_cache_save toks must be array, got {}", type_of(other)) };
    let name_s = match &name { V::S(t) => t.text.clone(), other => panic!("fn_cache_save name must be string, got {}", type_of(other)) };
    let params_a = match &params { V::A(a) => a.clone(), other => panic!("fn_cache_save params must be array, got {}", type_of(other)) };
    let st = start.as_i() as usize;
    let en = end.as_i() as usize;
    let block_s = match &block { V::S(t) => t.text.clone(), other => panic!("fn_cache_save block must be string, got {}", type_of(other)) };
    if std::env::var("LUCK_CACHE").unwrap_or_default() != "1" {
        return V::I(0);
    }
    let mut sig = String::from("FUNC ");
    sig.push_str(&name_s);
    for p in params_a.iter() {
        if let V::S(t) = p {
            sig.push(' ');
            sig.push_str(&t.text);
        }
    }
    let key = fn_key_for_native(&toks_a, st, en, &sig);
    let _ = std::fs::create_dir_all("lucky");
    let path = format!("lucky/hull_v3_{}.lasm", fnv_hex_str(&key));
    let ok = cache_write_r(&path, block_s);
    V::I(if ok { 1 } else { 0 })
}

fn fnv_hex_str(text: &str) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in text.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    let mut h2: u64 = 0x84222325cbf29ce4;
    for b in text.as_bytes().iter().rev() {
        h2 ^= *b as u64;
        h2 = h2.wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}{h2:016x}")
}



fn sip_round_r(v: &mut [u64; 4]) {
    v[0] = v[0].wrapping_add(v[1]); v[1] = v[1].rotate_left(13); v[1] ^= v[0]; v[0] = v[0].rotate_left(32);
    v[2] = v[2].wrapping_add(v[3]); v[3] = v[3].rotate_left(16); v[3] ^= v[2];
    v[0] = v[0].wrapping_add(v[3]); v[3] = v[3].rotate_left(21); v[3] ^= v[0];
    v[2] = v[2].wrapping_add(v[1]); v[1] = v[1].rotate_left(17); v[1] ^= v[2]; v[2] = v[2].rotate_left(32);
}
fn sip24_r(key: &[u8; 16], msg: &[u8]) -> u64 {
    let mut k0b = [0u8; 8]; k0b.copy_from_slice(&key[0..8]);
    let mut k1b = [0u8; 8]; k1b.copy_from_slice(&key[8..16]);
    let k0 = u64::from_le_bytes(k0b);
    let k1 = u64::from_le_bytes(k1b);
    let mut v: [u64; 4] = [
        0x736f6d6570736575u64 ^ k0, 0x646f72616e646f6d ^ k1,
        0x6c7967656e657261 ^ k0, 0x7465646279746573 ^ k1,
    ];
    let mut i = 0usize;
    while i + 8 <= msg.len() {
        let mut mb = [0u8; 8]; mb.copy_from_slice(&msg[i..i + 8]);
        let m = u64::from_le_bytes(mb);
        v[3] ^= m; sip_round_r(&mut v); sip_round_r(&mut v); v[0] ^= m;
        i += 8;
    }
    let mut tail = [0u8; 8];
    tail[..msg.len() - i].copy_from_slice(&msg[i..]);
    let mut b = ((msg.len() as u64) & 0xff) << 56;
    b |= u64::from_le_bytes(tail);
    v[3] ^= b; sip_round_r(&mut v); sip_round_r(&mut v); v[0] ^= b;
    v[2] ^= 0xff; sip_round_r(&mut v); sip_round_r(&mut v); sip_round_r(&mut v); sip_round_r(&mut v);
    v[0] ^ v[1] ^ v[2] ^ v[3]
}
fn cache_ckey_r() -> [u8; 32] {
    static K: std::sync::OnceLock<[u8; 32]> = std::sync::OnceLock::new();
    *K.get_or_init(|| {
        let p = "lucky/.cache_key";
        if let Ok(s) = std::fs::read_to_string(p) {
            let t = s.trim();
            if t.len() == 64 {
                let mut k = [0u8; 32];
                let mut ok = true;
                for i in 0..32 {
                    match u8::from_str_radix(&t[i * 2..i * 2 + 2], 16) { Ok(v) => k[i] = v, Err(_) => { ok = false; break; } }
                }
                if ok { return k; }
            }
        }
        let _ = std::fs::create_dir_all("lucky");
        let _ = std::fs::set_permissions("lucky", std::os::unix::fs::PermissionsExt::from_mode(0o700));
        let mut k = [0u8; 32];
        {
            use std::io::Read;
            if let Ok(mut f) = std::fs::File::open("/dev/urandom") { let _ = f.read_exact(&mut k); }
        }
        if k.iter().all(|x| *x == 0) {
            let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(0);
            let p2 = std::process::id() as u64;
            for i in 0..32 { k[i] = ((t.wrapping_mul(i as u64 + 1) ^ p2.rotate_left((i % 64) as u32)) >> ((i % 8) * 8)) as u8; }
        }
        let hex: String = k.iter().map(|b| format!("{:02x}", b)).collect();
        let tmp = format!("lucky/.cache_key.tmp.{}", std::process::id());
        {
            use std::io::Write;
            use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
            if let Ok(mut f) = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&tmp) {
                let _ = f.write_all(hex.as_bytes());
            }
            let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600));
        }
        let _ = std::fs::rename(&tmp, p);
        let _ = std::fs::set_permissions(p, std::os::unix::fs::PermissionsExt::from_mode(0o600));
        k
    })
}
fn cache_mac_r(body: &str) -> String {
    let k = cache_ckey_r();
    let mut a = [0u8; 16]; a.copy_from_slice(&k[0..16]);
    let mut b = [0u8; 16]; b.copy_from_slice(&k[16..32]);
    format!("{:016x}{:016x}", sip24_r(&a, body.as_bytes()), sip24_r(&b, body.as_bytes()))
}
fn cache_pack_r(body: &str) -> String {
    format!(";LUCK3 {} {}\n{}", body.len(), cache_mac_r(body), body)
}
fn cache_unpack_r(raw: &str) -> String {
    let rest = match raw.strip_prefix(";LUCK3 ") { Some(r) => r, None => return String::new() };
    let nl = match rest.find('\n') { Some(i) => i, None => return String::new() };
    let hdr = &rest[..nl];
    let body = &rest[nl + 1..];
    let mut it = hdr.split_whitespace();
    let len: usize = match it.next().and_then(|x| x.parse().ok()) { Some(v) => v, None => return String::new() };
    let hash = match it.next() { Some(h) => h, None => return String::new() };
    if body.len() != len || cache_mac_r(body) != hash { return String::new(); }
    body.to_string()
}
fn cache_write_r(path: &str, body: &str) -> bool {
    let _ = std::fs::create_dir_all("lucky");
    let packed = cache_pack_r(body);
    let tmp = format!("{path}.tmp.{}", std::process::id());
    {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        match std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&tmp) {
            Ok(mut f) => { if f.write_all(packed.as_bytes()).is_err() { let _ = std::fs::remove_file(&tmp); return false; } }
            Err(_) => { let _ = std::fs::remove_file(&tmp); return false; }
        }
    }
    if std::fs::rename(&tmp, path).is_err() { let _ = std::fs::remove_file(&tmp); return false; }
    true
}
fn cache_read_r(path: &str) -> String {
    std::fs::read_to_string(path).map(|r| cache_unpack_r(&r)).unwrap_or_default()
}
fn bi_token_key_scan(_sv: V) -> V { V::s_raw("") }
fn bi_cache_get(sv: V) -> V {
    let text = match &sv {
        V::S(s) => s.text.clone(),
        other => panic!("cache_get requires a string, got {}", type_of(other)),
    };
    if std::env::var("LUCK_CACHE").unwrap_or_default() != "1" {
        return V::s_raw("");
    }
    let path = format!("lucky/hull_v3_{}.lasm", fnv_hex_str(&text));
    V::s(cache_read_r(&path))
}

fn bi_cache_put(sv: V, body: V) -> V {
    let text = match &sv {
        V::S(s) => s.text.clone(),
        other => panic!("cache_put requires a string key, got {}", type_of(other)),
    };
    let body_text = match &body {
        V::S(s) => s.text.clone(),
        other => panic!("cache_put requires a string body, got {}", type_of(other)),
    };
    if std::env::var("LUCK_CACHE").unwrap_or_default() != "1" {
        return V::I(0);
    }
    let _ = std::fs::create_dir_all("lucky");
    let path = format!("lucky/hull_v3_{}.lasm", fnv_hex_str(&text));
    let ok = cache_write_r(&path, &body_text);
    vi(if ok { 1 } else { 0 })
}

fn bi_hash_str(sv: V) -> V {
    match &sv {
        V::S(s) => {
            let mut h: u64 = 0xcbf29ce484222325;
            for b in s.text.as_bytes() {
                h ^= *b as u64;
                h = h.wrapping_mul(0x100000001b3);
            }
            let mut h2: u64 = 0x84222325cbf29ce4;
            for b in s.text.as_bytes().iter().rev() {
                h2 ^= *b as u64;
                h2 = h2.wrapping_mul(0x100000001b3);
            }
            V::s(format!("{h:016x}{h2:016x}"))
        }
        other => panic!("hash_str requires a string, got {}", type_of(other)),
    }
}

fn bi_tokenize_all(sv: V) -> V {
    match &sv {
        V::S(s) => tokenize_all_sd(s),
        other => panic!("tokenize_all requires a string, got {}", type_of(other)),
    }
}

fn bi_brace_pairs(toks: V) -> V {
    let arr = match &toks {
        V::A(a) => a.clone(),
        other => panic!("brace_pairs requires an array, got {}", type_of(other)),
    };
    let mut ends: Vec<i128> = vec![-1; arr.len()];
    let mut stack: Vec<usize> = Vec::new();
    for (i, t) in arr.iter().enumerate() {
        let text = match t {
            V::S(sd) => sd.text.as_str(),
            other => panic!("brace_pairs expects token strings, got {}", type_of(other)),
        };
        if text == "{" {
            stack.push(i);
        } else if text == "}" {
            if let Some(open) = stack.pop() {
                ends[open] = i as i128;
            }
        }
    }
    V::arr(ends.into_iter().map(|x| vi(x as i128)).collect())
}

fn bi_env(name: V) -> V {
    match name {
        V::S(s) => V::s(std::env::var(&s.text).unwrap_or_default()),
        _ => panic!("env requires a string"),
    }
}
fn bi_file_exists(p: V) -> V {
    match p {
        V::S(s) => vi(if std::path::Path::new(&s.text).exists() { 1 } else { 0 }),
        _ => panic!("file_exists requires a string"),
    }
}
fn bi_read_file(p: V) -> V {
    match p {
        V::S(s) => match std::fs::read_to_string(&s.text) {
            Ok(t) => V::s(t),
            Err(e) => {
                eprintln!("read_file {}: {e}", s.text);
                std::process::exit(1);
            }
        },
        _ => panic!("read_file requires a string"),
    }
}
fn bi_write_file(p: V, text: V) -> V {
    match (p, text) {
        (V::S(p), V::S(t)) => {
            if let Some(parent) = std::path::Path::new(&p.text).parent() {
                if !parent.as_os_str().is_empty() {
                    if let Err(e) = std::fs::create_dir_all(parent) {
                        eprintln!("write_file {}: {e}", p.text);
                        std::process::exit(1);
                    }
                }
            }
            match std::fs::write(&p.text, &t.text) {
                Ok(()) => vi(t.text.len() as i128),
                Err(e) => {
                    eprintln!("write_file {}: {e}", p.text);
                    std::process::exit(1);
                }
            }
        }
        _ => panic!("write_file requires strings"),
    }
}
"#;
