use crate::fraction::Fraction;

#[derive(Clone, Debug)]
pub struct UseItem {
    pub path: Vec<String>,
    pub alias: Option<String>,
    /// `use path.*` 通配导入：导入目标模块全部可见成员。
    pub glob: bool,
}

#[derive(Clone, Debug)]
pub struct Function {
    pub name: String,
    pub params: Vec<String>,
    pub body: Vec<Stmt>,
    pub line: usize,
}

#[derive(Clone, Debug)]
pub enum Stmt {
    FieldDecl { name: String, values: Vec<Fraction>, line: usize },
    RegionDecl { name: String, indices: Vec<usize>, line: usize },
    SnapshotDecl { name: String, source: String, line: usize },
    MuDecl { name: String, value: Fraction, line: usize },
    ParamDecl { name: String, value: Fraction, line: usize },
    PhaseDecl { name: String, expr: Expr, direction: Option<Expr>, line: usize },
    ShiftPhase { name: String, delta: Expr, line: usize },
    Flatten { region: String, field_name: Option<String>, line: usize },
    UpdateMu { mu: String, region: String, snapshot: String, field_name: Option<String>, line: usize },
    Let { name: String, expr: Expr, line: usize },
    Set { name: String, expr: Expr, line: usize },
    SetField { name: String, expr: Expr, line: usize },
    Print { expr: Expr, line: usize },
    Assert { cond: BoolExpr, line: usize },
    AssertField { name: String, op: String, values: Vec<Fraction>, line: usize },
    Repeat { count: usize, body: Vec<Stmt>, line: usize },
    For { var: String, start: Expr, end: Expr, inclusive: bool, body: Vec<Stmt>, line: usize },
    If { cond: BoolExpr, then_body: Vec<Stmt>, else_body: Vec<Stmt>, line: usize },
    While { cond: BoolExpr, body: Vec<Stmt>, line: usize },
    Break { line: usize },
    Continue { line: usize },
    Return { expr: Expr, line: usize },
    ForEach { var: String, iterable: Expr, body: Vec<Stmt>, line: usize },
    Module { name: String, body: Vec<Stmt>, line: usize },
    Import { path: String, line: usize },
    /// `use path [as alias]`；一个语句可携带分组导入展开后的多个条目。
    Use { items: Vec<UseItem>, line: usize },
    /// `pub <声明>`；模块展开时解释可见性，不再传给后端。
    Export { inner: Box<Stmt>, line: usize },
    FnDef(Function),
}

impl Stmt {
    pub fn line(&self) -> usize {
        match self {
            Stmt::FieldDecl { line, .. }
            | Stmt::RegionDecl { line, .. }
            | Stmt::SnapshotDecl { line, .. }
            | Stmt::MuDecl { line, .. }
            | Stmt::ParamDecl { line, .. }
            | Stmt::PhaseDecl { line, .. }
            | Stmt::ShiftPhase { line, .. }
            | Stmt::Flatten { line, .. }
            | Stmt::UpdateMu { line, .. }
            | Stmt::Let { line, .. }
            | Stmt::Set { line, .. }
            | Stmt::SetField { line, .. }
            | Stmt::Print { line, .. }
            | Stmt::Assert { line, .. }
            | Stmt::AssertField { line, .. }
            | Stmt::Repeat { line, .. }
            | Stmt::For { line, .. }
            | Stmt::ForEach { line, .. }
            | Stmt::If { line, .. }
            | Stmt::While { line, .. }
            | Stmt::Break { line }
            | Stmt::Continue { line }
            | Stmt::Return { line, .. }
            | Stmt::Module { line, .. }
            | Stmt::Import { line, .. }
            | Stmt::Use { line, .. }
            | Stmt::Export { line, .. } => *line,
            Stmt::FnDef(f) => f.line,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Pow,
}

impl BinOp {
    pub fn symbol(self) -> &'static str {
        match self {
            BinOp::Add => "+",
            BinOp::Sub => "-",
            BinOp::Mul => "*",
            BinOp::Div => "/",
            BinOp::Mod => "%",
            BinOp::Pow => "**",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CmpOp {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

impl CmpOp {
    pub fn symbol(self) -> &'static str {
        match self {
            CmpOp::Eq => "==",
            CmpOp::Ne => "!=",
            CmpOp::Lt => "<",
            CmpOp::Le => "<=",
            CmpOp::Gt => ">",
            CmpOp::Ge => ">=",
        }
    }
}

#[derive(Clone, Debug)]
pub enum Expr {
    Number(Fraction, usize),
    String(String, usize),
    Array(Vec<Expr>, usize),
    Struct { name: String, fields: Vec<(String, Expr)>, line: usize },
    Var(String, usize),
    Kappa(usize),
    Field(String, usize),
    Mu(String, usize),
    MassFactor(String, usize),
    Rci(String, usize),
    Energy { region: String, field_name: Option<String>, line: usize },
    Progress { region: String, source: String, field_name: Option<String>, line: usize },
    Cost(usize),
    Steps(usize),
    Index { target: Box<Expr>, index: Box<Expr>, line: usize },
    FieldAccess { target: Box<Expr>, field: String, line: usize },
    Neg(Box<Expr>, usize),
    Binary { op: BinOp, left: Box<Expr>, right: Box<Expr>, line: usize },
    Call { name: String, args: Vec<Expr>, line: usize },
}

impl Expr {
    pub fn line(&self) -> usize {
        match self {
            Expr::Number(_, l)
            | Expr::String(_, l)
            | Expr::Array(_, l)
            | Expr::Struct { line: l, .. }
            | Expr::Var(_, l)
            | Expr::Kappa(l)
            | Expr::Field(_, l)
            | Expr::Mu(_, l)
            | Expr::MassFactor(_, l)
            | Expr::Rci(_, l)
            | Expr::Energy { line: l, .. }
            | Expr::Progress { line: l, .. }
            | Expr::Cost(l)
            | Expr::Steps(l)
            | Expr::Index { line: l, .. }
            | Expr::FieldAccess { line: l, .. }
            | Expr::Neg(_, l)
            | Expr::Binary { line: l, .. }
            | Expr::Call { line: l, .. } => *l,
        }
    }
}

#[derive(Clone, Debug)]
pub enum BoolExpr {
    Compare { left: Expr, op: CmpOp, right: Expr, line: usize },
    Truthy { expr: Expr, line: usize },
    Not(Box<BoolExpr>, usize),
    And(Box<BoolExpr>, Box<BoolExpr>, usize),
    Or(Box<BoolExpr>, Box<BoolExpr>, usize),
}

impl BoolExpr {
    pub fn line(&self) -> usize {
        match self {
            BoolExpr::Compare { line, .. }
            | BoolExpr::Truthy { line, .. }
            | BoolExpr::Not(_, line)
            | BoolExpr::And(_, _, line)
            | BoolExpr::Or(_, _, line) => *line,
        }
    }
}

pub fn fmt_field(values: &[Fraction]) -> String {
    let parts: Vec<String> = values.iter().map(|v| v.display_exact()).collect();
    format!("[{}]", parts.join(", "))
}

pub fn render_expr(expr: &Expr) -> String {
    match expr {
        Expr::Number(v, _) => v.render_literal(),
        Expr::String(s, _) => format!("{:?}", s),
        Expr::Array(items, _) => {
            let rendered: Vec<String> = items.iter().map(render_expr).collect();
            format!("[{}]", rendered.join(", "))
        }
        Expr::Struct { name, fields, .. } => {
            let rendered: Vec<String> = fields
                .iter()
                .map(|(k, v)| format!("{k}: {}", render_expr(v)))
                .collect();
            format!("{name} {{ {} }}", rendered.join(", "))
        }
        Expr::Var(name, _) => name.clone(),
        Expr::Kappa(_) => "kappa".to_string(),
        Expr::Field(name, _) => format!("field {name}"),
        Expr::Mu(name, _) => format!("mu {name}"),
        Expr::MassFactor(name, _) => format!("massfactor {name}"),
        Expr::Rci(name, _) => format!("rci {name}"),
        Expr::Energy { region, field_name, .. } => {
            let suffix = field_name.as_ref().map(|f| format!(" on {f}")).unwrap_or_default();
            format!("energy {region}{suffix}")
        }
        Expr::Progress { region, source, field_name, .. } => {
            let suffix = field_name.as_ref().map(|f| format!(" on {f}")).unwrap_or_default();
            format!("progress {region} from {source}{suffix}")
        }
        Expr::Cost(_) => "cost".to_string(),
        Expr::Steps(_) => "steps".to_string(),
        Expr::Index { target, index, .. } => format!("{}[{}]", render_expr(target), render_expr(index)),
        Expr::FieldAccess { target, field, .. } => format!("{}.{field}", render_expr(target)),
        Expr::Neg(inner, _) => format!("-{}", render_expr(inner)),
        Expr::Binary { op, left, right, .. } => {
            format!("({} {} {})", render_expr(left), op.symbol(), render_expr(right))
        }
        Expr::Call { name, args, .. } => {
            let rendered: Vec<String> = args.iter().map(render_expr).collect();
            format!("{name}({})", rendered.join(", "))
        }
    }
}

pub fn render_bool(expr: &BoolExpr) -> String {
    match expr {
        BoolExpr::Compare { left, op, right, .. } => {
            format!("{} {} {}", render_expr(left), op.symbol(), render_expr(right))
        }
        BoolExpr::Truthy { expr, .. } => render_expr(expr),
        BoolExpr::Not(inner, _) => format!("not ({})", render_bool(inner)),
        BoolExpr::And(a, b, _) => format!("({}) and ({})", render_bool(a), render_bool(b)),
        BoolExpr::Or(a, b, _) => format!("({}) or ({})", render_bool(a), render_bool(b)),
    }
}

pub fn render_region(indices: &[usize]) -> String {
    let parts: Vec<String> = indices.iter().map(|i| i.to_string()).collect();
    format!("{{{}}}", parts.join(", "))
}

pub fn render_stmt(st: &Stmt, indent: usize) -> String {
    let pad = " ".repeat(indent);
    match st {
        Stmt::FieldDecl { name, values, .. } => {
            let parts: Vec<String> = values.iter().map(|v| v.display_exact()).collect();
            format!("{pad}field {name} = [{}]", parts.join(", "))
        }
        Stmt::RegionDecl { name, indices, .. } => format!("{pad}region {name} = {}", render_region(indices)),
        Stmt::SnapshotDecl { name, source, .. } => format!("{pad}snapshot {name} = {source}"),
        Stmt::MuDecl { name, value, .. } => format!("{pad}mu {name} = {}", value.display_exact()),
        Stmt::ParamDecl { name, value, .. } => format!("{pad}param {name} = {}", value.display_exact()),
        Stmt::PhaseDecl { name, expr, direction, .. } => {
            let dir = direction
                .as_ref()
                .map(|d| format!(" along {}", render_expr(d)))
                .unwrap_or_default();
            format!("{pad}phase {name} = {}{dir}", render_expr(expr))
        }
        Stmt::ShiftPhase { name, delta, .. } => format!("{pad}shift {name} by {}", render_expr(delta)),
        Stmt::Flatten { region, field_name, .. } => {
            let suffix = field_name.as_ref().map(|f| format!(" on {f}")).unwrap_or_default();
            format!("{pad}flatten {region}{suffix}")
        }
        Stmt::UpdateMu { mu, region, snapshot, field_name, .. } => {
            let suffix = field_name.as_ref().map(|f| format!(" on {f}")).unwrap_or_default();
            format!("{pad}update {mu} using {region} from {snapshot}{suffix}")
        }
        Stmt::Let { name, expr, .. } => format!("{pad}let {name} = {}", render_expr(expr)),
        Stmt::Set { name, expr, .. } => format!("{pad}set {name} = {}", render_expr(expr)),
        Stmt::SetField { name, expr, .. } => format!("{pad}set field {name} = {}", render_expr(expr)),
        Stmt::Print { expr, .. } => format!("{pad}print {}", render_expr(expr)),
        Stmt::Assert { cond, .. } => format!("{pad}assert {}", render_bool(cond)),
        Stmt::AssertField { name, op, values, .. } => {
            let parts: Vec<String> = values.iter().map(|v| v.display_exact()).collect();
            format!("{pad}assert field {name} {op} [{}]", parts.join(", "))
        }
        Stmt::Repeat { count, body, .. } => {
            let mut lines = vec![format!("{pad}repeat {count} {{")];
            for child in body {
                lines.push(render_stmt(child, indent + 2));
            }
            lines.push(format!("{pad}}}"));
            lines.join("\n")
        }
        Stmt::For { var, start, end, inclusive, body, .. } => {
            let range_op = if *inclusive { "..=" } else { ".." };
            let mut lines = vec![format!(
                "{pad}for {var} in {}{range_op}{} {{",
                render_expr(start),
                render_expr(end)
            )];
            for child in body {
                lines.push(render_stmt(child, indent + 2));
            }
            lines.push(format!("{pad}}}"));
            lines.join("\n")
        }
        Stmt::ForEach { var, iterable, body, .. } => {
            let mut lines = vec![format!("{pad}for {var} in {} {{", render_expr(iterable))];
            for child in body {
                lines.push(render_stmt(child, indent + 2));
            }
            lines.push(format!("{pad}}}"));
            lines.join("\n")
        }
        Stmt::If { cond, then_body, else_body, .. } => {
            let mut lines = vec![format!("{pad}if {} {{", render_bool(cond))];
            for child in then_body {
                lines.push(render_stmt(child, indent + 2));
            }
            if else_body.is_empty() {
                lines.push(format!("{pad}}}"));
            } else {
                lines.push(format!("{pad}}} else {{"));
                for child in else_body {
                    lines.push(render_stmt(child, indent + 2));
                }
                lines.push(format!("{pad}}}"));
            }
            lines.join("\n")
        }
        Stmt::While { cond, body, .. } => {
            let mut lines = vec![format!("{pad}while {} {{", render_bool(cond))];
            for child in body {
                lines.push(render_stmt(child, indent + 2));
            }
            lines.push(format!("{pad}}}"));
            lines.join("\n")
        }
        Stmt::Break { .. } => format!("{pad}break"),
        Stmt::Continue { .. } => format!("{pad}continue"),
        Stmt::Return { expr, .. } => format!("{pad}return {}", render_expr(expr)),
        Stmt::Module { name, body, .. } => {
            let mut lines = vec![format!("{pad}module {name} {{")];
            for child in body {
                lines.push(render_stmt(child, indent + 2));
            }
            lines.push(format!("{pad}}}"));
            lines.join("\n")
        }
        Stmt::Import { path, .. } => format!("{pad}import {:?}", path),
        Stmt::Use { items, .. } => {
            let mut lines = Vec::new();
            for item in items {
                let mut line = format!("{pad}use {}", item.path.join("."));
                if item.glob {
                    line.push_str(".*");
                }
                if let Some(alias) = &item.alias {
                    line.push_str(&format!(" as {alias}"));
                }
                lines.push(line);
            }
            lines.join("\n")
        }
        Stmt::Export { inner, .. } => match inner.as_ref() {
            // 分组 `pub use` 展开为多条语句时，每一条都必须保留 `pub`。
            Stmt::Use { items, .. } => items
                .iter()
                .map(|item| {
                    let mut line = format!("{pad}pub use {}", item.path.join("."));
                    if item.glob {
                        line.push_str(".*");
                    }
                    if let Some(alias) = &item.alias {
                        line.push_str(&format!(" as {alias}"));
                    }
                    line
                })
                .collect::<Vec<_>>()
                .join("\n"),
            _ => {
                let rendered = render_stmt(inner, indent);
                match rendered.split_once('\n') {
                    Some((first, rest)) => {
                        let first = first.strip_prefix(&pad).unwrap_or(first);
                        format!("{pad}pub {first}\n{rest}")
                    }
                    None => {
                        let first = rendered.strip_prefix(&pad).unwrap_or(&rendered);
                        format!("{pad}pub {first}")
                    }
                }
            }
        }
        Stmt::FnDef(f) => {
            let params = f.params.join(", ");
            let mut lines = vec![format!("{pad}fn {}({params}) {{", f.name)];
            for child in &f.body {
                lines.push(render_stmt(child, indent + 2));
            }
            lines.push(format!("{pad}}}"));
            lines.join("\n")
        }
    }
}

pub fn render_program(program: &[Stmt]) -> String {
    let mut out = String::new();
    for st in program {
        out.push_str(&render_stmt(st, 0));
        out.push('\n');
    }
    out
}
