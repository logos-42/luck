//! 渐进式可选类型分析与标注校验。
//!
//! 设计目标是“可证明则静态检查，不能证明则保留动态精确路径”：
//! - 解析 `let x: T = ...`、`fn f(x: T) -> T` 产生的标注；
//! - 对数值层、张量形状与相位单位做保守推断；
//! - 只有推断出的类型确定且与标注冲突时报错，`Unknown` 一律交给运行时
//!   `__type_check`/`__type_ok` 回退检查，不强行改写动态语义。

use std::collections::BTreeMap;

use crate::ast::*;
use crate::fraction::Number;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ty {
    Unknown,
    Number,
    Exact,
    Float,
    Complex,
    Bool,
    String,
    Array(Box<Ty>),
    Struct(String),
    Tensor(Option<Vec<usize>>),
    Phase(Option<String>),
    Section,
}

impl Ty {
    pub fn describe(&self) -> String {
        match self {
            Ty::Unknown => "unknown".to_string(),
            Ty::Number => "number".to_string(),
            Ty::Exact => "rational".to_string(),
            Ty::Float => "float".to_string(),
            Ty::Complex => "complex".to_string(),
            Ty::Bool => "bool".to_string(),
            Ty::String => "string".to_string(),
            Ty::Array(t) => format!("array[{}]", t.describe()),
            Ty::Struct(n) => format!("struct<{n}>"),
            Ty::Tensor(Some(shape)) => {
                let parts: Vec<String> = shape.iter().map(|d| d.to_string()).collect();
                format!("tensor[{}]", parts.join(","))
            }
            Ty::Tensor(None) => "tensor".to_string(),
            Ty::Phase(Some(unit)) => format!("phase<{unit}>"),
            Ty::Phase(None) => "phase".to_string(),
            Ty::Section => "section".to_string(),
        }
    }

    fn is_number(&self) -> bool {
        matches!(self, Ty::Number | Ty::Exact | Ty::Float | Ty::Complex | Ty::Bool)
    }
}

/// 解析类型标注文本（与解析器生成的规范形式保持一致）。
pub fn parse_type_spec(spec: &str) -> Result<Ty, String> {
    let spec = spec.trim();
    if let Some(rest) = spec.strip_prefix("tensor[") {
        let inner = rest
            .strip_suffix(']')
            .ok_or_else(|| format!("invalid tensor type {spec:?}"))?;
        let mut shape = Vec::new();
        if !inner.trim().is_empty() {
            for part in inner.split(',') {
                let d = part
                    .trim()
                    .parse::<usize>()
                    .map_err(|_| format!("invalid tensor dimension in {spec:?}"))?;
                shape.push(d);
            }
        }
        return Ok(Ty::Tensor(Some(shape)));
    }
    if spec == "phase" {
        return Ok(Ty::Phase(None));
    }
    if let Some(rest) = spec.strip_prefix("phase<") {
        let unit = rest
            .strip_suffix('>')
            .ok_or_else(|| format!("invalid phase type {spec:?}"))?;
        if unit != "turns" && unit != "rad" && unit != "radians" {
            return Err(format!("unknown phase unit {unit:?}"));
        }
        return Ok(Ty::Phase(Some(unit.to_string())));
    }
    Ok(match spec {
        "any" | "value" | "dynamic" => Ty::Unknown,
        "number" | "scalar" | "num" => Ty::Number,
        "rational" | "rat" | "exact" => Ty::Exact,
        "float" | "f64" => Ty::Float,
        "complex" | "c64" => Ty::Complex,
        "bool" | "boolean" => Ty::Bool,
        "string" | "str" => Ty::String,
        "array" | "list" => Ty::Array(Box::new(Ty::Unknown)),
        "struct" => Ty::Struct("<any>".to_string()),
        "tensor" => Ty::Tensor(None),
        "section" => Ty::Section,
        other => return Err(format!("unknown type annotation {other:?}")),
    })
}

/// 保守兼容性判断：`Unknown` 总是回退动态，已知类型则按标注精度匹配。
pub fn compatible(actual: &Ty, expected: &Ty) -> bool {
    if matches!(actual, Ty::Unknown) || matches!(expected, Ty::Unknown) {
        return true;
    }
    if matches!(expected, Ty::Number) {
        return actual.is_number();
    }
    if matches!(expected, Ty::Bool) {
        // 布尔在运行时用 0/1 判定；静态无法区分具体值的精确数保守放行。
        return matches!(actual, Ty::Bool | Ty::Number | Ty::Exact);
    }
    match (actual, expected) {
        (Ty::Number, Ty::Exact | Ty::Float | Ty::Complex) => true,
        (Ty::Exact | Ty::Float | Ty::Complex | Ty::Bool, Ty::Exact) => {
            matches!(actual, Ty::Exact | Ty::Bool)
        }
        (Ty::Array(a), Ty::Array(b)) => compatible(a, b),
        (Ty::Struct(a), Ty::Struct(b)) => b == "<any>" || a == b,
        (Ty::Tensor(Some(a)), Ty::Tensor(Some(b))) => a == b,
        (Ty::Tensor(_), Ty::Tensor(None)) => true,
        (Ty::Phase(_), Ty::Phase(_)) => true,
        _ => actual == expected,
    }
}

#[derive(Clone, Debug)]
pub struct AnnotationCheck {
    pub name: String,
    pub spec: String,
    pub inferred: String,
    pub ok: bool,
    pub dynamic: bool,
    pub message: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct TypeReport {
    pub annotations: Vec<AnnotationCheck>,
    pub bindings: BTreeMap<String, String>,
    pub functions: BTreeMap<String, String>,
    pub errors: Vec<String>,
    pub dynamic_fallbacks: usize,
}

impl TypeReport {
    pub fn ok(&self) -> bool {
        self.errors.is_empty()
    }
}

struct Infer<'a> {
    report: &'a mut TypeReport,
    functions: &'a mut BTreeMap<String, Ty>,
}

fn unify(a: Ty, b: Ty) -> Ty {
    if a == b {
        a
    } else if matches!(a, Ty::Unknown) {
        b
    } else if matches!(b, Ty::Unknown) {
        a
    } else if a.is_number() && b.is_number() {
        if matches!(a, Ty::Number) {
            b
        } else if matches!(b, Ty::Number) {
            a
        } else if matches!(a, Ty::Complex) || matches!(b, Ty::Complex) {
            Ty::Complex
        } else if matches!(a, Ty::Float) || matches!(b, Ty::Float) {
            Ty::Float
        } else {
            Ty::Exact
        }
    } else {
        Ty::Unknown
    }
}

impl<'a> Infer<'a> {
    fn check_annotation(&mut self, name: &str, expected: &Ty, actual: &Ty, spec: &str) {
        let ok = compatible(actual, expected);
        let dynamic = matches!(actual, Ty::Unknown);
        let message = if ok {
            None
        } else {
            Some(format!(
                "type annotation {name}: expected {spec}, inferred {}",
                actual.describe()
            ))
        };
        if dynamic {
            self.report.dynamic_fallbacks += 1;
        }
        if !ok {
            if let Some(msg) = &message {
                self.report.errors.push(msg.clone());
            }
        }
        self.report.annotations.push(AnnotationCheck {
            name: name.to_string(),
            spec: spec.to_string(),
            inferred: actual.describe(),
            ok,
            dynamic,
            message,
        });
    }

    fn infer_expr(&mut self, expr: &Expr, env: &BTreeMap<String, Ty>, name: &str) -> Ty {
        match expr {
            Expr::Number(v, _) => match v {
                Number::Rat(_) => Ty::Exact,
                Number::Float(_) => Ty::Float,
                Number::Complex { .. } => Ty::Complex,
            },
            Expr::String(_, _) => Ty::String,
            Expr::Array(items, _) => {
                let mut t = Ty::Unknown;
                for item in items {
                    let it = self.infer_expr(item, env, "");
                    t = unify(t, it);
                }
                Ty::Array(Box::new(t))
            }
            Expr::Struct { name: sname, fields, .. } => {
                for (_, v) in fields {
                    self.infer_expr(v, env, "");
                }
                Ty::Struct(sname.clone())
            }
            Expr::Var(v, _) => env.get(v).cloned().unwrap_or(Ty::Unknown),
            Expr::Kappa(_) | Expr::Mu(_, _) | Expr::MassFactor(_, _) | Expr::Rci(_, _)
            | Expr::Energy { .. } | Expr::Progress { .. } | Expr::Cost(_) | Expr::Steps(_) => {
                Ty::Exact
            }
            Expr::Field(_, _) => Ty::Array(Box::new(Ty::Exact)),
            Expr::Index { target, index, .. } => {
                let t = self.infer_expr(target, env, "");
                self.infer_expr(index, env, "");
                match t {
                    Ty::Array(inner) => *inner,
                    _ => Ty::Unknown,
                }
            }
            Expr::FieldAccess { target, .. } => {
                self.infer_expr(target, env, "");
                Ty::Unknown
            }
            Expr::Neg(inner, _) => self.infer_expr(inner, env, ""),
            Expr::Binary { left, right, .. } => {
                let a = self.infer_expr(left, env, "");
                let b = self.infer_expr(right, env, "");
                match (a, b) {
                    (a, b) if a.is_number() && b.is_number() => unify(a, b),
                    (Ty::String, _) | (_, Ty::String) => Ty::String,
                    _ => Ty::Unknown,
                }
            }
            Expr::Call { name: cname, args, line } => {
                if cname == "__type_check" && args.len() == 2 {
                    let actual = self.infer_expr(&args[0], env, "");
                    if let Expr::String(spec, _) = &args[1] {
                        match parse_type_spec(spec) {
                            Ok(expected) => {
                                self.check_annotation(name, &expected, &actual, spec);
                                return if matches!(actual, Ty::Unknown) { expected } else { actual };
                            }
                            Err(e) => {
                                self.report.errors.push(format!("line {line}: {e}"));
                                return Ty::Unknown;
                            }
                        }
                    }
                }
                let arg_tys: Vec<Ty> = args.iter().map(|a| self.infer_expr(a, env, "")).collect();
                match cname.as_str() {
                    "some" | "none" => Ty::Struct("Option".to_string()),
                    "ok" | "err" => Ty::Struct("Result".to_string()),
                    "phase_along" => Ty::Phase(Some("turns".to_string())),
                    "phase_projection" | "phase_rotate" => Ty::Phase(Some("turns".to_string())),
                    "combine_phases" => Ty::Phase(Some("turns".to_string())),
                    "combine_sections" | "section" => Ty::Section,
                    "tensor" => {
                        let shape = match args.first() {
                            Some(Expr::Array(items, _)) => {
                                let mut dims = Vec::new();
                                let mut all_known = true;
                                for it in items {
                                    match it {
                                        Expr::Number(n, _) => match n.to_nonneg_integer(usize::MAX) {
                                            Ok(d) => dims.push(d),
                                            Err(_) => { all_known = false; break; }
                                        },
                                        _ => { all_known = false; break; }
                                    }
                                }
                                if all_known { Some(dims) } else { None }
                            }
                            _ => None,
                        };
                        Ty::Tensor(shape)
                    }
                    "typeof" => Ty::String,
                    "len" | "ord" | "hash_str" => Ty::Exact,
                    "is_number" | "is_string" | "is_array" | "is_struct" | "is_tensor"
                    | "is_phase" | "is_section" | "is_finite" | "is_nan" | "all_finite"
                    | "has_field" => Ty::Bool,
                    "str" | "to_string" | "type" | "struct_name" => Ty::String,
                    "read_file" | "env" => Ty::String,
                    "write_file" | "token_key_scan" | "token_cache_key" => Ty::Unknown,
                    "append" | "concat" | "slice" => arg_tys.first().cloned().map(|t| match t {
                        Ty::Array(_) => t,
                        _ => Ty::Unknown,
                    }).unwrap_or(Ty::Unknown),
                    "floor" | "ceil" | "round" | "sign" => Ty::Exact,
                    "sqrt" | "sin" | "cos" | "tan" | "asin" | "acos" | "atan" | "sinh"
                    | "cosh" | "tanh" | "atanh" | "exp" | "ln" | "gamma" | "atan2"
                    | "complex" | "polar" | "cis_turns" => Ty::Float,
                    "abs" | "min" | "max" | "pow" => {
                        let mut t = Ty::Unknown;
                        for a in arg_tys {
                            t = unify(t, a);
                        }
                        t
                    }
                    other => self.functions.get(other).cloned().unwrap_or(Ty::Unknown),
                }
            }
        }
    }
}

/// 从解析器为参数标注生成的初始断言恢复参数静态类型。
fn annotated_params(body: &[Stmt]) -> BTreeMap<String, Ty> {
    let mut out = BTreeMap::new();
    for st in body {
        if let Stmt::Assert {
            cond: BoolExpr::Compare {
                left: Expr::Call { name, args, .. },
                op: CmpOp::Eq,
                ..
            },
            ..
        } = st
        {
            if name == "__type_ok" && args.len() == 2 {
                if let (Expr::Var(p, _), Expr::String(spec, _)) = (&args[0], &args[1]) {
                    if let Ok(ty) = parse_type_spec(spec) {
                        out.insert(p.clone(), ty);
                    }
                }
            }
        }
    }
    out
}

fn walk_stmts(
    stmts: &[Stmt],
    infer: &mut Infer<'_>,
    env: &mut BTreeMap<String, Ty>,
) {
    for st in stmts {
        match st {
            Stmt::Let { name, expr, .. } => {
                let t = infer.infer_expr(expr, env, name);
                if !matches!(t, Ty::Unknown) {
                    infer.report.bindings.insert(name.clone(), t.describe());
                }
                env.insert(name.clone(), t);
            }
            Stmt::PhaseDecl { name, expr, direction, .. } => {
                let t = infer.infer_expr(expr, env, name);
                if let Some(d) = direction {
                    infer.infer_expr(d, env, "");
                }
                let ty = if matches!(t, Ty::Unknown) { Ty::Phase(None) } else { t };
                infer.report.bindings.insert(name.clone(), ty.describe());
                env.insert(name.clone(), ty);
            }
            Stmt::Set { name, expr, .. } => {
                let t = infer.infer_expr(expr, env, name);
                let merged = unify(env.get(name).cloned().unwrap_or(Ty::Unknown), t);
                env.insert(name.clone(), merged);
            }
            Stmt::SetField { expr, .. } => {
                infer.infer_expr(expr, env, "");
            }
            Stmt::Print { expr, .. } => {
                infer.infer_expr(expr, env, "");
            }
            Stmt::Return { expr, .. } => {
                infer.infer_expr(expr, env, "return");
            }
            Stmt::Assert { cond, .. } => check_assert(cond, infer, env),
            Stmt::Repeat { body, .. } | Stmt::While { body, .. } => {
                let mut inner = env.clone();
                walk_stmts(body, infer, &mut inner);
            }
            Stmt::For { var, start, end, body, .. } => {
                infer.infer_expr(start, env, "");
                infer.infer_expr(end, env, "");
                let mut inner = env.clone();
                inner.insert(var.clone(), Ty::Exact);
                walk_stmts(body, infer, &mut inner);
            }
            Stmt::ForEach { var, iterable, body, .. } => {
                let t = infer.infer_expr(iterable, env, "");
                let elem = match t {
                    Ty::Array(inner) => *inner,
                    _ => Ty::Unknown,
                };
                let mut inner = env.clone();
                inner.insert(var.clone(), elem);
                walk_stmts(body, infer, &mut inner);
            }
            Stmt::If { cond, then_body, else_body, .. } => {
                check_assert(cond, infer, env);
                let mut a = env.clone();
                walk_stmts(then_body, infer, &mut a);
                let mut b = env.clone();
                walk_stmts(else_body, infer, &mut b);
            }
            Stmt::FnDef(f) => {
                let mut fenv = env.clone();
                let param_types = annotated_params(&f.body);
                for p in &f.params {
                    fenv.insert(p.clone(), param_types.get(p).cloned().unwrap_or(Ty::Unknown));
                }
                walk_stmts(&f.body, infer, &mut fenv);
            }
            Stmt::Module { body, .. } => {
                let mut inner = env.clone();
                walk_stmts(body, infer, &mut inner);
            }
            Stmt::Export { inner, .. } => {
                walk_stmts(std::slice::from_ref(inner.as_ref()), infer, env);
            }
            _ => {}
        }
    }
}

fn check_assert(cond: &BoolExpr, infer: &mut Infer<'_>, env: &BTreeMap<String, Ty>) {
    // 识别解析器为函数参数标注生成的 `__type_ok(p, "T") == 1`。
    if let BoolExpr::Compare { left, op: CmpOp::Eq, right, .. } = cond {
        if let Expr::Call { name, args, .. } = left {
            if name == "__type_ok" && args.len() == 2 {
                if let (Expr::Var(p, _), Expr::String(spec, _)) = (&args[0], &args[1]) {
                    if let Ok(expected) = parse_type_spec(spec) {
                        let actual = env.get(p).cloned().unwrap_or(Ty::Unknown);
                        infer.check_annotation(&format!("param:{p}"), &expected, &actual, spec);
                    }
                }
                return;
            }
        }
        let _ = right;
    }
    match cond {
        BoolExpr::Compare { left, right, .. } => {
            infer.infer_expr(left, env, "");
            infer.infer_expr(right, env, "");
        }
        BoolExpr::Truthy { expr, .. } => {
            infer.infer_expr(expr, env, "");
        }
        BoolExpr::Not(i, _) => check_assert(i, infer, env),
        BoolExpr::And(a, b, _) | BoolExpr::Or(a, b, _) => {
            check_assert(a, infer, env);
            check_assert(b, infer, env);
        }
    }
}

/// 对整个程序（含模块展开）做渐进类型推断与标注校验。
pub fn infer_program(program: &[Stmt]) -> TypeReport {
    let expanded = match crate::modules::expand_modules(program) {
        Ok(e) => e,
        Err(_) => program.to_vec(),
    };
    infer_expanded(&expanded)
}

/// 对已经展开模块的程序做渐进类型推断。
pub fn infer_expanded(expanded: &[Stmt]) -> TypeReport {
    let mut functions: BTreeMap<String, Ty> = BTreeMap::new();
    // 预扫描函数返回类型：首遍允许前向调用返回 Unknown，第二遍收敛。
    for _ in 0..2 {
        let mut scratch = TypeReport::default();
        for st in expanded {
            if let Stmt::FnDef(f) = st {
                let mut infer = Infer { report: &mut scratch, functions: &mut functions };
                let mut fenv: BTreeMap<String, Ty> = BTreeMap::new();
                let param_types = annotated_params(&f.body);
                for p in &f.params {
                    fenv.insert(p.clone(), param_types.get(p).cloned().unwrap_or(Ty::Unknown));
                }
                let mut ret = Ty::Unknown;
                collect_return_types(&f.body, &mut infer, &mut fenv, &mut ret);
                functions.entry(f.name.clone()).and_modify(|old| *old = unify(old.clone(), ret.clone())).or_insert(ret);
            }
        }
    }
    let mut report = TypeReport::default();
    {
        let mut infer = Infer { report: &mut report, functions: &mut functions };
        let mut env: BTreeMap<String, Ty> = BTreeMap::new();
        walk_stmts(expanded, &mut infer, &mut env);
    }
    // 去重保持顺序。
    let mut seen = std::collections::BTreeSet::new();
    report.annotations.retain(|a| {
        seen.insert((
            a.name.clone(),
            a.spec.clone(),
            a.inferred.clone(),
            a.ok,
        ))
    });
    report.errors.sort();
    report.errors.dedup();
    for (name, ty) in &functions {
        report.functions.insert(name.clone(), ty.describe());
    }
    report
}

fn collect_return_types(
    stmts: &[Stmt],
    infer: &mut Infer<'_>,
    env: &mut BTreeMap<String, Ty>,
    ret: &mut Ty,
) {
    for st in stmts {
        match st {
            Stmt::Return { expr, .. } => {
                let t = infer.infer_expr(expr, env, "return");
                *ret = unify(ret.clone(), t);
            }
            Stmt::Let { name, expr, .. } => {
                let t = infer.infer_expr(expr, env, name);
                env.insert(name.clone(), t);
            }
            Stmt::If { cond, then_body, else_body, .. } => {
                check_assert(cond, infer, env);
                let mut a = env.clone();
                collect_return_types(then_body, infer, &mut a, ret);
                let mut b = env.clone();
                collect_return_types(else_body, infer, &mut b, ret);
            }
            Stmt::Repeat { body, .. } | Stmt::While { body, .. } => {
                let mut a = env.clone();
                collect_return_types(body, infer, &mut a, ret);
            }
            Stmt::For { start, end, body, .. } => {
                infer.infer_expr(start, env, "");
                infer.infer_expr(end, env, "");
                let mut a = env.clone();
                collect_return_types(body, infer, &mut a, ret);
            }
            Stmt::ForEach { iterable, body, .. } => {
                infer.infer_expr(iterable, env, "");
                let mut a = env.clone();
                collect_return_types(body, infer, &mut a, ret);
            }
            Stmt::Set { expr, .. } | Stmt::SetField { expr, .. } | Stmt::Print { expr, .. } => {
                infer.infer_expr(expr, env, "");
            }
            Stmt::Assert { cond, .. } => check_assert(cond, infer, env),
            _ => {}
        }
    }
}
