use std::collections::BTreeMap;

use crate::analyzer::relation;
use crate::ast::*;

pub fn optimize_program(program: &[Stmt]) -> Vec<Stmt> {
    let mut regions: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    collect_regions(program, &mut regions);
    let optimized = optimize_block(program, &regions);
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

fn optimize_block(stmts: &[Stmt], regions: &BTreeMap<String, Vec<usize>>) -> Vec<Stmt> {
    let mut current: Vec<Stmt> = Vec::new();
    for st in stmts {
        let optimized = match st {
            Stmt::Repeat { count, body, line } => Stmt::Repeat {
                count: *count,
                body: optimize_block(body, regions),
                line: *line,
            },
            Stmt::If { cond, then_body, else_body, line } => Stmt::If {
                cond: cond.clone(),
                then_body: optimize_block(then_body, regions),
                else_body: optimize_block(else_body, regions),
                line: *line,
            },
            Stmt::While { cond, body, line } => Stmt::While {
                cond: cond.clone(),
                body: optimize_block(body, regions),
                line: *line,
            },
            Stmt::For { var, start, end, inclusive, body, line } => Stmt::For {
                var: var.clone(),
                start: start.clone(),
                end: end.clone(),
                inclusive: *inclusive,
                body: optimize_block(body, regions),
                line: *line,
            },
            Stmt::FnDef(f) => Stmt::FnDef(Function {
                name: f.name.clone(),
                params: f.params.clone(),
                body: optimize_block(&f.body, regions),
                line: f.line,
            }),
            Stmt::ForEach { var, iterable, body, line } => Stmt::ForEach {
                var: var.clone(),
                iterable: iterable.clone(),
                body: optimize_block(body, regions),
                line: *line,
            },
            Stmt::Module { name, body, line } => Stmt::Module {
                name: name.clone(),
                body: optimize_block(body, regions),
                line: *line,
            },
            Stmt::Export { inner, line } => Stmt::Export {
                inner: Box::new(optimize_block(std::slice::from_ref(inner.as_ref()), regions).remove(0)),
                line: *line,
            },
            other => other.clone(),
        };
        current.push(optimized);
    }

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

fn field_key(field: &Option<String>) -> &str {
    field.as_deref().unwrap_or("flow")
}
