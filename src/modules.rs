use std::collections::{BTreeMap, BTreeSet};

use crate::ast::*;
use crate::LangError;

/// Flatten `module name { ... }` blocks into namespaced top-level declarations.
///
/// Member functions and variables are renamed to `name.member`.  References
/// inside the module and `name.member(...)` / `name.member` references outside
/// the module are rewritten accordingly.  Nested modules are flattened with
/// dotted prefixes (`outer.inner.member`).
pub fn expand_modules(program: &[Stmt]) -> Result<Vec<Stmt>, LangError> {
    let mut modules: BTreeSet<String> = BTreeSet::new();
    let mut members: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut qualified: BTreeSet<String> = BTreeSet::new();
    collect(program, None, &mut modules, &mut members, &mut qualified)?;

    let mut out = Vec::new();
    flatten(program, None, &members, &mut out)?;
    // Rewrite external `module.member` accesses and verify no module/import
    // statements survived flattening.
    let mut rewritten = Vec::with_capacity(out.len());
    for st in &out {
        rewritten.push(rewrite_stmt_top(st, &modules, &qualified, None)?);
    }
    Ok(rewritten)
}

fn collect(
    stmts: &[Stmt],
    prefix: Option<&str>,
    modules: &mut BTreeSet<String>,
    members: &mut BTreeMap<String, BTreeSet<String>>,
    qualified: &mut BTreeSet<String>,
) -> Result<(), LangError> {
    for st in stmts {
        match st {
            Stmt::Module { name, body, line } => {
                let full = qualify(prefix, name);
                if modules.contains(&full) {
                    return Err(LangError::at(*line, format!("duplicate module {full:?}")));
                }
                modules.insert(full.clone());
                let entry = members.entry(full.clone()).or_default();
                for child in body {
                    match child {
                        Stmt::FnDef(f) => {
                            entry.insert(f.name.clone());
                            qualified.insert(format!("{full}.{}", f.name));
                        }
                        Stmt::Let { name, .. } => {
                            entry.insert(name.clone());
                            qualified.insert(format!("{full}.{name}"));
                        }
                        Stmt::PhaseDecl { name, .. } => {
                            entry.insert(name.clone());
                            qualified.insert(format!("{full}.{name}"));
                        }
                        Stmt::MuDecl { name, .. } => {
                            entry.insert(name.clone());
                            qualified.insert(format!("{full}.{name}"));
                        }
                        Stmt::Module { .. } | Stmt::Import { .. } => {}
                        other => {
                            return Err(LangError::at(
                                other.line(),
                                "modules may only contain fn, let, phase, mu, or nested module declarations",
                            ));
                        }
                    }
                }
                collect(body, Some(&full), modules, members, qualified)?;
            }
            Stmt::Import { path, line } => {
                return Err(LangError::at(
                    *line,
                    format!("unresolved import {path:?}: imports are only available through file loading"),
                ));
            }
            _ => {}
        }
    }
    Ok(())
}

fn qualify(prefix: Option<&str>, name: &str) -> String {
    match prefix {
        Some(p) => format!("{p}.{name}"),
        None => name.to_string(),
    }
}

fn flatten(
    stmts: &[Stmt],
    prefix: Option<&str>,
    members: &BTreeMap<String, BTreeSet<String>>,
    out: &mut Vec<Stmt>,
) -> Result<(), LangError> {
    for st in stmts {
        match st {
            Stmt::Module { name, body, .. } => {
                let full = qualify(prefix, name);
                flatten(body, Some(&full), members, out)?;
            }
            Stmt::Import { path, line } => {
                return Err(LangError::at(*line, format!("unresolved import {path:?}")));
            }
            other => {
                let rewritten = rewrite_decl(other, prefix, members)?;
                out.push(rewritten);
            }
        }
    }
    Ok(())
}

fn module_member(prefix: Option<&str>, members: &BTreeMap<String, BTreeSet<String>>, name: &str, locals: &[BTreeSet<String>]) -> bool {
    if locals.iter().any(|s| s.contains(name)) {
        return false;
    }
    let Some(p) = prefix else { return false };
    members.get(p).map(|m| m.contains(name)).unwrap_or(false)
}

fn rewrite_decl(
    st: &Stmt,
    prefix: Option<&str>,
    members: &BTreeMap<String, BTreeSet<String>>,
) -> Result<Stmt, LangError> {
    let locals: Vec<BTreeSet<String>> = Vec::new();
    Ok(match st {
        Stmt::FnDef(f) => {
            let name = match prefix {
                Some(p) => format!("{p}.{}", f.name),
                None => f.name.clone(),
            };
            let mut fn_locals = locale_frame(&f.params);
            let body = rewrite_block(&f.body, prefix, members, &mut fn_locals)?;
            Stmt::FnDef(Function {
                name,
                params: f.params.clone(),
                body,
                line: f.line,
            })
        }
        Stmt::Let { name, expr, line } => {
            let new_name = match prefix {
                Some(p) => format!("{p}.{name}"),
                None => name.clone(),
            };
            let new_expr = rewrite_expr(expr, prefix, members, &locals, None);
            Stmt::Let { name: new_name, expr: new_expr, line: *line }
        }
        Stmt::PhaseDecl { name, expr, direction, line } => {
            let new_name = match prefix {
                Some(p) => format!("{p}.{name}"),
                None => name.clone(),
            };
            let new_expr = rewrite_expr(expr, prefix, members, &locals, None);
            let new_dir = direction
                .as_ref()
                .map(|d| rewrite_expr(d, prefix, members, &locals, None));
            Stmt::PhaseDecl { name: new_name, expr: new_expr, direction: new_dir, line: *line }
        }
        Stmt::MuDecl { name, value, line } => {
            let new_name = match prefix {
                Some(p) => format!("{p}.{name}"),
                None => name.clone(),
            };
            Stmt::MuDecl { name: new_name, value: value.clone(), line: *line }
        }
        Stmt::ShiftPhase { name, delta, line } => {
            let new_name = if module_member(prefix, members, name, &locals) {
                format!("{}.{}", prefix.unwrap(), name)
            } else {
                name.clone()
            };
            Stmt::ShiftPhase {
                name: new_name,
                delta: rewrite_expr(delta, prefix, members, &locals, None),
                line: *line,
            }
        }
        Stmt::Set { name, expr, line } => {
            let new_name = if module_member(prefix, members, name, &locals) {
                format!("{}.{}", prefix.unwrap(), name)
            } else {
                name.clone()
            };
            Stmt::Set {
                name: new_name,
                expr: rewrite_expr(expr, prefix, members, &locals, None),
                line: *line,
            }
        }
        Stmt::SetField { name, expr, line } => Stmt::SetField {
            name: name.clone(),
            expr: rewrite_expr(expr, prefix, members, &locals, None),
            line: *line,
        },
        Stmt::Print { expr, line } => Stmt::Print {
            expr: rewrite_expr(expr, prefix, members, &locals, None),
            line: *line,
        },
        Stmt::Assert { cond, line } => Stmt::Assert {
            cond: rewrite_bool(cond, prefix, members, &locals, None),
            line: *line,
        },
        Stmt::AssertField { name, op, values, line } => Stmt::AssertField {
            name: name.clone(),
            op: op.clone(),
            values: values.clone(),
            line: *line,
        },
        Stmt::Repeat { count, body, line } => {
            let mut scope = locals.clone();
            Stmt::Repeat {
                count: *count,
                body: rewrite_block(body, prefix, members, &mut scope)?,
                line: *line,
            }
        }
        Stmt::For { var, start, end, inclusive, body, line } => {
            let start_e = rewrite_expr(start, prefix, members, &locals, None);
            let end_e = rewrite_expr(end, prefix, members, &locals, None);
            let mut scope = locals.clone();
            scope.push(singleton(var));
            Stmt::For {
                var: var.clone(),
                start: start_e,
                end: end_e,
                inclusive: *inclusive,
                body: rewrite_block(body, prefix, members, &mut scope)?,
                line: *line,
            }
        }
        Stmt::If { cond, then_body, else_body, line } => {
            let cond = rewrite_bool(cond, prefix, members, &locals, None);
            let mut then_scope = locals.clone();
            let mut else_scope = locals.clone();
            Stmt::If {
                cond,
                then_body: rewrite_block(then_body, prefix, members, &mut then_scope)?,
                else_body: rewrite_block(else_body, prefix, members, &mut else_scope)?,
                line: *line,
            }
        }
        Stmt::While { cond, body, line } => {
            let cond = rewrite_bool(cond, prefix, members, &locals, None);
            let mut scope = locals.clone();
            Stmt::While {
                cond,
                body: rewrite_block(body, prefix, members, &mut scope)?,
                line: *line,
            }
        }
        Stmt::Return { expr, line } => Stmt::Return {
            expr: rewrite_expr(expr, prefix, members, &locals, None),
            line: *line,
        },
        Stmt::Break { line } => Stmt::Break { line: *line },
        Stmt::Continue { line } => Stmt::Continue { line: *line },
        Stmt::FieldDecl { .. }
        | Stmt::RegionDecl { .. }
        | Stmt::SnapshotDecl { .. }
        | Stmt::ParamDecl { .. }
        | Stmt::Flatten { .. }
        | Stmt::UpdateMu { .. } => st.clone(),
        Stmt::Module { name, line, .. } => {
            return Err(LangError::at(*line, format!("module {name:?} could not be flattened")));
        }
        Stmt::Import { path, line } => {
            return Err(LangError::at(*line, format!("unresolved import {path:?}")));
        }
    })
}

fn singleton(s: &str) -> BTreeSet<String> {
    let mut set = BTreeSet::new();
    set.insert(s.to_string());
    set
}

fn locale_frame(params: &[String]) -> Vec<BTreeSet<String>> {
    let mut set = BTreeSet::new();
    for p in params {
        set.insert(p.clone());
    }
    vec![set]
}

fn declare_local(scopes: &mut Vec<BTreeSet<String>>, name: &str) {
    if let Some(last) = scopes.last_mut() {
        last.insert(name.to_string());
    }
}

fn rewrite_block(
    body: &[Stmt],
    prefix: Option<&str>,
    members: &BTreeMap<String, BTreeSet<String>>,
    locals: &mut Vec<BTreeSet<String>>,
) -> Result<Vec<Stmt>, LangError> {
    let mut out = Vec::with_capacity(body.len());
    for st in body {
        // Local lets inside functions are not module members and are not renamed.
        match st {
            Stmt::Let { name, expr, line } => {
                let new_expr = rewrite_expr(expr, prefix, members, locals, None);
                out.push(Stmt::Let { name: name.clone(), expr: new_expr, line: *line });
                declare_local(locals, name);
                continue;
            }
            Stmt::Set { name, expr, line } => {
                let new_expr = rewrite_expr(expr, prefix, members, locals, None);
                out.push(Stmt::Set { name: name.clone(), expr: new_expr, line: *line });
                continue;
            }
            Stmt::FnDef(f) => {
                // Nested functions are not part of the language surface, but
                // handle them defensively as local declarations.
                let mut nested = locale_frame(&f.params);
                let b = rewrite_block(&f.body, prefix, members, &mut nested)?;
                out.push(Stmt::FnDef(Function { name: f.name.clone(), params: f.params.clone(), body: b, line: f.line }));
                continue;
            }
            _ => {}
        }
        let rebuilt = rewrite_decl(st, prefix, members)?;
        out.push(rebuilt);
    }
    Ok(out)
}

fn rewrite_stmt_top(
    st: &Stmt,
    modules: &BTreeSet<String>,
    qualified: &BTreeSet<String>,
    prefix: Option<&str>,
) -> Result<Stmt, LangError> {
    let locals: Vec<BTreeSet<String>> = Vec::new();
    let mut out = rewrite_decl(st, prefix, &BTreeMap::new())?;
    rewrite_stmt_external(&mut out, modules, qualified);
    let _ = &locals;
    Ok(out)
}

fn rewrite_bool(
    b: &BoolExpr,
    prefix: Option<&str>,
    members: &BTreeMap<String, BTreeSet<String>>,
    locals: &[BTreeSet<String>],
    external: Option<(&BTreeSet<String>, &BTreeSet<String>)>,
) -> BoolExpr {
    match b {
        BoolExpr::Compare { left, op, right, line } => BoolExpr::Compare {
            left: rewrite_expr(left, prefix, members, locals, external),
            op: *op,
            right: rewrite_expr(right, prefix, members, locals, external),
            line: *line,
        },
        BoolExpr::Truthy { expr, line } => BoolExpr::Truthy {
            expr: rewrite_expr(expr, prefix, members, locals, external),
            line: *line,
        },
        BoolExpr::Not(inner, line) => BoolExpr::Not(
            Box::new(rewrite_bool(inner, prefix, members, locals, external)),
            *line,
        ),
        BoolExpr::And(a, b, line) => BoolExpr::And(
            Box::new(rewrite_bool(a, prefix, members, locals, external)),
            Box::new(rewrite_bool(b, prefix, members, locals, external)),
            *line,
        ),
        BoolExpr::Or(a, b, line) => BoolExpr::Or(
            Box::new(rewrite_bool(a, prefix, members, locals, external)),
            Box::new(rewrite_bool(b, prefix, members, locals, external)),
            *line,
        ),
    }
}

fn rewrite_expr(
    e: &Expr,
    prefix: Option<&str>,
    members: &BTreeMap<String, BTreeSet<String>>,
    locals: &[BTreeSet<String>],
    external: Option<(&BTreeSet<String>, &BTreeSet<String>)>,
) -> Expr {
    match e {
        Expr::Var(name, line) => {
            if module_member(prefix, members, name, locals) {
                Expr::Var(format!("{}.{}", prefix.unwrap(), name), *line)
            } else {
                Expr::Var(name.clone(), *line)
            }
        }
        Expr::Call { name, args, line } => {
            let new_name = if module_member(prefix, members, name, locals) {
                format!("{}.{}", prefix.unwrap(), name)
            } else {
                name.clone()
            };
            let args = args
                .iter()
                .map(|a| rewrite_expr(a, prefix, members, locals, external))
                .collect();
            Expr::Call { name: new_name, args, line: *line }
        }
        Expr::FieldAccess { target, field, line } => {
            // External `module.member` resolves to a namespaced variable if the
            // qualified name is a declared module member.
            if let (Some((modules, qualified)), Expr::Var(root, _)) = (external, target.as_ref()) {
                if modules.contains(root) {
                    let candidate = format!("{root}.{field}");
                    if qualified.contains(&candidate) {
                        return Expr::Var(candidate, *line);
                    }
                }
            }
            if let (Some((modules, qualified)), Expr::FieldAccess { target: inner, field: inner_f, .. }) = (external, target.as_ref()) {
                if let Expr::Var(root, _) = inner.as_ref() {
                    let module_path = format!("{root}.{inner_f}");
                    if modules.contains(&module_path) {
                        let candidate = format!("{module_path}.{field}");
                        if qualified.contains(&candidate) {
                            return Expr::Var(candidate, *line);
                        }
                    }
                }
            }
            Expr::FieldAccess {
                target: Box::new(rewrite_expr(target, prefix, members, locals, external)),
                field: field.clone(),
                line: *line,
            }
        }
        Expr::Array(items, line) => Expr::Array(
            items
                .iter()
                .map(|i| rewrite_expr(i, prefix, members, locals, external))
                .collect(),
            *line,
        ),
        Expr::Struct { name, fields, line } => Expr::Struct {
            name: name.clone(),
            fields: fields
                .iter()
                .map(|(k, v)| (k.clone(), rewrite_expr(v, prefix, members, locals, external)))
                .collect(),
            line: *line,
        },
        Expr::Index { target, index, line } => Expr::Index {
            target: Box::new(rewrite_expr(target, prefix, members, locals, external)),
            index: Box::new(rewrite_expr(index, prefix, members, locals, external)),
            line: *line,
        },
        Expr::Neg(inner, line) => Expr::Neg(
            Box::new(rewrite_expr(inner, prefix, members, locals, external)),
            *line,
        ),
        Expr::Binary { op, left, right, line } => Expr::Binary {
            op: *op,
            left: Box::new(rewrite_expr(left, prefix, members, locals, external)),
            right: Box::new(rewrite_expr(right, prefix, members, locals, external)),
            line: *line,
        },
        other => other.clone(),
    }
}

/// Apply external module-expression rewriting to every expression in a
/// flattened statement.
fn rewrite_stmt_external(st: &mut Stmt, modules: &BTreeSet<String>, qualified: &BTreeSet<String>) {
    let ext = Some((modules, qualified));
    let no_members: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let no_locals: Vec<BTreeSet<String>> = Vec::new();
    match st {
        Stmt::FnDef(f) => rewrite_block_external(&mut f.body, &no_members, &no_locals, ext),
        Stmt::Let { expr, .. }
        | Stmt::Set { expr, .. }
        | Stmt::SetField { expr, .. }
        | Stmt::Print { expr, .. }
        | Stmt::Return { expr, .. } => {
            *expr = rewrite_expr(expr, None, &no_members, &no_locals, ext);
        }
        Stmt::PhaseDecl { expr, direction, .. } => {
            *expr = rewrite_expr(expr, None, &no_members, &no_locals, ext);
            if let Some(d) = direction {
                *d = rewrite_expr(d, None, &no_members, &no_locals, ext);
            }
        }
        Stmt::ShiftPhase { delta, .. } => {
            *delta = rewrite_expr(delta, None, &no_members, &no_locals, ext);
        }
        Stmt::Assert { cond, .. } => {
            *cond = rewrite_bool(cond, None, &no_members, &no_locals, ext);
        }
        Stmt::Repeat { body, .. } => {
            rewrite_block_external(body, &no_members, &no_locals, ext);
        }
        Stmt::While { cond, body, .. } => {
            *cond = rewrite_bool(cond, None, &no_members, &no_locals, ext);
            rewrite_block_external(body, &no_members, &no_locals, ext);
        }
        Stmt::For { start, end, body, .. } => {
            *start = rewrite_expr(start, None, &no_members, &no_locals, ext);
            *end = rewrite_expr(end, None, &no_members, &no_locals, ext);
            rewrite_block_external(body, &no_members, &no_locals, ext);
        }
        Stmt::If { cond, then_body, else_body, .. } => {
            *cond = rewrite_bool(cond, None, &no_members, &no_locals, ext);
            rewrite_block_external(then_body, &no_members, &no_locals, ext);
            rewrite_block_external(else_body, &no_members, &no_locals, ext);
        }
        _ => {}
    }
}

fn rewrite_block_external(
    body: &mut Vec<Stmt>,
    members: &BTreeMap<String, BTreeSet<String>>,
    locals: &[BTreeSet<String>],
    ext: Option<(&BTreeSet<String>, &BTreeSet<String>)>,
) {
    for st in body {
        rewrite_stmt_external(st, ext.unwrap().0, ext.unwrap().1);
    }
    let _ = (members, locals);
}
