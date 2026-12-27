//! 编译期常量折叠：把 P-NP 精确代数（Walsh / NOR 因子化谱、ZMod 相位、
//! 有限格点质量、全息分支势）与四力规范扇区查询在编译期求值。
//!
//! 只折叠「纯函数 + 常量参数」且求值成功的调用：
//! - 求值失败（如除零、域错误、越界）时保留原表达式，绝不吞掉运行期错误；
//! - 结果只折叠为可重新渲染的源码形态（实数 / 实数数组 / 字符串），
//!   复数、张量、结构体保持为调用表达式；
//! - 折叠后条件变成常量，随后的 Luck-ASM 窥孔优化器会把常量 `JZ`/`JNZ`
//!   化为直接跳转或删除，从而消掉死分支。

use crate::ast::*;
use crate::fraction::Fraction;
use crate::value::Value;

/// 折叠结果数组的字面量长度上限。
const MAX_FOLD_ARRAY_LEN: usize = 4096;
/// 折叠结果数值的位长上限（防止把巨大中间常量写成源码字面量）。
const MAX_FOLD_BITS: usize = 16_384;

/// 只折叠已知纯函数的固定元数内建：P-NP 数学层与四力规范扇区层。
fn foldable_builtin(name: &str) -> bool {
    crate::pnp_math::is_builtin(name)
        || crate::sectors::is_builtin(name)
        || crate::hull::foldable_scalar(name)
}

/// 对整段程序做常量折叠（保持原有控制流与作用域结构）。
pub fn fold_program(program: &[Stmt]) -> Vec<Stmt> {
    fold_block(program)
}

fn fold_block(stmts: &[Stmt]) -> Vec<Stmt> {
    let mut out = Vec::with_capacity(stmts.len());
    for st in stmts {
        // 纯常量条件分支：条件求值本身不依赖状态且不会报错时才消去未选分支。
        // 被选中分支仍递归折叠，副作用语句原样保留。
        if let Stmt::If { cond, then_body, else_body, .. } = st {
            if let Some(selected) = const_bool(cond) {
                let chosen = if selected { then_body } else { else_body };
                out.extend(fold_block(chosen));
                continue;
            }
        }
        if let Some(folded) = fold_stmt(st) {
            out.push(folded);
        }
    }
    out
}

/// 折叠单个语句；`None` 表示该语句在编译期被消去（`repeat 0`、`while false`）。
fn fold_stmt(st: &Stmt) -> Option<Stmt> {
    Some(match st {
        Stmt::FieldDecl { .. }
        | Stmt::RegionDecl { .. }
        | Stmt::SnapshotDecl { .. }
        | Stmt::MuDecl { .. }
        | Stmt::ParamDecl { .. }
        | Stmt::AssertField { .. }
        | Stmt::Break { .. }
        | Stmt::Continue { .. }
        | Stmt::Import { .. }
        | Stmt::Use { .. } => st.clone(),
        Stmt::PhaseDecl {
            name,
            expr,
            direction,
            line,
        } => Stmt::PhaseDecl {
            name: name.clone(),
            expr: fold_expr(expr),
            direction: direction.as_ref().map(fold_expr),
            line: *line,
        },
        Stmt::ShiftPhase { name, delta, line } => Stmt::ShiftPhase {
            name: name.clone(),
            delta: fold_expr(delta),
            line: *line,
        },
        Stmt::Flatten { .. } | Stmt::UpdateMu { .. } => st.clone(),
        Stmt::Let { name, expr, line } => Stmt::Let {
            name: name.clone(),
            expr: fold_expr(expr),
            line: *line,
        },
        Stmt::Set { name, expr, line } => Stmt::Set {
            name: name.clone(),
            expr: fold_expr(expr),
            line: *line,
        },
        Stmt::SetField { name, expr, line } => Stmt::SetField {
            name: name.clone(),
            expr: fold_expr(expr),
            line: *line,
        },
        Stmt::Print { expr, line } => {
            // `print` 会把表达式源码文本作为输出标签（`<expr> = <value>`），
            // 折叠会改变用户可见输出，因此保持 print 的参数原样。
            let _ = expr;
            Stmt::Print { expr: expr.clone(), line: *line }
        }
        Stmt::Assert { cond, line } => Stmt::Assert {
            cond: fold_bool(cond),
            line: *line,
        },
        Stmt::Repeat { count, body, line } => {
            if *count == 0 {
                return None;
            }
            Stmt::Repeat {
                count: *count,
                body: fold_block(body),
                line: *line,
            }
        }
        Stmt::For {
            var,
            start,
            end,
            inclusive,
            body,
            line,
        } => Stmt::For {
            var: var.clone(),
            start: fold_expr(start),
            end: fold_expr(end),
            inclusive: *inclusive,
            body: fold_block(body),
            line: *line,
        },
        Stmt::ForEach {
            var,
            iterable,
            body,
            line,
        } => Stmt::ForEach {
            var: var.clone(),
            iterable: fold_expr(iterable),
            body: fold_block(body),
            line: *line,
        },
        Stmt::If {
            cond,
            then_body,
            else_body,
            line,
        } => Stmt::If {
            cond: fold_bool(cond),
            then_body: fold_block(then_body),
            else_body: fold_block(else_body),
            line: *line,
        },
        Stmt::While { cond, body, line } => {
            let cond = fold_bool(cond);
            if const_bool(&cond) == Some(false) {
                return None;
            }
            Stmt::While {
                cond,
                body: fold_block(body),
                line: *line,
            }
        }
        Stmt::Return { expr, line } => Stmt::Return {
            expr: fold_expr(expr),
            line: *line,
        },
        Stmt::Module { name, body, line } => Stmt::Module {
            name: name.clone(),
            body: fold_block(body),
            line: *line,
        },
        Stmt::Export { inner, line } => Stmt::Export {
            inner: Box::new(fold_stmt(inner)?),
            line: *line,
        },
        Stmt::FnDef(f) => Stmt::FnDef(Function {
            name: f.name.clone(),
            params: f.params.clone(),
            body: fold_block(&f.body),
            line: f.line,
        }),
    })
}

/// 折叠表达式：若整体是常量则化为字面量，否则递归折叠子表达式。
fn fold_expr(expr: &Expr) -> Expr {
    if let Some(v) = eval_const(expr) {
        if let Some(lit) = value_to_expr(&v, expr.line()) {
            return lit;
        }
    }
    match expr {
        Expr::Number(..)
        | Expr::String(..)
        | Expr::Var(..)
        | Expr::Kappa(..)
        | Expr::Field(..)
        | Expr::Mu(..)
        | Expr::MassFactor(..)
        | Expr::Rci(..)
        | Expr::Energy { .. }
        | Expr::Progress { .. }
        | Expr::Cost(..)
        | Expr::Steps(..) => expr.clone(),
        Expr::Array(items, line) => Expr::Array(items.iter().map(fold_expr).collect(), *line),
        Expr::Struct { name, fields, line } => Expr::Struct {
            name: name.clone(),
            fields: fields
                .iter()
                .map(|(k, v)| (k.clone(), fold_expr(v)))
                .collect(),
            line: *line,
        },
        Expr::Index {
            target,
            index,
            line,
        } => Expr::Index {
            target: Box::new(fold_expr(target)),
            index: Box::new(fold_expr(index)),
            line: *line,
        },
        Expr::FieldAccess {
            target,
            field,
            line,
        } => Expr::FieldAccess {
            target: Box::new(fold_expr(target)),
            field: field.clone(),
            line: *line,
        },
        Expr::Neg(inner, line) => Expr::Neg(Box::new(fold_expr(inner)), *line),
        Expr::Binary {
            op,
            left,
            right,
            line,
        } => Expr::Binary {
            op: *op,
            left: Box::new(fold_expr(left)),
            right: Box::new(fold_expr(right)),
            line: *line,
        },
        Expr::Call { name, args, line } => Expr::Call {
            name: name.clone(),
            args: args.iter().map(fold_expr).collect(),
            line: *line,
        },
    }
}

fn fold_bool(expr: &BoolExpr) -> BoolExpr {
    match expr {
        BoolExpr::Compare {
            left,
            op,
            right,
            line,
        } => BoolExpr::Compare {
            left: fold_expr(left),
            op: *op,
            right: fold_expr(right),
            line: *line,
        },
        BoolExpr::Truthy { expr, line } => BoolExpr::Truthy {
            expr: fold_expr(expr),
            line: *line,
        },
        BoolExpr::Not(inner, line) => BoolExpr::Not(Box::new(fold_bool(inner)), *line),
        BoolExpr::And(a, b, line) => {
            BoolExpr::And(Box::new(fold_bool(a)), Box::new(fold_bool(b)), *line)
        }
        BoolExpr::Or(a, b, line) => {
            BoolExpr::Or(Box::new(fold_bool(a)), Box::new(fold_bool(b)), *line)
        }
    }
}

/// 编译期求值常量条件；`None` 表示条件依赖运行期状态。
fn const_bool(expr: &BoolExpr) -> Option<bool> {
    match expr {
        BoolExpr::Compare {
            left, op, right, ..
        } => {
            let a = eval_const(left)?;
            let b = eval_const(right)?;
            Some(match op {
                CmpOp::Eq => a == b,
                CmpOp::Ne => a != b,
                CmpOp::Lt => crate::ops::order_values(&a, &b).ok()? == std::cmp::Ordering::Less,
                CmpOp::Le => crate::ops::order_values(&a, &b).ok()? != std::cmp::Ordering::Greater,
                CmpOp::Gt => crate::ops::order_values(&a, &b).ok()? == std::cmp::Ordering::Greater,
                CmpOp::Ge => crate::ops::order_values(&a, &b).ok()? != std::cmp::Ordering::Less,
            })
        }
        BoolExpr::Truthy { expr, .. } => {
            let v = eval_const(expr)?;
            Some(v.truthy())
        }
        BoolExpr::Not(inner, _) => Some(!const_bool(inner)?),
        BoolExpr::And(a, b, _) => Some(const_bool(a)? && const_bool(b)?),
        BoolExpr::Or(a, b, _) => Some(const_bool(a)? || const_bool(b)?),
    }
}

/// 在纯常量子集上求值表达式；任何运行期依赖或求值错误都返回 `None`。
fn eval_const(expr: &Expr) -> Option<Value> {
    match expr {
        Expr::Number(v, _) => Some(Value::Number(v.clone())),
        Expr::String(s, _) => Some(Value::string(s.clone())),
        Expr::Array(items, _) => {
            if items.len() > MAX_FOLD_ARRAY_LEN {
                return None;
            }
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                out.push(eval_const(item)?);
            }
            Some(Value::array(out))
        }
        Expr::Neg(inner, _) => {
            let v = eval_const(inner)?;
            crate::ops::neg_value(v).ok()
        }
        Expr::Binary {
            op, left, right, ..
        } => {
            let a = eval_const(left)?;
            let b = eval_const(right)?;
            let res = match op {
                BinOp::Add => crate::ops::add_values(a, b),
                BinOp::Sub => crate::ops::sub_values(a, b),
                BinOp::Mul => crate::ops::mul_values(a, b),
                BinOp::Div => crate::ops::div_values(a, b),
                BinOp::Mod => crate::ops::mod_values(a, b),
                BinOp::Pow => crate::ops::pow_values(a, b),
            };
            res.ok()
        }
        Expr::Call { name, args, .. } => {
            if !foldable_builtin(name) {
                return None;
            }
            let mut vals = Vec::with_capacity(args.len());
            for arg in args {
                vals.push(eval_const(arg)?);
            }
            crate::ops::call_builtin(name, vals).ok()
        }
        _ => None,
    }
}

/// 把编译期值转回可渲染的源码表达式；不支持的形态返回 `None`（保留原调用）。
fn value_to_expr(v: &Value, line: usize) -> Option<Expr> {
    match v {
        Value::Number(n) => {
            if !n.is_real() || !n.is_finite() || n.is_nan() || n.bit_len() > MAX_FOLD_BITS {
                return None;
            }
            Some(Expr::Number(n.clone(), line))
        }
        Value::String(s) => Some(Expr::String(s.as_str().to_string(), line)),
        Value::Array(items) => {
            if items.len() > MAX_FOLD_ARRAY_LEN {
                return None;
            }
            let mut out = Vec::with_capacity(items.len());
            for item in items.iter() {
                out.push(value_to_expr(item, line)?);
            }
            Some(Expr::Array(out, line))
        }
        _ => None,
    }
}

/// 供测试与调用方检查常量求值能力（不依赖 AST 渲染）。
pub fn fold_constant_builtin(name: &str, args: &[Value]) -> Option<Fraction> {
    if !foldable_builtin(name) {
        return None;
    }
    match crate::ops::call_builtin(name, args.to_vec()).ok()? {
        Value::Number(n) if n.is_real() => Some(n),
        _ => None,
    }
}
