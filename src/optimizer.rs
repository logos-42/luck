use std::collections::BTreeMap;

use std::collections::BTreeSet;

use crate::analyzer::relation;
use crate::ast::*;
use crate::effects::{analyze_program, EffectReport};

pub fn optimize_program(program: &[Stmt]) -> Vec<Stmt> {
    let mut regions: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    collect_regions(program, &mut regions);
    let effects = analyze_program(program);
    let mut used = BTreeSet::new();
    collect_used_names(program, &mut used);
    let optimized = optimize_block(program, &regions, &effects, &used);
    crate::constfold::fold_program(&optimized)
}

fn collect_regions(stmts: &[Stmt], regions: &mut BTreeMap<String, Vec<usize>>) {
    for st in stmts {
        match st {
            Stmt::RegionDecl { name, indices, .. } => {
                regions.insert(name.clone(), indices.clone());
            }
            Stmt::Repeat { body, .. }
            | Stmt::While { body, .. }
            | Stmt::For { body, .. } => collect_regions(body, regions),
            Stmt::If { then_body, else_body, .. } => {
                collect_regions(then_body, regions);
                collect_regions(else_body, regions);
            }
            Stmt::ForEach { body, .. } => collect_regions(body, regions),
            Stmt::FnDef(f) => collect_regions(&f.body, regions),
            Stmt::Module { body, .. } => collect_regions(body, regions),
            Stmt::Export { inner, .. } => {
                collect_regions(std::slice::from_ref(inner.as_ref()), regions);
            }
            _ => {}
        }
    }
}

fn optimize_block(
    stmts: &[Stmt],
    regions: &BTreeMap<String, Vec<usize>>,
    effects: &EffectReport,
    used: &BTreeSet<String>,
) -> Vec<Stmt> {
    let mut current: Vec<Stmt> = Vec::new();
    for st in stmts {
        let optimized = match st {
            Stmt::Repeat { count, body, line } => Stmt::Repeat {
                count: *count,
                body: optimize_block(body, regions, effects, used),
                line: *line,
            },
            Stmt::If { cond, then_body, else_body, line } => Stmt::If {
                cond: cond.clone(),
                then_body: optimize_block(then_body, regions, effects, used),
                else_body: optimize_block(else_body, regions, effects, used),
                line: *line,
            },
            Stmt::While { cond, body, line } => Stmt::While {
                cond: cond.clone(),
                body: optimize_block(body, regions, effects, used),
                line: *line,
            },
            Stmt::For { var, start, end, inclusive, body, line } => Stmt::For {
                var: var.clone(),
                start: start.clone(),
                end: end.clone(),
                inclusive: *inclusive,
                body: optimize_block(body, regions, effects, used),
                line: *line,
            },
            Stmt::FnDef(f) => Stmt::FnDef(Function {
                name: f.name.clone(),
                params: f.params.clone(),
                body: optimize_block(&f.body, regions, effects, used),
                line: f.line,
            }),
            Stmt::ForEach { var, iterable, body, line } => Stmt::ForEach {
                var: var.clone(),
                iterable: iterable.clone(),
                body: optimize_block(body, regions, effects, used),
                line: *line,
            },
            Stmt::Module { name, body, line } => Stmt::Module {
                name: name.clone(),
                body: optimize_block(body, regions, effects, used),
                line: *line,
            },
            Stmt::Export { inner, line } => {
                let mut body = optimize_block(std::slice::from_ref(inner.as_ref()), regions, effects, used);
                let inner = if body.is_empty() { inner.clone() } else { Box::new(body.remove(0)) };
                Stmt::Export { inner, line: *line }
            }
            other => other.clone(),
        };
        current.push(optimized);
    }

    // 保守 CSE：同一无状态区间内重复的纯 total 表达式复用已有绑定。
    // 先于 DCE 运行，避免候选绑定因“原始代码未引用”被提前删除。
    // 一旦遇到状态写/未知调用/控制流就清空可用表，避免跨变更复用。
    let mut used = used.clone();
    let mut available: BTreeMap<String, String> = BTreeMap::new();
    for st in &mut current {
        match st {
            Stmt::Let { name, expr, .. } => {
                // 重新绑定同名变量后，旧表达式表可能引用其旧值，保守整体失效。
                if available.values().any(|v| v == name) {
                    available.clear();
                }
                let key = render_expr(expr);
                if let Some(prev) = available.get(&key) {
                    if prev != name && effects.expr_total(expr) {
                        let prev = prev.clone();
                        used.insert(prev.clone());
                        *expr = Expr::Var(prev, expr.line());
                        continue;
                    }
                }
                if effects.expr_total(expr) {
                    available.entry(key).or_insert_with(|| name.clone());
                } else {
                    available.clear();
                }
            }
            Stmt::Set { .. }
            | Stmt::SetField { .. }
            | Stmt::Print { .. }
            | Stmt::Assert { .. }
            | Stmt::AssertField { .. }
            | Stmt::Repeat { .. }
            | Stmt::For { .. }
            | Stmt::ForEach { .. }
            | Stmt::If { .. }
            | Stmt::While { .. }
            | Stmt::Break { .. }
            | Stmt::Continue { .. }
            | Stmt::Return { .. }
            | Stmt::Flatten { .. }
            | Stmt::UpdateMu { .. }
            | Stmt::ShiftPhase { .. }
            | Stmt::PhaseDecl { .. } => available.clear(),
            _ => {}
        }
    }
    // 效果感知 DCE：删除从未被引用、且求值无副作用且不会失败的 let。
    current.retain(|st| match st {
        Stmt::Let { name, expr, .. } => used.contains(name) || !effects.expr_total(expr),
        _ => true,
    });

    let mut changed = true;
    while changed {
        changed = false;

        // 第一遍：相邻相同 flatten 合并为一个；相邻嵌套对合并为大区域。
        let mut pass1: Vec<Stmt> = Vec::new();
        for st in current {
            if let Stmt::Flatten { region: r2, field_name: f2, line: l2 } = &st {
                if let Some(Stmt::Flatten { region: r1, field_name: f1, .. }) = pass1.last() {
                    if field_key(f1) == field_key(f2) {
                        if r1 == r2 {
                            changed = true;
                            continue;
                        }
                        if let (Some(a), Some(b)) = (regions.get(r1), regions.get(r2)) {
                            let rel = relation(a, b);
                            if rel == "subset" {
                                // prev ⊆ st：保留更大的控制 st
                                pass1.pop();
                                pass1.push(Stmt::Flatten {
                                    region: r2.clone(),
                                    field_name: f2.clone(),
                                    line: *l2,
                                });
                                changed = true;
                                continue;
                            }
                            if rel == "superset" {
                                // st ⊆ prev：prev 吸收 st
                                changed = true;
                                continue;
                            }
                        }
                    }
                }
            }
            pass1.push(st);
        }

        // 第二遍：对同一字段上连续 flatten 的最大区段排序，条件是各区域
        // 两两不交。这是代价保持的交换优化。
        let mut pass2: Vec<Stmt> = Vec::new();
        let mut i = 0usize;
        while i < pass1.len() {
            let st = &pass1[i];
            let Stmt::Flatten { field_name: f0, .. } = st else {
                pass2.push(st.clone());
                i += 1;
                continue;
            };
            let mut j = i + 1;
            while j < pass1.len() {
                if let Stmt::Flatten { field_name: fj, .. } = &pass1[j] {
                    if field_key(fj) == field_key(f0) {
                        j += 1;
                        continue;
                    }
                }
                break;
            }
            let run: Vec<Stmt> = pass1[i..j].to_vec();
            let known = run.iter().all(|s| match s {
                Stmt::Flatten { region, .. } => regions.contains_key(region),
                _ => false,
            });
            let pairwise_disjoint = known && {
                let mut ok = true;
                'outer: for x in 0..run.len() {
                    for y in (x + 1)..run.len() {
                        let Stmt::Flatten { region: ra, .. } = &run[x] else { unreachable!() };
                        let Stmt::Flatten { region: rb, .. } = &run[y] else { unreachable!() };
                        if relation(&regions[ra], &regions[rb]) != "disjoint" {
                            ok = false;
                            break 'outer;
                        }
                    }
                }
                ok
            };
            if run.len() > 1 && pairwise_disjoint {
                let mut sorted = run.clone();
                sorted.sort_by(|a, b| {
                    let ra = match a { Stmt::Flatten { region, .. } => region, _ => unreachable!() };
                    let rb = match b { Stmt::Flatten { region, .. } => region, _ => unreachable!() };
                    ra.cmp(rb)
                });
                let before: Vec<&String> = run.iter().map(|s| match s { Stmt::Flatten { region, .. } => region, _ => unreachable!() }).collect();
                let after: Vec<&String> = sorted.iter().map(|s| match s { Stmt::Flatten { region, .. } => region, _ => unreachable!() }).collect();
                if before != after {
                    changed = true;
                }
                pass2.extend(sorted);
            } else {
                pass2.extend(run);
            }
            i = j;
        }
        current = pass2;
    }
    current
}

fn collect_used_names(stmts: &[Stmt], used: &mut BTreeSet<String>) {
    for st in stmts {
        match st {
            Stmt::Let { expr, .. } => collect_expr_names(expr, used),
            Stmt::Set { name, expr, .. } => {
                used.insert(name.clone());
                collect_expr_names(expr, used);
            }
            Stmt::SetField { expr, .. } => collect_expr_names(expr, used),
            Stmt::ShiftPhase { name, .. } => {
                used.insert(name.clone());
            }
            Stmt::PhaseDecl { name, expr, direction, .. } => {
                used.insert(name.clone());
                collect_expr_names(expr, used);
                if let Some(d) = direction { collect_expr_names(d, used); }
            }
            Stmt::Print { expr, .. } => collect_expr_names(expr, used),
            Stmt::Assert { cond, .. } => collect_bool_names(cond, used),
            Stmt::AssertField { name, .. } => { used.insert(name.clone()); }
            Stmt::Flatten { region, field_name, .. } => {
                used.insert(region.clone());
                if let Some(f) = field_name { used.insert(f.clone()); }
            }
            Stmt::UpdateMu { mu, region, snapshot, field_name, .. } => {
                used.insert(mu.clone());
                used.insert(region.clone());
                used.insert(snapshot.clone());
                if let Some(f) = field_name { used.insert(f.clone()); }
            }
            Stmt::Repeat { body, .. } | Stmt::While { body, .. } => collect_used_names(body, used),
            Stmt::For { var, start, end, body, .. } => {
                used.insert(var.clone());
                collect_expr_names(start, used);
                collect_expr_names(end, used);
                collect_used_names(body, used);
            }
            Stmt::ForEach { var, iterable, body, .. } => {
                used.insert(var.clone());
                collect_expr_names(iterable, used);
                collect_used_names(body, used);
            }
            Stmt::If { cond, then_body, else_body, .. } => {
                collect_bool_names(cond, used);
                collect_used_names(then_body, used);
                collect_used_names(else_body, used);
            }
            Stmt::Return { expr, .. } => collect_expr_names(expr, used),
            Stmt::Module { body, .. } => collect_used_names(body, used),
            Stmt::Export { inner, .. } => {
                collect_used_names(std::slice::from_ref(inner.as_ref()), used);
            }
            Stmt::FnDef(f) => {
                for p in &f.params { used.insert(p.clone()); }
                collect_used_names(&f.body, used);
            }
            _ => {}
        }
    }
}

fn collect_expr_names(expr: &Expr, used: &mut BTreeSet<String>) {
    match expr {
        Expr::Number(_, _) | Expr::String(_, _) | Expr::Kappa(_) | Expr::Cost(_) | Expr::Steps(_) => {}
        Expr::Array(items, _) => for i in items { collect_expr_names(i, used); },
        Expr::Struct { fields, .. } => for (_, e) in fields { collect_expr_names(e, used); },
        Expr::Var(n, _) | Expr::Field(n, _) | Expr::Mu(n, _)
        | Expr::MassFactor(n, _) | Expr::Rci(n, _) => { used.insert(n.clone()); }
        Expr::Energy { region, field_name, .. } => {
            used.insert(region.clone());
            if let Some(f) = field_name { used.insert(f.clone()); }
        }
        Expr::Progress { region, source, field_name, .. } => {
            used.insert(region.clone());
            used.insert(source.clone());
            if let Some(f) = field_name { used.insert(f.clone()); }
        }
        Expr::Index { target, index, .. } => {
            collect_expr_names(target, used);
            collect_expr_names(index, used);
        }
        Expr::FieldAccess { target, .. } => collect_expr_names(target, used),
        Expr::Neg(inner, _) => collect_expr_names(inner, used),
        Expr::Binary { left, right, .. } => {
            collect_expr_names(left, used);
            collect_expr_names(right, used);
        }
        Expr::Call { name, args, .. } => {
            used.insert(name.clone());
            for a in args { collect_expr_names(a, used); }
        }
    }
}

fn collect_bool_names(cond: &BoolExpr, used: &mut BTreeSet<String>) {
    match cond {
        BoolExpr::Compare { left, right, .. } => {
            collect_expr_names(left, used);
            collect_expr_names(right, used);
        }
        BoolExpr::Truthy { expr, .. } => collect_expr_names(expr, used),
        BoolExpr::Not(i, _) => collect_bool_names(i, used),
        BoolExpr::And(a, b, _) | BoolExpr::Or(a, b, _) => {
            collect_bool_names(a, used);
            collect_bool_names(b, used);
        }
    }
}

fn field_key(field: &Option<String>) -> &str {
    field.as_deref().unwrap_or("flow")
}
