//! 嵌入式 C 目标（实验性，Phase 2）：把控制子集编译成自包含的 C99 源文件。
//!
//! 目标不是代替 VM/ASM 参考语义，而是给「同一个程序能在另一个目标上跑出
//! 相同输出」提供一个可验证的落点：
//!
//! - **数值策略**：定点 Q32.32（i64，低 32 位是小数）。分母只有 2 的幂的
//!   有理数（`1/2`、`1/4`、`1/10` 以外的二进有理数）精确；其他有理数按
//!   最近舍入。整数与 `hw_*` 句柄在定点下是 `i << 32`。
//! - **设备 ABI**：`hw_open`/`hw_write`/`hw_read`/`hw_step`/`hw_close`/
//!   `hw_calibrate`/`hw_inject_fault` 在生成的 C 里按与 `src/hw.rs` 相同的
//!   合同重新实现（同样的安全包线、同样的饱和与故障语义、同样的 fail-closed）。
//! - **不支持**：张量/模块/物理语句、`goal_*` 持久化（需要文件系统；留给宿主机
//!   目标）、绝大多数数学内建——一律显式编译错误，不静默降级。

use crate::ast::*;
use crate::fraction::Fraction;

/// C 后端的契约版本：改动生成器/运行时合同后必须递增，使编译缓存失效。
pub const CGEN_VERSION: &str = "1";

/// 定点字面量：把精确有理数换成 Q32.32 的 i64。
pub fn fixed_literal(v: &Fraction) -> Result<i64, String> {
    if v.is_complex() || !v.is_real() {
        return Err("c backend: complex numbers are not supported on the fixed-point target".to_string());
    }
    let text = v.display_exact();
    let (num, den): (i128, i128) = if let Some((a, b)) = text.split_once('/') {
        (
            a.trim().parse::<i128>().map_err(|_| format!("c backend: cannot parse literal {text}"))?,
            b.trim().parse::<i128>().map_err(|_| format!("c backend: cannot parse literal {text}"))?,
        )
    } else if let Some((int_part, frac_part)) = text.split_once('.') {
        let digits = frac_part.len() as u32;
        let scale = 10i128.pow(digits);
        let int_val = int_part.parse::<i128>().map_err(|_| format!("c backend: cannot parse literal {text}"))?;
        let frac_val = frac_part.parse::<i128>().map_err(|_| format!("c backend: cannot parse literal {text}"))?;
        let neg = int_part.starts_with('-');
        let magnitude = int_val.abs() * scale + frac_val;
        (if neg { -magnitude } else { magnitude }, scale)
    } else {
        (text.parse::<i128>().map_err(|_| format!("c backend: cannot parse literal {text}"))?, 1)
    };
    if den == 0 {
        return Err("c backend: division by zero in literal".to_string());
    }
    // round-half-away-from-zero 到 Q32.32
    let scaled_num = num.checked_shl(32).ok_or("c backend: literal out of fixed-point range")?;
    let mut q = scaled_num / den;
    let r = (scaled_num % den).abs();
    if r * 2 >= den.abs() {
        q += if (scaled_num < 0) != (den < 0) { -1 } else { 1 };
    }
    if q > i64::MAX as i128 || q < i64::MIN as i128 {
        return Err(format!("c backend: literal {text} is out of the Q32.32 fixed-point range"));
    }
    Ok(q as i64)
}

struct Cg {
    functions: Vec<Function>,
    indent: usize,
    temp: usize,
    /// 正在生成顶层语句（变量名走全局 `g_*` 前缀）。
    top: bool,
}

fn mangle(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        if c.is_ascii_alphanumeric() || c == '_' {
            out.push(c);
        } else {
            out.push('_');
        }
    }
    if out.chars().next().map(|c| c.is_ascii_digit()).unwrap_or(true) {
        out.insert(0, '_');
    }
    out
}

fn c_string(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            other if (other as u32) < 0x20 => out.push_str(&format!("\\{:03o}", other as u32)),
            other => out.push(other),
        }
    }
    out.push('"');
    out
}

impl Cg {
    fn pad(&self) -> String {
        "  ".repeat(self.indent)
    }

    fn expr(&mut self, e: &Expr) -> Result<String, String> {
        match e {
            Expr::Number(v, line) => {
                let fixed = fixed_literal(v).map_err(|msg| format!("{msg} at line {line}"))?;
                Ok(format!("vnum({fixed}LL)"))
            }
            Expr::String(s, _) => Ok(format!("vstr({})", c_string(s))),
            Expr::Array(items, _) => {
                let mut parts = Vec::new();
                for it in items {
                    parts.push(self.expr(it)?);
                }
                if parts.is_empty() {
                    Ok("v_arrlist(0, NULL)".to_string())
                } else {
                    Ok(format!(
                        "v_arrlist({}, (const Val[]){{{}}})",
                        parts.len(),
                        parts.join(", ")
                    ))
                }
            }
            Expr::Var(name, _) => Ok(self.var_ref(name)),
            Expr::Index { target, index, line } => {
                let t = self.expr(target)?;
                let i = self.expr(index)?;
                Ok(format!("v_index({t}, {i}, {line})"))
            }
            Expr::Neg(inner, _) => {
                let v = self.expr(inner)?;
                Ok(format!("v_neg({v})"))
            }
            Expr::Binary { op, left, right, line } => {
                let l = self.expr(left)?;
                let r = self.expr(right)?;
                let name = match op {
                    BinOp::Add => "v_add",
                    BinOp::Sub => "v_sub",
                    BinOp::Mul => "v_mul",
                    BinOp::Div => "v_div",
                    BinOp::Mod => "v_mod",
                    BinOp::Pow => "v_pow",
                };
                Ok(format!("{name}({l}, {r}, {line})"))
            }
            Expr::Call { name, args, line } => {
                let mut rendered = Vec::new();
                for a in args {
                    rendered.push(self.expr(a)?);
                }
                if let Some(cname) = builtin_c_name(name) {
                    return Ok(format!("{cname}({})", rendered.join(", ")));
                }
                if self.functions.iter().any(|f| f.name == *name) {
                    return Ok(format!("f_{}({})", mangle(name), rendered.join(", ")));
                }
                Err(format!("c backend: unsupported builtin or unknown function {name:?} at line {line}"))
            }
            other => Err(format!(
                "c backend: unsupported expression at line {}",
                other.line()
            )),
        }
    }

    fn var_ref(&self, name: &str) -> String {
        if self.top {
            format!("g_{}", mangle(name))
        } else {
            format!("l_{}", mangle(name))
        }
    }

    fn bool_expr(&mut self, b: &BoolExpr) -> Result<String, String> {
        match b {
            BoolExpr::Compare { left, op, right, .. } => {
                let l = self.expr(left)?;
                let r = self.expr(right)?;
                let sym = match op {
                    CmpOp::Eq => "== 0",
                    CmpOp::Ne => "!= 0",
                    CmpOp::Lt => "< 0",
                    CmpOp::Le => "<= 0",
                    CmpOp::Gt => "> 0",
                    CmpOp::Ge => ">= 0",
                };
                Ok(format!("(v_cmp({l}, {r}) {sym})"))
            }
            BoolExpr::Truthy { expr, .. } => {
                let e = self.expr(expr)?;
                Ok(format!("v_true({e})"))
            }
            BoolExpr::Not(inner, _) => Ok(format!("(!{})", self.bool_expr(inner)?)),
            BoolExpr::And(a, b, _) => {
                let l = self.bool_expr(a)?;
                let r = self.bool_expr(b)?;
                Ok(format!("({l} && {r})"))
            }
            BoolExpr::Or(a, b, _) => {
                let l = self.bool_expr(a)?;
                let r = self.bool_expr(b)?;
                Ok(format!("({l} || {r})"))
            }
        }
    }

    /// 收集一个函数体里的局部变量（含循环变量），用于在 C 函数开头统一声明。
    fn collect_locals(stmts: &[Stmt], out: &mut Vec<String>) {
        for st in stmts {
            match st {
                Stmt::Let { name, .. } | Stmt::Set { name, .. } => {
                    if !out.contains(name) {
                        out.push(name.clone());
                    }
                }
                Stmt::Repeat { body, .. } | Stmt::While { body, .. } | Stmt::Module { body, .. } => {
                    Self::collect_locals(body, out);
                }
                Stmt::For { var, body, .. } | Stmt::ForEach { var, body, .. } => {
                    if !out.contains(var) {
                        out.push(var.clone());
                    }
                    Self::collect_locals(body, out);
                }
                Stmt::If { then_body, else_body, .. } => {
                    Self::collect_locals(then_body, out);
                    Self::collect_locals(else_body, out);
                }
                _ => {}
            }
        }
    }

    /// 语句生成。`top` 为真时变量引用全局名 `g_*`，否则为局部 `l_*`。
    fn stmt(&mut self, st: &Stmt, top: bool) -> Result<String, String> {
        let pad = self.pad();
        let vref = |name: &str| -> String {
            if top {
                format!("g_{}", mangle(name))
            } else {
                format!("l_{}", mangle(name))
            }
        };
        match st {
            Stmt::Let { name, expr, line } | Stmt::Set { name, expr, line } => {
                let e = self.expr(expr)?;
                Ok(format!("{pad}{} = {e}; /* line {line} */\n", vref(name)))
            }
            Stmt::SetField { line, .. } => {
                Err(format!("c backend: `set field` is not supported on the C target (line {line})"))
            }
            Stmt::Print { expr, .. } => {
                let e = self.expr(expr)?;
                let label = format!("{} = ", render_expr(expr));
                Ok(format!("{pad}v_print({}, {e});\n", c_string(&label)))
            }
            Stmt::Assert { cond, line } => {
                let c = self.bool_expr(cond)?;
                Ok(format!(
                    "{pad}if (!({c})) lv_die(\"assertion failed at line {line}\");\n"
                ))
            }
            Stmt::Repeat { count, body, .. } => {
                let mut out = format!("{pad}for (long long _rep_{i} = 0; _rep_{i} < {count}; _rep_{i}++) {{\n", i = self.temp);
                self.temp += 1;
                self.indent += 1;
                for child in body {
                    out.push_str(&self.stmt(child, top)?);
                }
                self.indent -= 1;
                out.push_str(&format!("{pad}}}\n"));
                Ok(out)
            }
            Stmt::For { var, start, end, inclusive, body, .. } => {
                let s = self.expr(start)?;
                let e = self.expr(end)?;
                let cmp = if *inclusive { "<=" } else { "<" };
                let v = vref(var);
                let mut out = format!("{pad}for ({v} = {s}; v_cmp({v}, {e}) {cmp} 0; {v} = v_add({v}, vnum(4294967296LL), 0)) {{\n");
                self.indent += 1;
                for child in body {
                    out.push_str(&self.stmt(child, top)?);
                }
                self.indent -= 1;
                out.push_str(&format!("{pad}}}\n"));
                Ok(out)
            }
            Stmt::ForEach { var, iterable, body, .. } => {
                let it = self.expr(iterable)?;
                let v = vref(var);
                let label = format!("_it_{}", self.temp);
                self.temp += 1;
                let idx = format!("_ix_{}", self.temp);
                let mut out = format!(
                    "{pad}{{ Val _coll = {it}; Arr *_a = v_arr(_coll); {v} = vnum(0); for (size_t {idx} = 0; {idx} < _a->len; {idx}++) {{ {v} = _a->items[{idx}];\n"
                );
                let _ = &label;
                self.indent += 1;
                for child in body {
                    out.push_str(&self.stmt(child, top)?);
                }
                self.indent -= 1;
                out.push_str(&format!("{pad}}} }}\n"));
                Ok(out)
            }
            Stmt::While { cond, body, .. } => {
                let c = self.bool_expr(cond)?;
                let mut out = format!("{pad}while ({c}) {{\n");
                self.indent += 1;
                for child in body {
                    out.push_str(&self.stmt(child, top)?);
                }
                self.indent -= 1;
                out.push_str(&format!("{pad}}}\n"));
                Ok(out)
            }
            Stmt::If { cond, then_body, else_body, .. } => {
                let c = self.bool_expr(cond)?;
                let mut out = format!("{pad}if ({c}) {{\n");
                self.indent += 1;
                for child in then_body {
                    out.push_str(&self.stmt(child, top)?);
                }
                self.indent -= 1;
                if else_body.is_empty() {
                    out.push_str(&format!("{pad}}}\n"));
                } else {
                    out.push_str(&format!("{pad}}} else {{\n"));
                    self.indent += 1;
                    for child in else_body {
                        out.push_str(&self.stmt(child, top)?);
                    }
                    self.indent -= 1;
                    out.push_str(&format!("{pad}}}\n"));
                }
                Ok(out)
            }
            Stmt::Break { .. } => Ok(format!("{pad}break;\n")),
            Stmt::Continue { .. } => Ok(format!("{pad}continue;\n")),
            Stmt::Return { expr, line } => {
                if top {
                    return Err(format!("c backend: `return` at top level (line {line})"));
                }
                let e = self.expr(expr)?;
                Ok(format!("{pad}return {e};\n"))
            }
            Stmt::Module { name, line, .. } => {
                Err(format!("c backend: module {name:?} was not flattened before codegen (line {line})"))
            }
            Stmt::Export { line, .. } => {
                Err(format!("c backend: `pub` statement is not supported on the C target (line {line})"))
            }
            Stmt::FnDef(_) => Ok(String::new()),
            Stmt::Import { line, .. } | Stmt::Use { line, .. } => {
                Err(format!("c backend: imports must be resolved before codegen (line {line})"))
            }
            other => Err(format!(
                "c backend: unsupported statement at line {}",
                other.line()
            )),
        }
    }

    fn function(&mut self, f: &Function) -> Result<String, String> {
        self.top = false;
        let mut out = String::new();
        let params: Vec<String> = f
            .params
            .iter()
            .map(|p| format!("Val l_{}", mangle(p)))
            .collect();
        out.push_str(&format!(
            "static Val f_{}({}) {{\n",
            mangle(&f.name),
            if params.is_empty() { "void".to_string() } else { params.join(", ") }
        ));
        let mut locals = Vec::new();
        Self::collect_locals(&f.body, &mut locals);
        for l in &locals {
            if f.params.contains(l) {
                continue;
            }
            out.push_str(&format!("  Val l_{} = vnum(0);\n", mangle(l)));
        }
        self.indent = 1;
        for st in &f.body {
            out.push_str(&self.stmt(st, false)?);
        }
        let ret = match &f.body.last() {
            Some(Stmt::Return { .. }) => String::new(),
            _ => "  return vnum(0);\n".to_string(),
        };
        out.push_str(&ret);
        out.push_str("}\n");
        Ok(out)
    }
}

fn builtin_c_name(name: &str) -> Option<&'static str> {
    Some(match name {
        "hw_open" => "c_hw_open",
        "hw_write" => "c_hw_write",
        "hw_read" => "c_hw_read",
        "hw_step" => "c_hw_step",
        "hw_close" => "c_hw_close",
        "hw_calibrate" => "c_hw_calibrate",
        "hw_inject_fault" => "c_hw_inject_fault",
        "len" => "v_len",
        "str" => "v_str_of",
        "append" => "v_append",
        "concat" => "v_concat",
        "abs" => "v_abs",
        "min" => "v_min",
        "max" => "v_max",
        _ => return None,
    })
}

/// 把展开后的程序（模块已展平、import 已解析）编译成自包含 C99 源文件。
pub fn emit_c(program: &[Stmt]) -> Result<String, String> {
    let functions: Vec<Function> = program
        .iter()
        .filter_map(|st| match st {
            Stmt::FnDef(f) => Some(f.clone()),
            _ => None,
        })
        .collect();
    let mut cg = Cg { functions: functions.clone(), indent: 1, temp: 0, top: true };

    // 顶层变量（含顶层循环变量）变成文件作用域静态变量
    let mut globals = Vec::new();
    Cg::collect_locals(program, &mut globals);

    let mut body = String::new();
    for st in program {
        match st {
            Stmt::FnDef(_) => {}
            Stmt::Let { name, expr, line } => {
                let e = cg.expr(expr)?;
                body.push_str(&format!("  g_{} = {e}; /* line {line} */\n", mangle(name)));
            }
            Stmt::Set { name, expr, line } => {
                let e = cg.expr(expr)?;
                body.push_str(&format!("  g_{} = {e}; /* line {line} */\n", mangle(name)));
            }
            other => body.push_str(&cg.stmt(other, true)?),
        }
    }

    cg.top = true;
    let mut fns = String::new();
    for f in &functions {
        fns.push_str(&cg.function(f)?);
        fns.push('\n');
    }

    let mut out = String::new();
    out.push_str("/* Generated by `luck compile --target c` (embedded fixed-point target).\n");
    out.push_str("   Numbers are Q32.32 fixed point; the hw_* simulator contract matches src/hw.rs. */\n");
    out.push_str(RUNTIME);
    out.push('\n');
    for g in &globals {
        out.push_str(&format!("static Val g_{};\n", mangle(g)));
    }
    out.push('\n');
    out.push_str(&fns);
    out.push_str("int main(void) {\n");
    for g in &globals {
        out.push_str(&format!("  g_{} = vnum(0);\n", mangle(g)));
    }
    out.push_str(&body);
    out.push_str("  return 0;\n}\n");
    Ok(out)
}

const RUNTIME: &str = r#"#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <stdint.h>

typedef struct Arr Arr;
typedef struct { int t; long long n; const char *s; Arr *a; } Val;
struct Arr { size_t len; Val *items; };

/* t: 0 = number (Q32.32 fixed point), 1 = string, 2 = array */

static void lv_die(const char *msg) {
  fprintf(stderr, "error: %s\n", msg);
  exit(1);
}

static Val vnum(long long n) { Val v; v.t = 0; v.n = n; v.s = NULL; v.a = NULL; return v; }
static Val vstr(const char *s) { Val v; v.t = 1; v.n = 0; v.s = s; v.a = NULL; return v; }
static Val varr(Arr *a) { Val v; v.t = 2; v.n = 0; v.s = NULL; v.a = a; return v; }

static Val v_arrlist(size_t k, const Val *items) {
  Arr *a = (Arr *)malloc(sizeof(Arr));
  if (!a) lv_die("out of memory");
  a->len = k;
  a->items = (Val *)malloc(sizeof(Val) * (k ? k : 1));
  if (!a->items) lv_die("out of memory");
  for (size_t i = 0; i < k; i++) a->items[i] = items[i];
  return varr(a);
}

static Arr *v_arr(Val v) {
  if (v.t != 2) lv_die("expected an array");
  return v.a;
}

static const char *v_str_val(Val v) {
  if (v.t != 1) lv_die("expected a string");
  return v.s ? v.s : "";
}

static long long v_int_val(Val v, const char *what) {
  if (v.t != 0) lv_die(what);
  if ((v.n & 0xffffffffLL) != 0) lv_die(what);
  return v.n >> 32;
}

static int v_true(Val v) {
  if (v.t == 0) return v.n != 0;
  if (v.t == 1) return v.s && v.s[0];
  return v.a && v.a->len > 0;
}

static long long fx_mul(long long a, long long b) {
#if defined(__SIZEOF_INT128__)
  return (long long)(((__int128)a * (__int128)b) >> 32);
#else
  return (long long)(((long double)a * (long double)b) / 4294967296.0L);
#endif
}

static Val v_add(Val a, Val b, int line) {
  if (a.t == 0 && b.t == 0) return vnum(a.n + b.n);
  if (a.t == 1 && b.t == 1) {
    size_t la = strlen(a.s), lb = strlen(b.s);
    char *buf = (char *)malloc(la + lb + 1);
    if (!buf) lv_die("out of memory");
    memcpy(buf, a.s, la);
    memcpy(buf + la, b.s, lb + 1);
    return vstr(buf);
  }
  fprintf(stderr, "error: `+` type mismatch at line %d\n", line);
  exit(1);
}

static Val v_sub(Val a, Val b, int line) {
  if (a.t != 0 || b.t != 0) { fprintf(stderr, "error: `-` requires numbers at line %d\n", line); exit(1); }
  return vnum(a.n - b.n);
}

static Val v_mul(Val a, Val b, int line) {
  if (a.t != 0 || b.t != 0) { fprintf(stderr, "error: `*` requires numbers at line %d\n", line); exit(1); }
  return vnum(fx_mul(a.n, b.n));
}

static Val v_div(Val a, Val b, int line) {
  if (a.t != 0 || b.t != 0) { fprintf(stderr, "error: `/` requires numbers at line %d\n", line); exit(1); }
  if (b.n == 0) { fprintf(stderr, "error: division by zero at line %d\n", line); exit(1); }
  long long q;
#if defined(__SIZEOF_INT128__)
  q = (long long)((((__int128)a.n) << 32) / (__int128)b.n);
#else
  q = (long long)(((long double)a.n * 4294967296.0L) / (long double)b.n);
#endif
  return vnum(q);
}

static Val v_mod(Val a, Val b, int line) {
  if (a.t != 0 || b.t != 0) { fprintf(stderr, "error: `%%` requires numbers at line %d\n", line); exit(1); }
  if (b.n == 0) { fprintf(stderr, "error: division by zero at line %d\n", line); exit(1); }
  return vnum(a.n % b.n);
}

static Val v_neg(Val a) {
  if (a.t != 0) lv_die("unary `-` requires a number");
  return vnum(-a.n);
}

static Val v_pow(Val a, Val b, int line) {
  if (a.t != 0 || b.t != 0) { fprintf(stderr, "error: `**` requires numbers at line %d\n", line); exit(1); }
  long long e = v_int_val(b, "`**` requires an integer exponent");
  if (e < 0) { fprintf(stderr, "error: negative exponent at line %d\n", line); exit(1); }
  Val result = vnum(4294967296LL);
  Val base = a;
  while (e > 0) {
    if (e & 1) result = vnum(fx_mul(result.n, base.n));
    base = vnum(fx_mul(base.n, base.n));
    e >>= 1;
  }
  return result;
}

static int v_cmp(Val a, Val b) {
  if (a.t == 0 && b.t == 0) return a.n < b.n ? -1 : (a.n > b.n ? 1 : 0);
  if (a.t == 1 && b.t == 1) return strcmp(a.s, b.s);
  lv_die("cannot compare values of different types");
  return 0;
}

static Val v_index(Val target, Val index, int line) {
  if (target.t != 2) { fprintf(stderr, "error: index target is not an array at line %d\n", line); exit(1); }
  long long i = v_int_val(index, "array index must be an integer");
  Arr *a = target.a;
  if (i < 0 || (unsigned long long)i >= a->len) {
    fprintf(stderr, "error: index out of range at line %d\n", line);
    exit(1);
  }
  return a->items[i];
}

static Val v_len(Val v) {
  if (v.t == 1) return vnum((long long)strlen(v.s) << 32);
  if (v.t == 2) return vnum((long long)v.a->len << 32);
  lv_die("len() requires a string or array");
  return vnum(0);
}

static Val v_append(Val a, Val item) {
  if (a.t != 2) lv_die("append() requires an array");
  Arr *src = a.a;
  Val out = v_arrlist(src->len + 1, src->items);
  out.a->items[src->len] = item;
  return out;
}

static Val v_concat(Val a, Val b) { return v_add(a, b, 0); }

static Val v_abs(Val a) {
  if (a.t != 0) lv_die("abs() requires a number");
  long long n = a.n < 0 ? -a.n : a.n;
  return vnum(n);
}

static Val v_min(Val a, Val b) { return v_cmp(a, b) <= 0 ? a : b; }
static Val v_max(Val a, Val b) { return v_cmp(a, b) >= 0 ? a : b; }

static Val v_str_of(Val v) {
  char *buf = (char *)malloc(64);
  if (!buf) lv_die("out of memory");
  if (v.t == 0) {
    long long n = v.n;
    int neg = n < 0;
    unsigned long long a = neg ? (unsigned long long)(-n) : (unsigned long long)n;
    unsigned long long ip = a >> 32;
    unsigned long long fp = a & 0xffffffffULL;
    if (fp == 0) {
      snprintf(buf, 64, "%s%llu", neg ? "-" : "", ip);
    } else {
      char frac[33];
      frac[32] = 0;
      for (int i = 0; i < 32; i++) {
        fp *= 10;
        frac[i] = (char)('0' + (fp >> 32));
        fp &= 0xffffffffULL;
      }
      int len = 32;
      while (len > 0 && frac[len - 1] == '0') len--;
      frac[len] = 0;
      snprintf(buf, 64, "%s%llu.%s", neg ? "-" : "", ip, frac);
    }
    return vstr(buf);
  }
  if (v.t == 1) return v;
  lv_die("str() supports numbers and strings only");
  return vstr("");
}

static void v_print_num(long long n) {
  if (n == 0) { printf("0"); return; }
  int neg = n < 0;
  unsigned long long a = neg ? (unsigned long long)(-n) : (unsigned long long)n;
  unsigned long long ip = a >> 32;
  unsigned long long fp = a & 0xffffffffULL;
  if (neg) printf("-");
  printf("%llu", ip);
  if (fp) {
    char frac[33];
    frac[32] = 0;
    for (int i = 0; i < 32; i++) {
      fp *= 10;
      frac[i] = (char)('0' + (fp >> 32));
      fp &= 0xffffffffULL;
    }
    int len = 32;
    while (len > 0 && frac[len - 1] == '0') len--;
    frac[len] = 0;
    printf(".%s", frac);
  }
}

static void v_print_val(Val v) {
  if (v.t == 0) { v_print_num(v.n); return; }
  if (v.t == 1) { printf("%s", v.s ? v.s : ""); return; }
  printf("[");
  for (size_t i = 0; i < v.a->len; i++) {
    if (i > 0) printf(", ");
    v_print_val(v.a->items[i]);
  }
  printf("]");
}

static void v_print(const char *label, Val v) {
  printf("%s", label);
  v_print_val(v);
  printf("\n");
}

/* ── 设备 ABI：与 src/hw.rs 相同的确定性模拟器合同 ─────────────────── */

typedef struct {
  int used;
  long long field, setpoint;
  int saturated;
  const char *fault;
  long long gain, offset;
} HwDev;

static HwDev hw_devs[64];
static long long hw_next = 0;

static const long long ONE = 4294967296LL;

static long long hw_handle(Val v, const char *what) {
  if (v.t != 0) { fprintf(stderr, "error: %s requires a number, got non-number\n", what); exit(1); }
  if ((v.n & 0xffffffffLL) != 0) { fprintf(stderr, "error: %s requires an integer device handle\n", what); exit(1); }
  long long h = v.n >> 32;
  if (h <= 0) { fprintf(stderr, "error: %s requires a positive device handle, got %lld\n", what, h); exit(1); }
  return h;
}

static HwDev *hw_lookup(long long h) {
  if (h <= 0 || h > 64 || !hw_devs[h - 1].used) {
    fprintf(stderr, "error: hardware: unknown device handle %lld\n", h);
    exit(1);
  }
  return &hw_devs[h - 1];
}

static Val c_hw_open(Val profile) {
  const char *p = v_str_val(profile);
  if (strcmp(p, "gravity-field-sim") != 0) {
    fprintf(stderr, "error: hardware: unknown device profile \"%s\"; this build only provides \"gravity-field-sim\"\n", p);
    exit(1);
  }
  for (long long id = 1; id <= 64; id++) {
    if (!hw_devs[id - 1].used) {
      HwDev *d = &hw_devs[id - 1];
      d->used = 1;
      d->field = 0;
      d->setpoint = 0;
      d->saturated = 0;
      d->fault = NULL;
      d->gain = ONE;
      d->offset = 0;
      hw_next = id;
      return vnum(id << 32);
    }
  }
  lv_die("hardware: too many open devices");
  return vnum(0);
}

static Val c_hw_close(Val handle) {
  long long h = hw_handle(handle, "hw_close");
  HwDev *d = hw_lookup(h);
  d->used = 0;
  return vnum(ONE);
}

static Val c_hw_write(Val handle, Val channel, Val value) {
  long long h = hw_handle(handle, "hw_write");
  const char *ch = v_str_val(channel);
  if (strcmp(ch, "setpoint") != 0) {
    fprintf(stderr, "error: hardware: device channel \"%s\" is read-only or unknown; writable channel is \"setpoint\"\n", ch);
    exit(1);
  }
  if (value.t != 0) { fprintf(stderr, "error: hardware: setpoint must be a real number\n"); exit(1); }
  long long a = value.n < 0 ? -value.n : value.n;
  if (a > ONE) {
    fprintf(stderr, "error: hardware safety: setpoint is outside the allowed envelope [-1, 1]\n");
    exit(1);
  }
  HwDev *d = hw_lookup(h);
  d->setpoint = value.n;
  return vnum(ONE);
}

static long long hw_calibrated(const HwDev *d) { return fx_mul(d->field, d->gain) + d->offset; }

static Val c_hw_read(Val handle, Val channel) {
  long long h = hw_handle(handle, "hw_read");
  const char *ch = v_str_val(channel);
  HwDev *d = hw_lookup(h);
  if (d->fault) {
    if (strcmp(ch, "fault") == 0) return vnum(ONE);
    if (strcmp(ch, "fault_code") == 0) return vstr(d->fault);
    fprintf(stderr, "error: hardware fault: %s\n", d->fault);
    exit(1);
  }
  if (strcmp(ch, "field") == 0) return vnum(hw_calibrated(d));
  if (strcmp(ch, "raw_field") == 0) return vnum(d->field);
  if (strcmp(ch, "setpoint") == 0) return vnum(d->setpoint);
  if (strcmp(ch, "saturated") == 0) return vnum(d->saturated ? ONE : 0);
  if (strcmp(ch, "gain") == 0) return vnum(d->gain);
  if (strcmp(ch, "offset") == 0) return vnum(d->offset);
  if (strcmp(ch, "fault") == 0) return vnum(0);
  if (strcmp(ch, "fault_code") == 0) return vstr("none");
  fprintf(stderr, "error: hardware: unknown read channel \"%s\"; expected field, raw_field, setpoint, saturated, gain, offset, fault, or fault_code\n", ch);
  exit(1);
  return vnum(0);
}

static Val c_hw_step(Val handle, Val dt) {
  long long h = hw_handle(handle, "hw_step");
  if (dt.t != 0) { fprintf(stderr, "error: hardware: dt must be a real number\n"); exit(1); }
  if (dt.n <= 0 || dt.n > ONE) {
    fprintf(stderr, "error: hardware safety: dt must be in (0, 1]\n");
    exit(1);
  }
  HwDev *d = hw_lookup(h);
  if (d->fault) {
    fprintf(stderr, "error: hardware fault: %s\n", d->fault);
    exit(1);
  }
  long long delta = d->setpoint - d->field;
  long long next = d->field + fx_mul(delta, dt.n);
  long long abs_next = next < 0 ? -next : next;
  if (abs_next > ONE) {
    d->field = next < 0 ? -ONE : ONE;
    d->saturated = 1;
  } else {
    d->field = next;
  }
  return vnum(hw_calibrated(d));
}

static Val c_hw_calibrate(Val handle, Val gain, Val offset) {
  long long h = hw_handle(handle, "hw_calibrate");
  if (gain.t != 0 || gain.n == 0) {
    fprintf(stderr, "error: hardware calibration: gain must be a nonzero real number\n");
    exit(1);
  }
  if (offset.t != 0) {
    fprintf(stderr, "error: hardware calibration: offset must be a real number\n");
    exit(1);
  }
  HwDev *d = hw_lookup(h);
  d->gain = gain.n;
  d->offset = offset.n;
  return vnum(ONE);
}

static Val c_hw_inject_fault(Val handle, Val kind) {
  long long h = hw_handle(handle, "hw_inject_fault");
  const char *k = v_str_val(kind);
  if (strcmp(k, "none") != 0 && strcmp(k, "timeout") != 0 && strcmp(k, "disconnect") != 0 &&
      strcmp(k, "bad_checksum") != 0 && strcmp(k, "saturation") != 0) {
    fprintf(stderr, "error: hardware: unknown fault \"%s\"; expected none, timeout, disconnect, bad_checksum, or saturation\n", k);
    exit(1);
  }
  HwDev *d = hw_lookup(h);
  if (strcmp(k, "saturation") == 0) {
    d->fault = NULL;
    d->saturated = 1;
  } else if (strcmp(k, "none") == 0) {
    d->fault = NULL;
  } else {
    d->fault = k;
  }
  return vnum(ONE);
}
"#;
