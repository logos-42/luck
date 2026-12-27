use std::collections::{BTreeMap, BTreeSet};

use crate::ast::*;
use crate::fraction::Fraction;
use crate::LangError;

#[derive(Clone, Debug, Default)]
pub struct Analysis {
    pub fields: BTreeMap<String, Vec<Fraction>>,
    pub regions: BTreeMap<String, Vec<usize>>,
    pub snapshots: BTreeMap<String, String>,
    pub mus: BTreeMap<String, Fraction>,
    pub params: BTreeMap<String, Fraction>,
    pub functions: BTreeMap<String, Vec<String>>,
    pub flatten_ops: Vec<(String, Option<String>)>,
    pub update_ops: Vec<(String, String, String, Option<String>)>,
    pub relations: Vec<(String, String, String)>,
    pub warnings: Vec<String>,
    pub infos: Vec<String>,
    pub errors: Vec<String>,
}

impl Analysis {
    pub fn laminar(&self) -> bool {
        self.relations
            .iter()
            .all(|(_, _, rel)| matches!(rel.as_str(), "disjoint" | "subset" | "superset" | "equal"))
    }

    pub fn field_len(&self) -> Option<usize> {
        self.fields.values().next().map(|v| v.len())
    }
}

pub fn relation(a: &[usize], b: &[usize]) -> String {
    let sa: BTreeSet<usize> = a.iter().copied().collect();
    let sb: BTreeSet<usize> = b.iter().copied().collect();
    if sa == sb {
        "equal".to_string()
    } else if sa.is_disjoint(&sb) {
        "disjoint".to_string()
    } else if sa.is_subset(&sb) {
        "subset".to_string()
    } else if sb.is_subset(&sa) {
        "superset".to_string()
    } else {
        "partial-overlap".to_string()
    }
}

fn dedup_keep_order(items: Vec<String>) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for item in items {
        if seen.insert(item.clone()) {
            out.push(item);
        }
    }
    out
}

pub fn analyze(program: &[Stmt]) -> Analysis {
    match crate::modules::expand_modules(program) {
        Ok(expanded) => analyze_flat(&expanded),
        Err(err) => {
            let mut a = Analysis::default();
            a.errors.push(err.to_string());
            a
        }
    }
}

pub(crate) fn analyze_flat(program: &[Stmt]) -> Analysis {
    let mut a = Analysis::default();
    // 渐进类型标注：静态可证明类型错误直接报错，未知类型保留运行时检查。
    let types = crate::typing::infer_expanded(program);
    a.errors.extend(types.errors);

    // 第一遍：顶层声明与函数。
    let mut top_let_names: BTreeSet<String> = BTreeSet::new();
    collect_top_lets(program, &mut top_let_names);

    for st in program {
        match st {
            Stmt::FnDef(f) => {
                if a.functions.contains_key(&f.name) {
                    a.errors.push(format!("line {}: duplicate function {:?}", f.line, f.name));
                } else {
                    let mut seen_params = BTreeSet::new();
                    for p in &f.params {
                        if !seen_params.insert(p.clone()) {
                            a.errors.push(format!("line {}: duplicate parameter {:?} in function {:?}", f.line, p, f.name));
                        }
                        if reserved_constant(p) {
                            a.errors.push(format!(
                                "line {}: parameter {:?} is a built-in constant and cannot be used as a name",
                                f.line, p
                            ));
                        }
                    }
                    a.functions.insert(f.name.clone(), f.params.clone());
                }
            }
            Stmt::FieldDecl { name, values, line } => {
                if a.fields.contains_key(name) {
                    a.errors.push(format!("line {line}: duplicate field {name:?}"));
                } else if values.is_empty() {
                    a.errors.push(format!("line {line}: field {name:?} must be non-empty"));
                } else {
                    if let Some(n0) = a.field_len() {
                        if values.len() != n0 {
                            a.errors.push(format!(
                                "line {line}: field {name:?} has length {}, expected {n0} (all fields share one cell grid)",
                                values.len()
                            ));
                        }
                    }
                    a.fields.insert(name.clone(), values.clone());
                }
            }
            Stmt::RegionDecl { name, indices, line } => {
                if a.regions.contains_key(name) {
                    a.errors.push(format!("line {line}: duplicate region {name:?}"));
                } else {
                    a.regions.insert(name.clone(), indices.clone());
                }
            }
            Stmt::SnapshotDecl { name, source, line } => {
                if a.snapshots.contains_key(name) {
                    a.errors.push(format!("line {line}: duplicate snapshot {name:?}"));
                } else if !a.fields.contains_key(source) {
                    a.errors.push(format!("line {line}: snapshot source field {source:?} is unknown"));
                } else {
                    a.snapshots.insert(name.clone(), source.clone());
                }
            }
            Stmt::MuDecl { name, value, line } => {
                if a.mus.contains_key(name) {
                    a.errors.push(format!("line {line}: duplicate mu state {name:?}"));
                } else {
                    a.mus.insert(name.clone(), value.clone());
                    if value < &Fraction::zero() || value > &Fraction::one() {
                        a.warnings.push(format!(
                            "line {line}: mu {name:?} initial value {} is outside the usual [0, 1] window",
                            value.display_exact()
                        ));
                    }
                }
            }
            Stmt::ParamDecl { name, value, line } => {
                if name != "kappa" {
                    a.errors.push(format!("line {line}: unknown parameter {name:?} (only 'kappa' is defined)"));
                } else if value <= &Fraction::zero() {
                    a.errors.push(format!("line {line}: kappa must be > 0"));
                } else {
                    a.params.insert(name.clone(), value.clone());
                }
            }
            _ => {}
        }
    }

    // 字段均已确定，现在校验区域。
    if let Some(n) = a.field_len() {
        for (name, indices) in &a.regions {
            if indices.is_empty() {
                a.errors.push(format!("region {name:?} is empty"));
            }
            let bad: Vec<usize> = indices.iter().copied().filter(|i| *i >= n).collect();
            if !bad.is_empty() {
                a.errors.push(format!(
                    "region {name:?} has indices outside 0..{}: {:?}",
                    n - 1,
                    bad
                ));
            }
        }
    }

    let global_scope: BTreeSet<String> = BTreeSet::new();
    let mut scopes: Vec<BTreeSet<String>> = vec![global_scope.clone()];
    let mut in_function = false;
    let mut fn_return_seen = false;
    let mut loop_depth = 0usize;

    for st in program {
        match st {
            Stmt::FnDef(f) => {
                let mut fn_scopes: Vec<BTreeSet<String>> = Vec::new();
                let mut base = BTreeSet::new();
                for p in &f.params {
                    base.insert(p.clone());
                }
                fn_scopes.push(base);
                let saved_in_function = in_function;
                let saved_scopes = std::mem::replace(&mut scopes, fn_scopes);
                let saved_loop_depth = loop_depth;
                in_function = true;
                fn_return_seen = false;
                loop_depth = 0;
                for child in &f.body {
                    walk_stmt(child, &mut a, &mut scopes, &mut in_function, &mut fn_return_seen, &mut loop_depth, &mut top_let_names, true);
                }
                scopes = saved_scopes;
                in_function = saved_in_function;
                loop_depth = saved_loop_depth;
                if !fn_return_seen {
                    // 不算硬错误：编译器会补上隐式 0 返回。
                }
            }
            _ => {
                walk_stmt(st, &mut a, &mut scopes, &mut in_function, &mut fn_return_seen, &mut loop_depth, &mut top_let_names, false);
            }
        }
    }

    // flatten 实际使用的区域之间的区域关系。
    let mut used: Vec<String> = Vec::new();
    for (region, _) in &a.flatten_ops {
        if a.regions.contains_key(region) && !used.contains(region) {
            used.push(region.clone());
        }
    }
    used.sort();
    for i in 0..used.len() {
        for j in (i + 1)..used.len() {
            let ra = &used[i];
            let rb = &used[j];
            let rel = relation(&a.regions[ra], &a.regions[rb]);
            a.relations.push((ra.clone(), rb.clone(), rel.clone()));
            if rel == "partial-overlap" {
                a.warnings.push(format!(
                    "GCA6c: regions {ra} and {rb} partially overlap; flatten {ra} and flatten {rb} do NOT commute — execution order changes the field"
                ));
            } else if rel == "subset" || rel == "superset" {
                let (small, big) = if rel == "subset" { (ra, rb) } else { (rb, ra) };
                a.infos.push(format!(
                    "GCA6b: {small} ⊆ {big}; the two controls commute and flatten {big} absorbs flatten {small} in the final field (for adjacent controls the total cost is also preserved by variance decomposition)"
                ));
            }
        }
    }
    if used.len() >= 2 && a.laminar() {
        a.infos.push(
            "GCA6a/b: flatten region family is laminar (pairwise disjoint or nested); all flatten operators commute as field maps".to_string(),
        );
    }

    // 反馈顺序检查（TD17）：update μ 在本区域读取 Q。
    for (up_mu, up_region, _, _) in &a.update_ops {
        if !a.regions.contains_key(up_region) {
            continue;
        }
        for (fl_region, _) in &a.flatten_ops {
            if !a.regions.contains_key(fl_region) {
                continue;
            }
            let inter = a.regions[up_region].iter().any(|i| a.regions[fl_region].contains(i));
            if inter {
                a.warnings.push(format!(
                    "TD17: update {up_mu} reads field on {up_region} while flatten {fl_region} changes it (regions intersect) — moving the update across the flatten changes η and μ"
                ));
            }
        }
    }
    a.warnings = dedup_keep_order(a.warnings);
    a
}

fn collect_top_lets(stmts: &[Stmt], out: &mut BTreeSet<String>) {
    // 只有根词法作用域中的声明是全局的。控制流块内的 let
    // 属于块作用域，由 walk_stmt 检查。
    for st in stmts {
        match st {
            Stmt::Let { name, .. } | Stmt::PhaseDecl { name, .. } => {
                out.insert(name.clone());
            }
            _ => {}
        }
    }
}

fn var_defined(scopes: &[BTreeSet<String>], name: &str) -> bool {
    scopes.iter().any(|s| s.contains(name))
}

/// 内建数值常量名（解析器里 `pi`/`tau`/`e` 永远解析为常量）不能用作变量名，
/// 否则 `let pi = 0; set pi = pi + 1` 会被静默当成 π。直接报静态错误。
fn reserved_constant(name: &str) -> bool {
    matches!(name, "pi" | "tau" | "e")
}

fn declare_var(a: &mut Analysis, scopes: &mut [BTreeSet<String>], name: String, line: usize, allow_duplicate_shadow: bool) {
    if reserved_constant(&name) {
        a.errors.push(format!(
            "line {line}: {name:?} is a built-in constant and cannot be declared as a variable"
        ));
        return;
    }
    let current = scopes.last_mut().unwrap();
    if current.contains(&name) && !allow_duplicate_shadow {
        a.errors.push(format!("line {line}: variable {name:?} already declared in this scope"));
        return;
    }
    current.insert(name);
}

fn check_region(a: &mut Analysis, region: &str, line: usize) {
    match a.regions.get(region) {
        None => a.errors.push(format!("line {line}: unknown region {region:?}")),
        Some(indices) => {
            if indices.is_empty() {
                a.errors.push(format!("line {line}: region {region:?} is empty"));
            }
            if let Some(n) = a.field_len() {
                let bad: Vec<usize> = indices.iter().copied().filter(|i| *i >= n).collect();
                if !bad.is_empty() {
                    a.errors.push(format!(
                        "line {line}: region {region:?} has indices outside 0..{}: {:?}",
                        n - 1,
                        bad
                    ));
                }
            }
        }
    }
}

fn check_field(a: &mut Analysis, name: Option<&str>, line: usize, default_field: &str) {
    let fname = name.unwrap_or(default_field);
    if !a.fields.contains_key(fname) {
        a.errors.push(format!("line {line}: unknown field {fname:?}"));
    }
}

fn walk_stmt(
    st: &Stmt,
    a: &mut Analysis,
    scopes: &mut Vec<BTreeSet<String>>,
    in_function: &mut bool,
    fn_return_seen: &mut bool,
    loop_depth: &mut usize,
    top_let_names: &mut BTreeSet<String>,
    in_fn_body: bool,
) {
    let default_field = "flow";
    match st {
        Stmt::FieldDecl { line, .. }
        | Stmt::RegionDecl { line, .. }
        | Stmt::SnapshotDecl { line, .. }
        | Stmt::MuDecl { line, .. }
        | Stmt::ParamDecl { line, .. } => {
            if scopes.len() > 1 || *in_function {
                a.errors.push(format!("line {line}: declarations are only allowed at top level"));
            }
        }
        Stmt::FnDef(f) => {
            a.errors.push(format!("line {}: function {:?} cannot be nested", f.line, f.name));
        }
        Stmt::Module { name, line, .. } => {
            a.errors.push(format!("line {line}: module {name:?} must be flattened before analysis"));
        }
        Stmt::Import { path, line } => {
            a.errors.push(format!("line {line}: unresolved import {path:?}"));
        }
        Stmt::Use { line, .. } => {
            a.errors.push(format!("line {line}: use declaration must be resolved before analysis"));
        }
        Stmt::Export { line, .. } => {
            a.errors.push(format!("line {line}: pub declaration must be resolved before analysis"));
        }
        Stmt::Flatten { region, field_name, line } => {
            check_field(a, field_name.as_deref(), *line, default_field);
            check_region(a, region, *line);
            a.flatten_ops.push((region.clone(), field_name.clone()));
        }
        Stmt::UpdateMu { mu, region, snapshot, field_name, line } => {
            if !a.mus.contains_key(mu) {
                a.errors.push(format!("line {line}: unknown mu state {mu:?}"));
            }
            if !a.snapshots.contains_key(snapshot) {
                a.errors.push(format!("line {line}: unknown snapshot {snapshot:?}"));
            }
            check_field(a, field_name.as_deref(), *line, default_field);
            check_region(a, region, *line);
            a.update_ops.push((mu.clone(), region.clone(), snapshot.clone(), field_name.clone()));
        }
        Stmt::Let { name, expr, line } => {
            check_expr(a, expr, scopes, top_let_names, false);
            declare_var(a, scopes, name.clone(), *line, false);
        }
        Stmt::PhaseDecl { name, expr, direction, line } => {
            check_expr(a, expr, scopes, top_let_names, false);
            if let Some(dir) = direction {
                check_expr(a, dir, scopes, top_let_names, false);
            }
            declare_var(a, scopes, name.clone(), *line, false);
        }
        Stmt::ShiftPhase { name, delta, line } => {
            check_expr(a, delta, scopes, top_let_names, false);
            if !var_defined(scopes, name) && !top_let_names.contains(name) {
                a.errors.push(format!("line {line}: phase shift targets undeclared variable {name:?}"));
            }
        }
        Stmt::Set { name, expr, line } => {
            check_expr(a, expr, scopes, top_let_names, false);
            if !var_defined(scopes, name) && !top_let_names.contains(name) {
                a.errors.push(format!("line {line}: assignment to undeclared variable {name:?}"));
            }
        }
        Stmt::SetField { name, expr, line } => {
            if !a.fields.contains_key(name) {
                a.errors.push(format!("line {line}: unknown field {name:?}"));
            }
            check_expr(a, expr, scopes, top_let_names, false);
        }
        Stmt::Print { expr, .. } => {
            check_expr(a, expr, scopes, top_let_names, true);
        }
        Stmt::Assert { cond, .. } => {
            check_bool(a, cond, scopes, top_let_names);
        }
        Stmt::AssertField { name, line, .. } => {
            if !a.fields.contains_key(name) {
                a.errors.push(format!("line {line}: unknown field {name:?}"));
            }
        }
        Stmt::Repeat { count, body, line } => {
            if *count == 0 {
                a.errors.push(format!("line {line}: repeat count must be >= 1"));
            }
            if *count > 1000 {
                a.errors.push(format!("line {line}: repeat count {count} exceeds limit 1000"));
            }
            *loop_depth += 1;
            scopes.push(BTreeSet::new());
            for child in body {
                walk_stmt(child, a, scopes, in_function, fn_return_seen, loop_depth, top_let_names, in_fn_body);
            }
            scopes.pop();
            *loop_depth -= 1;
        }
        Stmt::For { var, start, end, body, line, .. } => {
            check_expr(a, start, scopes, top_let_names, false);
            check_expr(a, end, scopes, top_let_names, false);
            scopes.push(BTreeSet::new());
            declare_var(a, scopes, var.clone(), *line, false);
            *loop_depth += 1;
            for child in body {
                walk_stmt(child, a, scopes, in_function, fn_return_seen, loop_depth, top_let_names, in_fn_body);
            }
            *loop_depth -= 1;
            scopes.pop();
        }
        Stmt::ForEach { var, iterable, body, line } => {
            check_expr(a, iterable, scopes, top_let_names, false);
            scopes.push(BTreeSet::new());
            declare_var(a, scopes, var.clone(), *line, false);
            *loop_depth += 1;
            for child in body {
                walk_stmt(child, a, scopes, in_function, fn_return_seen, loop_depth, top_let_names, in_fn_body);
            }
            *loop_depth -= 1;
            scopes.pop();
        }
        Stmt::If { cond, then_body, else_body, .. } => {
            check_bool(a, cond, scopes, top_let_names);
            scopes.push(BTreeSet::new());
            for child in then_body {
                walk_stmt(child, a, scopes, in_function, fn_return_seen, loop_depth, top_let_names, in_fn_body);
            }
            scopes.pop();
            scopes.push(BTreeSet::new());
            for child in else_body {
                walk_stmt(child, a, scopes, in_function, fn_return_seen, loop_depth, top_let_names, in_fn_body);
            }
            scopes.pop();
        }
        Stmt::While { cond, body, .. } => {
            check_bool(a, cond, scopes, top_let_names);
            *loop_depth += 1;
            scopes.push(BTreeSet::new());
            for child in body {
                walk_stmt(child, a, scopes, in_function, fn_return_seen, loop_depth, top_let_names, in_fn_body);
            }
            scopes.pop();
            *loop_depth -= 1;
        }
        Stmt::Break { line } => {
            if *loop_depth == 0 {
                a.errors.push(format!("line {line}: break is only allowed inside a loop"));
            }
        }
        Stmt::Continue { line } => {
            if *loop_depth == 0 {
                a.errors.push(format!("line {line}: continue is only allowed inside a loop"));
            }
        }
        Stmt::Return { expr, line } => {
            if !*in_function && !in_fn_body {
                a.errors.push(format!("line {line}: return is only allowed inside a function"));
            }
            *fn_return_seen = true;
            check_expr(a, expr, scopes, top_let_names, false);
        }
    }
}

fn check_expr(
    a: &mut Analysis,
    expr: &Expr,
    scopes: &[BTreeSet<String>],
    top_let_names: &BTreeSet<String>,
    allow_field: bool,
) {
    match expr {
        Expr::Number(_, _) | Expr::String(_, _) | Expr::Kappa(_) | Expr::Cost(_) | Expr::Steps(_) => {}
        Expr::Array(items, _) => {
            for item in items {
                check_expr(a, item, scopes, top_let_names, false);
            }
        }
        Expr::Struct { fields, .. } => {
            let mut seen = BTreeSet::new();
            for (key, value) in fields {
                if !seen.insert(key.clone()) {
                    a.errors.push(format!("duplicate struct field {key:?}"));
                }
                check_expr(a, value, scopes, top_let_names, false);
            }
        }
        Expr::Index { target, index, .. } => {
            check_expr(a, target, scopes, top_let_names, false);
            check_expr(a, index, scopes, top_let_names, false);
        }
        Expr::FieldAccess { target, .. } => {
            check_expr(a, target, scopes, top_let_names, false);
        }
        Expr::Var(name, line) => {
            if !var_defined(scopes, name) && !top_let_names.contains(name) {
                a.errors.push(format!("line {line}: unknown variable {name:?}"));
            }
        }
        Expr::Field(name, line) => {
            if !a.fields.contains_key(name) {
                a.errors.push(format!("line {line}: unknown field {name:?}"));
            }
            let _ = allow_field;
        }
        Expr::Mu(name, line) => {
            if !a.mus.contains_key(name) {
                a.errors.push(format!("line {line}: unknown mu state {name:?}"));
            }
        }
        Expr::MassFactor(name, line) => {
            if !a.mus.contains_key(name) {
                a.errors.push(format!("line {line}: unknown mu state {name:?}"));
            }
        }
        Expr::Rci(name, line) => {
            if !a.mus.contains_key(name) {
                a.errors.push(format!("line {line}: unknown mu state {name:?}"));
            }
        }
        Expr::Energy { region, field_name, line } => {
            check_field(a, field_name.as_deref(), *line, "flow");
            check_region(a, region, *line);
        }
        Expr::Progress { region, source, field_name, line } => {
            check_field(a, field_name.as_deref(), *line, "flow");
            check_region(a, region, *line);
            if !a.snapshots.contains_key(source) {
                a.errors.push(format!("line {line}: unknown snapshot {source:?}"));
            }
        }
        Expr::Neg(inner, _) => check_expr(a, inner, scopes, top_let_names, false),
        Expr::Binary { left, right, .. } => {
            check_expr(a, left, scopes, top_let_names, false);
            check_expr(a, right, scopes, top_let_names, false);
        }
        Expr::Call { name, args, line } => {
            if name == "det_n" || name == "dot_n" {
                if args.len() < 2 {
                    a.errors.push(format!(
                        "line {line}: built-in function {name:?} expects at least 2 argument(s), got {}",
                        args.len()
                    ));
                } else if let Expr::Number(n, _) = &args[0] {
                    match n.to_nonneg_integer(32) {
                        Ok(dim) => {
                            let expected = if name == "det_n" {
                                1 + dim * dim
                            } else {
                                1 + 2 * dim
                            };
                            if args.len() != expected {
                                a.errors.push(format!(
                                    "line {line}: built-in function {name:?} with dimension {dim} expects {expected} argument(s), got {}",
                                    args.len()
                                ));
                            }
                        }
                        Err(_) => a.errors.push(format!(
                            "line {line}: {name} dimension must be a non-negative integer <= 32"
                        )),
                    }
                }
            } else if name == "phase_along" {
                if args.len() != 2 && args.len() != 3 {
                    a.errors.push(format!(
                        "line {line}: built-in function \"phase_along\" expects 2 or 3 argument(s), got {}",
                        args.len()
                    ));
                }
            } else if let Some(expected) = builtin_arity(name) {
                if args.len() != expected {
                    a.errors.push(format!(
                        "line {line}: built-in function {name:?} expects {expected} argument(s), got {}",
                        args.len()
                    ));
                }
            } else if !is_builtin(name) {
                match a.functions.get(name) {
                    None => a.errors.push(format!("line {line}: unknown function {name:?}")),
                    Some(params) => {
                        if args.len() != params.len() {
                            a.errors.push(format!(
                                "line {line}: function {name:?} expects {} argument(s), got {}",
                                params.len(),
                                args.len()
                            ));
                        }
                    }
                }
            }
            for arg in args {
                check_expr(a, arg, scopes, top_let_names, false);
            }
        }
    }
}

fn check_bool(
    a: &mut Analysis,
    expr: &BoolExpr,
    scopes: &[BTreeSet<String>],
    top_let_names: &BTreeSet<String>,
) {
    match expr {
        BoolExpr::Compare { left, right, .. } => {
            check_expr(a, left, scopes, top_let_names, false);
            check_expr(a, right, scopes, top_let_names, false);
        }
        BoolExpr::Truthy { expr, .. } => check_expr(a, expr, scopes, top_let_names, false),
        BoolExpr::Not(inner, _) => check_bool(a, inner, scopes, top_let_names),
        BoolExpr::And(x, y, _) | BoolExpr::Or(x, y, _) => {
            check_bool(a, x, scopes, top_let_names);
            check_bool(a, y, scopes, top_let_names);
        }
    }
}


/// 固定元数的内建函数（不含可变参数 `det_n`、`dot_n` 和
/// `phase_along`）。
pub fn builtin_arity(name: &str) -> Option<usize> {
    if let Some(n) = crate::phase::arity(name) {
        return Some(n);
    }
    if let Some(n) = crate::sectors::arity(name) {
        return Some(n);
    }
    if let Some(n) = crate::pnp_math::arity(name) {
        return Some(n);
    }
    if let Some(n) = crate::energy::arity(name) {
        return Some(n);
    }
    if let Some(n) = crate::hull::arity(name) {
        return Some(n);
    }
    if name == "parallel_available" || name == "none" {
        return Some(0);
    }
    if name == "struct_name" {
        return Some(1);
    }
    if name == "some" || name == "ok" || name == "err" || name == "parallel_sum" {
        return Some(1);
    }
    if name == "parallel_call" || name == "token_cache_key"
        || name == "__type_check" || name == "__type_ok" {
        return Some(2);
    }
    if name == "token_key_scan" {
        return Some(1);
    }
    if name == "hw_open" || name == "hw_close" {
        return Some(1);
    }
    if name == "hw_read" || name == "hw_step" || name == "hw_inject_fault" {
        return Some(2);
    }
    if name == "hw_write" || name == "hw_calibrate" {
        return Some(3);
    }
    if name == "goal_open" || name == "goal_set" {
        return Some(3);
    }
    if name == "goal_get" || name == "goal_step" {
        return Some(2);
    }
    if matches!(name, "goal_reset" | "goal_save" | "goal_exists" | "goal_close") {
        return Some(1);
    }
    match name {
        "abs" | "closure" | "threshold" | "spinor_sign" | "floor"
        | "sqrt" | "sin" | "cos" | "tan" | "asin" | "acos" | "atan"
        | "sinh" | "cosh" | "tanh" | "atanh" | "exp" | "ln"
        | "ceil" | "round" | "sign" | "conj" | "re" | "im" | "arg"
        | "norm_sq" | "cis_turns" | "spinor_u" | "gordon_xx"
        |        "len" | "type" | "str" | "to_string" | "keys" | "sum" | "mean"
        | "read_file" | "file_exists" | "env" | "chr"
        | "ord" | "char_class" | "brace_pairs" | "tokenize_all" | "hash_str"
        | "cache_get" | "cache_get_many"
        | "is_number" | "is_string" | "is_array" | "is_struct" | "is_tensor"
        | "is_phase" | "is_section" | "is_finite" | "is_nan" | "all_finite"
        | "phase_direction" | "phase_turns" | "phase_amplitude"
        | "section_phase" | "section_normal"
        | "combine_sections" | "combine_phases"
        | "laplacian" | "gradient"
        | "tensor_shape" | "tensor_rank" | "tensor_data" | "tensor_transpose"
        | "tensor_trace" | "assert_finite" | "tensor_det" | "tensor_sum"
        | "tensor_norm" | "char_poly" | "cayley_hamilton_residual" | "eigen_sym"
        | "mass_spectrum" | "kinetic_energy" => Some(1),
        "min" | "max" | "pow" | "pass3" | "capacity" | "min_depth" | "gordon_tt"
        | "write_file" | "char_class_at" | "next_token" | "join_str" | "in_list" | "cache_put"
        | "split_str"
        | "atan2" | "complex" | "polar" | "gamma" | "rapidity" | "gordon_tx"
        | "gordon_det" | "norm2"
        | "section" | "phase_combine" | "get" | "has_field" | "append" | "concat"
        | "range" | "validate_len" | "tensor" | "tensor_get" | "tensor_add" | "index_of"
        | "tensor_scale" | "matmul" | "outer" | "tensor_reshape"
        | "phase_projection" | "phase_rotate" | "assert_len" | "assert_shape"
        | "tensor_permute" | "tensor_dot" | "heat_step" => Some(2),
        "fn_span_key" => Some(4),
        "fn_cache_blocks" => Some(5),
        "fn_cache_save" => Some(6),
        "proper_time" | "flow_deviation" | "defect_mu" | "freq_depth"
        | "newtonian_phi" | "escape_velocity" | "orbital_velocity"
        | "schwarzschild_radius" | "norm3"
        | "slice" | "close" | "assert_close" | "diffuse" | "tensor_contract"
        | "scan_span" | "scan_until"
        | "assert_in_range" | "christoffel_symbols" | "laplacian_2d"
        | "pde_heat" | "advect" | "tensor_update" | "ring_mass_spectrum"
        | "mass_ladder" => Some(3),
        "det2" | "gordon_proper_time" | "rank2_mass_sq" | "holo_ok" | "energy_min"
        | "lorentz_t" | "lorentz_x" | "dot2" | "dist2" | "cross2"
        | "gram_det2" | "wave_step" | "divergence_2d" | "curl_2d" => Some(4),
        "min_energy_budget" | "minkowski_dot1" | "geodesic_interval" | "pde_wave" => Some(5),
        "dot3" | "dist3" | "cross_x" | "cross_y" | "cross_z"
        | "mean_curvature" | "gaussian_curvature_form" | "advect_2d" => Some(6),
        "det3" => Some(9),
        "det4" => Some(16),
        "minkowski_dot4" => Some(9),
        "gaussian_curvature" | "scalar_curvature_2d" => Some(18),
        _ => None,
    }
}

pub fn is_builtin(name: &str) -> bool {
    builtin_arity(name).is_some()
        || matches!(
            name,
            "det_n" | "dot_n" | "phase_along"
        )
}

pub fn analyze_or_error(program: &[Stmt]) -> Result<Analysis, LangError> {
    let a = analyze(program);
    if !a.errors.is_empty() {
        return Err(LangError::new(a.errors.join("; ")));
    }
    Ok(a)
}
