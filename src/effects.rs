//! 效果分析：为优化器、诊断和验证提供保守的读写/外部效果摘要。
//!
//! 设计原则是「未知即有副作用」：用户函数调用通过不动点传播被调函数的
//! 摘要；内建函数只有在明确属于纯数学/数据查询时才不产生外部效果；
//! 文件、缓存、环境访问一律归为 I/O。`MAY_FAIL` 单独记录潜在失败，
//! 即使一个函数没有状态写/IO/断言，优化器也不能随意删除可能报错的求值。

use std::collections::{BTreeMap, BTreeSet};

use crate::ast::*;

/// 读取场/μ/区域/快照/成本等运行期状态。
pub const STATE_READ: u16 = 1 << 0;
/// 修改场、相位、μ、变量绑定或模块状态。
pub const STATE_WRITE: u16 = 1 << 1;
/// 打印、文件、环境、缓存等外部可观察效果。
pub const IO: u16 = 1 << 2;
/// 断言（可能成功时无副作用，但失败会中止，属于不可消除的控制效果）。
pub const ASSERT: u16 = 1 << 3;
/// 运算或调用可能在运行时失败（除零、越界、域错误、资源超限等）。
pub const MAY_FAIL: u16 = 1 << 4;
/// 无法解析或外部函数调用；保守地视为有未知外部效果。
pub const EXTERNAL: u16 = 1 << 5;
/// 硬件 ABI 效果：读写设备、步进设备或改变设备状态。
pub const HARDWARE: u16 = 1 << 6;
/// 持久状态效果：写入/读取跨进程保留的 goal 文件。
pub const PERSIST: u16 = 1 << 7;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Effects(u16);

impl Effects {
    pub const NONE: Effects = Effects(0);

    pub fn contains(self, other: Effects) -> bool {
        (self.0 & other.0) == other.0
    }

    pub fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// 没有状态写、I/O、断言或未知外部效果（可能失败不算可观察副作用）。
    pub fn side_effect_free(self) -> bool {
        (self.0 & (STATE_WRITE | IO | ASSERT | EXTERNAL | HARDWARE | PERSIST)) == 0
    }

    /// 无任何可观察效果且不会失败：只有这类表达式可以被安全删除。
    pub fn total(self) -> bool {
        self.side_effect_free() && (self.0 & MAY_FAIL) == 0
    }

    pub fn bits(self) -> u16 {
        self.0
    }
}

impl std::ops::BitOr for Effects {
    type Output = Effects;
    fn bitor(self, rhs: Effects) -> Effects {
        Effects(self.0 | rhs.0)
    }
}

impl std::ops::BitOrAssign for Effects {
    fn bitor_assign(&mut self, rhs: Effects) {
        self.0 |= rhs.0;
    }
}

/// 用户函数的保守效果摘要。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FunctionEffect {
    pub name: String,
    pub effects: Effects,
    pub direct_calls: Vec<String>,
}

/// 整段程序的静态效果报告。
#[derive(Clone, Debug, Default)]
pub struct EffectReport {
    pub program: Effects,
    pub functions: BTreeMap<String, FunctionEffect>,
    pub statement_count: usize,
    pub pure_functions: Vec<String>,
    pub external_builtins: BTreeSet<String>,
    pub function_calls: BTreeMap<String, Vec<String>>,
}

impl EffectReport {
    /// 某函数是否是保守意义上的纯函数（允许局部绑定和算术）。
    pub fn is_pure(&self, name: &str) -> bool {
        self.functions
            .get(name)
            .map(|f| f.effects.side_effect_free())
            .unwrap_or(false)
    }

    /// 某函数是否可以安全删除调用（无外部效果且不会失败）。
    pub fn is_total(&self, name: &str) -> bool {
        self.functions
            .get(name)
            .map(|f| f.effects.total())
            .unwrap_or(false)
    }

    /// 保守估计单个表达式的效果（供 DCE/CSE 等优化使用）。
    /// 未知调用、未证明纯的函数以及所有可能失败的操作都会保留效果。
    pub fn expr_effects(&self, expr: &Expr) -> Effects {
        let mut e = Effects::NONE;
        match expr {
            Expr::Number(v, _) => {
                // 最小预算为 64 位；超过该边界的字面量可能触发运行期数值大小限制。
                if v.bit_len() > 64 { e |= Effects(MAY_FAIL); }
            }
            Expr::String(_, _) | Expr::Var(_, _) => {}
            Expr::Array(items, _) => {
                e |= Effects(MAY_FAIL);
                for item in items { e |= self.expr_effects(item); }
            }
            Expr::Struct { fields, .. } => {
                e |= Effects(MAY_FAIL);
                for (_, v) in fields { e |= self.expr_effects(v); }
            }
            Expr::Kappa(_) | Expr::Field(_, _) | Expr::Mu(_, _)
            | Expr::MassFactor(_, _) | Expr::Rci(_, _) | Expr::Cost(_) | Expr::Steps(_) => {
                e |= Effects(STATE_READ | MAY_FAIL);
            }
            Expr::Energy { .. } | Expr::Progress { .. } => {
                e |= Effects(STATE_READ | MAY_FAIL);
            }
            Expr::Index { target, index, .. } => {
                e |= self.expr_effects(target) | self.expr_effects(index) | Effects(MAY_FAIL);
            }
            Expr::FieldAccess { target, .. } => {
                e |= self.expr_effects(target) | Effects(MAY_FAIL);
            }
            Expr::Neg(inner, _) => {
                e |= self.expr_effects(inner) | Effects(MAY_FAIL);
            }
            Expr::Binary { left, right, .. } => {
                e |= self.expr_effects(left) | self.expr_effects(right) | Effects(MAY_FAIL);
            }
            Expr::Call { name, args, .. } => {
                for a in args { e |= self.expr_effects(a); }
                if let Some(f) = self.functions.get(name) {
                    // 调用本身可能触发调用深度/步数/值大小等资源限制，不能视为 total。
                    e |= f.effects | Effects(MAY_FAIL);
                } else if crate::goal::is_builtin(name) {
                    e |= Effects(PERSIST | STATE_READ | IO | MAY_FAIL);
                } else if crate::hw::is_builtin(name) {
                    e |= Effects(HARDWARE | STATE_READ | IO | MAY_FAIL);
                } else if io_builtin(name) {
                    e |= Effects(STATE_READ | IO | MAY_FAIL);
                } else if crate::analyzer::is_builtin(name) {
                    e |= Effects(MAY_FAIL);
                } else {
                    e |= Effects(EXTERNAL | MAY_FAIL);
                }
            }
        }
        e
    }

    /// 表达式是否可安全删除/复制（无外部可观察效果且不会失败）。
    pub fn expr_total(&self, expr: &Expr) -> bool {
        self.expr_effects(expr).total()
    }
}

/// 明确会触碰进程外部状态的内建函数。
fn io_builtin(name: &str) -> bool {
    matches!(
        name,
        "read_file"
            | "write_file"
            | "file_exists"
            | "env"
            | "cache_get"
            | "cache_put"
            | "cache_get_many"
            | "fn_cache_blocks"
            | "fn_cache_save"
            | "parallel_call"
    )
}

/// 顶层代码/函数体直接使用到的内建调用。
struct Direct {
    effects: Effects,
    calls: Vec<String>,
    builtins: BTreeSet<String>,
}

fn add_call(name: &str, out: &mut Direct) {
    out.builtins.insert(name.to_string());
    if crate::goal::is_builtin(name) {
        out.effects |= Effects(PERSIST | STATE_READ | IO | MAY_FAIL);
    } else if crate::hw::is_builtin(name) {
        out.effects |= Effects(HARDWARE | STATE_READ | IO | MAY_FAIL);
    } else if io_builtin(name) {
        out.effects |= Effects(STATE_READ | IO | MAY_FAIL);
    } else {
        // 纯数学/数据内建没有外部状态写，但仍可能因类型、定义域或资源限制失败。
        out.effects |= Effects(MAY_FAIL);
    }
}

fn expr_effects(expr: &Expr, out: &mut Direct) {
    match expr {
        Expr::Number(_, _) | Expr::String(_, _) | Expr::Var(_, _) => {}
        Expr::Array(items, _) => {
            for e in items {
                expr_effects(e, out);
            }
        }
        Expr::Struct { fields, .. } => {
            for (_, e) in fields {
                expr_effects(e, out);
            }
        }
        Expr::Kappa(_) | Expr::Field(_, _) | Expr::Mu(_, _)
        | Expr::MassFactor(_, _) | Expr::Rci(_, _) | Expr::Cost(_) | Expr::Steps(_) => {
            out.effects |= Effects(STATE_READ | MAY_FAIL);
        }
        Expr::Energy { .. } | Expr::Progress { .. } => {
            out.effects |= Effects(STATE_READ | MAY_FAIL);
        }
        Expr::Index { target, index, .. } => {
            expr_effects(target, out);
            expr_effects(index, out);
            out.effects |= Effects(MAY_FAIL);
        }
        Expr::FieldAccess { target, .. } => {
            expr_effects(target, out);
            out.effects |= Effects(MAY_FAIL);
        }
        Expr::Neg(inner, _) => {
            expr_effects(inner, out);
            out.effects |= Effects(MAY_FAIL);
        }
        Expr::Binary { left, right, .. } => {
            expr_effects(left, out);
            expr_effects(right, out);
            out.effects |= Effects(MAY_FAIL);
        }
        Expr::Call { name, args, .. } => {
            for a in args {
                expr_effects(a, out);
            }
            out.calls.push(name.clone());
            add_call(name, out);
        }
    }
}

fn bool_effects(cond: &BoolExpr, out: &mut Direct) {
    match cond {
        BoolExpr::Compare { left, right, .. } => {
            expr_effects(left, out);
            expr_effects(right, out);
            out.effects |= Effects(MAY_FAIL);
        }
        BoolExpr::Truthy { expr, .. } => expr_effects(expr, out),
        BoolExpr::Not(inner, _) => bool_effects(inner, out),
        BoolExpr::And(a, b, _) | BoolExpr::Or(a, b, _) => {
            bool_effects(a, out);
            bool_effects(b, out);
        }
    }
}

fn stmt_effects(st: &Stmt, out: &mut Direct, stats: &mut usize, fn_defs: &BTreeSet<String>) {
    *stats += 1;
    match st {
        Stmt::FieldDecl { .. }
        | Stmt::RegionDecl { .. }
        | Stmt::SnapshotDecl { .. }
        | Stmt::MuDecl { .. }
        | Stmt::ParamDecl { .. } => {
            out.effects |= Effects(STATE_WRITE | MAY_FAIL);
        }
        Stmt::PhaseDecl { expr, direction, .. } => {
            expr_effects(expr, out);
            if let Some(d) = direction {
                expr_effects(d, out);
            }
            out.effects |= Effects(STATE_WRITE);
        }
        Stmt::ShiftPhase { delta, .. } => {
            expr_effects(delta, out);
            out.effects |= Effects(STATE_READ | STATE_WRITE | MAY_FAIL);
        }
        Stmt::Flatten { .. } | Stmt::UpdateMu { .. } => {
            out.effects |= Effects(STATE_READ | STATE_WRITE | MAY_FAIL);
        }
        Stmt::Let { expr, .. } => {
            expr_effects(expr, out);
        }
        Stmt::Set { expr, .. } => {
            expr_effects(expr, out);
            out.effects |= Effects(STATE_WRITE);
        }
        Stmt::SetField { expr, .. } => {
            expr_effects(expr, out);
            out.effects |= Effects(STATE_WRITE | MAY_FAIL);
        }
        Stmt::Print { expr, .. } => {
            expr_effects(expr, out);
            out.effects |= Effects(IO | MAY_FAIL);
        }
        Stmt::Assert { cond, .. } => {
            bool_effects(cond, out);
            out.effects |= Effects(ASSERT | MAY_FAIL);
        }
        Stmt::AssertField { .. } => {
            out.effects |= Effects(ASSERT | MAY_FAIL);
        }
        Stmt::Repeat { body, .. } => {
            out.effects |= Effects(MAY_FAIL);
            for child in body {
                stmt_effects(child, out, stats, fn_defs);
            }
        }
        Stmt::For { start, end, body, .. } => {
            expr_effects(start, out);
            expr_effects(end, out);
            out.effects |= Effects(MAY_FAIL);
            for child in body {
                stmt_effects(child, out, stats, fn_defs);
            }
        }
        Stmt::ForEach { iterable, body, .. } => {
            expr_effects(iterable, out);
            out.effects |= Effects(MAY_FAIL);
            for child in body {
                stmt_effects(child, out, stats, fn_defs);
            }
        }
        Stmt::If { cond, then_body, else_body, .. } => {
            bool_effects(cond, out);
            for child in then_body {
                stmt_effects(child, out, stats, fn_defs);
            }
            for child in else_body {
                stmt_effects(child, out, stats, fn_defs);
            }
        }
        Stmt::While { cond, body, .. } => {
            bool_effects(cond, out);
            for child in body {
                stmt_effects(child, out, stats, fn_defs);
            }
        }
        Stmt::Break { .. } | Stmt::Continue { .. } => {}
        Stmt::Return { expr, .. } => {
            expr_effects(expr, out);
        }
        Stmt::Module { body, .. } => {
            for child in body {
                stmt_effects(child, out, stats, fn_defs);
            }
        }
        Stmt::Export { inner, .. } => {
            stmt_effects(inner, out, stats, fn_defs);
        }
        Stmt::Import { .. } | Stmt::Use { .. } => {
            out.effects |= Effects(EXTERNAL);
        }
        Stmt::FnDef(f) => {
            // 函数体本身不随定义执行；只在 `functions` 中记录。
            let _ = (f, fn_defs);
        }
    }
}

/// 计算程序与所有函数的保守效果摘要（模块需先展开或由本函数遍历）。
pub fn analyze_program(program: &[Stmt]) -> EffectReport {
    // 先收集函数体摘要：函数名以顶层/模块内名称为准，调用图在下方统一传播。
    let mut raw: BTreeMap<String, Direct> = BTreeMap::new();
    let mut stats = 0usize;
    let mut fn_defs = BTreeSet::new();

    fn collect_defs(stmts: &[Stmt], out: &mut BTreeSet<String>) {
        for st in stmts {
            match st {
                Stmt::FnDef(f) => {
                    out.insert(f.name.clone());
                }
                Stmt::Module { body, .. } => collect_defs(body, out),
                Stmt::Export { inner, .. } => collect_defs(std::slice::from_ref(inner.as_ref()), out),
                _ => {}
            }
        }
    }
    collect_defs(program, &mut fn_defs);

    fn walk_defs(
        stmts: &[Stmt],
        raw: &mut BTreeMap<String, Direct>,
        stats: &mut usize,
        fn_defs: &BTreeSet<String>,
    ) {
        for st in stmts {
            match st {
                Stmt::FnDef(f) => {
                    let mut d = Direct {
                        effects: Effects::NONE,
                        calls: Vec::new(),
                        builtins: BTreeSet::new(),
                    };
                    for child in &f.body {
                        stmt_effects(child, &mut d, stats, fn_defs);
                    }
                    d.calls.sort();
                    d.calls.dedup();
                    raw.insert(f.name.clone(), d);
                }
                Stmt::Module { body, .. } => walk_defs(body, raw, stats, fn_defs),
                Stmt::Export { inner, .. } => {
                    walk_defs(std::slice::from_ref(inner.as_ref()), raw, stats, fn_defs);
                }
                _ => {}
            }
        }
    }
    walk_defs(program, &mut raw, &mut stats, &fn_defs);

    let mut top = Direct {
        effects: Effects::NONE,
        calls: Vec::new(),
        builtins: BTreeSet::new(),
    };
    fn walk_top(stmts: &[Stmt], top: &mut Direct, stats: &mut usize, fn_defs: &BTreeSet<String>) {
        for st in stmts {
            match st {
                Stmt::FnDef(_) => {}
                Stmt::Module { body, .. } => walk_top(body, top, stats, fn_defs),
                Stmt::Export { inner, .. } => {
                    walk_top(std::slice::from_ref(inner.as_ref()), top, stats, fn_defs);
                }
                other => stmt_effects(other, top, stats, fn_defs),
            }
        }
    }
    walk_top(program, &mut top, &mut stats, &fn_defs);

    // 收集每个函数直接调用的用户函数；未知调用按外部效果处理。
    let mut summaries: BTreeMap<String, Effects> = raw
        .iter()
        .map(|(name, d)| (name.clone(), d.effects))
        .collect();
    let mut external_builtins = top.builtins.clone();
    for d in raw.values() {
        external_builtins.extend(d.builtins.iter().cloned());
    }
    // 实际上是用户函数的调用名不是内建；保留未知调用为 EXTERNAL。
    let defined_names: std::collections::BTreeSet<String> = raw.keys().cloned().collect();
    for (name, d) in &mut raw {
        let unknowns: Vec<String> = d
            .calls
            .iter()
            .filter(|c| !defined_names.contains(*c) && !crate::analyzer::is_builtin(c))
            .cloned()
            .collect();
        if !unknowns.is_empty() {
            d.effects |= Effects(EXTERNAL | MAY_FAIL);
        }
        summaries.insert(name.clone(), d.effects);
    }
    for _ in 0..(raw.len() + 2) {
        let mut changed = false;
        let snapshot = summaries.clone();
        for (name, d) in &raw {
            let mut eff = d.effects;
            for callee in &d.calls {
                if let Some(e) = snapshot.get(callee) {
                    eff |= *e;
                }
            }
            if summaries.get(name).copied() != Some(eff) {
                summaries.insert(name.clone(), eff);
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    let mut program_effects = top.effects;
    for callee in &top.calls {
        if let Some(e) = summaries.get(callee) {
            program_effects |= *e;
        } else if !crate::analyzer::is_builtin(callee) {
            program_effects |= Effects(EXTERNAL | MAY_FAIL);
        }
    }

    let mut functions = BTreeMap::new();
    let mut pure_functions = Vec::new();
    let mut function_calls = BTreeMap::new();
    for (name, d) in &raw {
        let eff = summaries.get(name).copied().unwrap_or(d.effects);
        if eff.side_effect_free() {
            pure_functions.push(name.clone());
        }
        function_calls.insert(name.clone(), d.calls.clone());
        functions.insert(
            name.clone(),
            FunctionEffect {
                name: name.clone(),
                effects: eff,
                direct_calls: d.calls.clone(),
            },
        );
    }
    EffectReport {
        program: program_effects,
        functions,
        statement_count: stats,
        pure_functions,
        external_builtins,
        function_calls,
    }
}
