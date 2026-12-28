//! Luck App：面向 Web/PWA 的应用层编译器（实验性）。
//!
//! 它复用 Luck 的表达式/函数语法，增加 `app`、`state`、`screen` 与 UI 节点，
//! 生成一个不依赖 npm 的单文件 HTML（内联运行时 JS）。目标是最小可运行闭环：
//! 能写 Todo/笔记类应用、构建成网页，并保留后续 React/Flutter 后端的空间。

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use crate::ast::*;
use crate::fraction::Fraction;
use crate::parser;

thread_local! {
    static APP_FNS: RefCell<BTreeSet<String>> = RefCell::new(BTreeSet::new());
    static APP_COMPONENTS: RefCell<BTreeMap<String, Vec<UiNode>>> = RefCell::new(BTreeMap::new());
}

fn is_app_fn(name: &str) -> bool {
    APP_FNS.with(|fns| fns.borrow().contains(name))
}

#[derive(Clone, Debug)]
pub struct App {
    pub name: String,
    pub states: Vec<(String, Expr)>,
    pub functions: Vec<Function>,
    pub components: Vec<Component>,
    pub screens: Vec<Screen>,
}

#[derive(Clone, Debug)]
pub struct Component {
    pub name: String,
    pub nodes: Vec<UiNode>,
}

#[derive(Clone, Debug)]
pub struct Screen {
    pub name: String,
    pub nodes: Vec<UiNode>,
}

#[derive(Clone, Debug)]
pub struct UiNode {
    pub kind: String,
    pub args: Vec<UiArg>,
    pub children: Vec<UiNode>,
}

#[derive(Clone, Debug)]
pub enum UiArg {
    Str(String),
    Num(f64),
    Ident(String),
}

struct Parser<'a> {
    s: &'a str,
    bytes: &'a [u8],
    i: usize,
}

impl<'a> Parser<'a> {
    fn new(s: &'a str) -> Self {
        Self { s, bytes: s.as_bytes(), i: 0 }
    }

    fn err(&self, msg: impl Into<String>) -> String {
        format!("app parser at byte {}: {}", self.i, msg.into())
    }

    fn skip_ws(&mut self) {
        loop {
            while self.i < self.bytes.len() && self.bytes[self.i].is_ascii_whitespace() {
                self.i += 1;
            }
            if self.i + 1 < self.bytes.len()
                && (self.s[self.i..].starts_with("//") || self.s[self.i..].starts_with("#"))
            {
                while self.i < self.bytes.len() && self.bytes[self.i] != b'\n' {
                    self.i += 1;
                }
            } else {
                break;
            }
        }
    }

    fn peek(&self) -> Option<char> {
        self.s[self.i..].chars().next()
    }

    fn bump(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.i += c.len_utf8();
        Some(c)
    }

    fn expect(&mut self, c: char) -> Result<(), String> {
        self.skip_ws();
        if self.peek() == Some(c) {
            self.bump();
            Ok(())
        } else {
            Err(self.err(format!("expected {c:?}")))
        }
    }

    fn ident(&mut self) -> Result<String, String> {
        self.skip_ws();
        let start = self.i;
        while let Some(c) = self.peek() {
            if c.is_ascii_alphanumeric() || c == '_' {
                self.bump();
            } else {
                break;
            }
        }
        if self.i == start {
            Err(self.err("expected identifier"))
        } else {
            Ok(self.s[start..self.i].to_string())
        }
    }

    fn string(&mut self) -> Result<String, String> {
        self.expect('"')?;
        let mut out = String::new();
        while let Some(c) = self.bump() {
            match c {
                '"' => return Ok(out),
                '\\' => {
                    let e = self.bump().ok_or_else(|| self.err("unterminated escape"))?;
                    out.push(match e {
                        'n' => '\n',
                        't' => '\t',
                        'r' => '\r',
                        '"' => '"',
                        '\\' => '\\',
                        other => other,
                    });
                }
                other => out.push(other),
            }
        }
        Err(self.err("unterminated string"))
    }

    fn number(&mut self) -> Result<f64, String> {
        self.skip_ws();
        let start = self.i;
        while let Some(c) = self.peek() {
            if c.is_ascii_digit() || c == '.' || c == '-' || c == '+' || c == 'e' || c == 'E' {
                self.bump();
            } else {
                break;
            }
        }
        self.s[start..self.i]
            .parse::<f64>()
            .map_err(|_| self.err("invalid number"))
    }

    fn balanced_brace_text(&mut self) -> Result<String, String> {
        self.skip_ws();
        let start = self.i;
        if self.peek() != Some('{') {
            return Err(self.err("expected `{`"));
        }
        let mut depth = 0usize;
        let mut in_str = false;
        let mut escape = false;
        while let Some(c) = self.bump() {
            if in_str {
                if escape {
                    escape = false;
                } else if c == '\\' {
                    escape = true;
                } else if c == '"' {
                    in_str = false;
                }
                continue;
            }
            match c {
                '"' => in_str = true,
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        return Ok(self.s[start..self.i].to_string());
                    }
                }
                '#' => {
                    while let Some(c) = self.peek() {
                        if c == '\n' {
                            break;
                        }
                        self.bump();
                    }
                }
                '/' if self.s[self.i..].starts_with("//") => {
                    while let Some(c) = self.peek() {
                        if c == '\n' {
                            break;
                        }
                        self.bump();
                    }
                }
                _ => {}
            }
        }
        Err(self.err("unterminated `{` block"))
    }

    fn parse_ui_args(&mut self) -> Result<Vec<UiArg>, String> {
        let mut args = Vec::new();
        self.skip_ws();
        if self.peek() == Some(')') {
            self.bump();
            return Ok(args);
        }
        loop {
            self.skip_ws();
            let arg = match self.peek() {
                Some('"') => UiArg::Str(self.string()?),
                Some(c) if c.is_ascii_digit() || c == '-' => UiArg::Num(self.number()?),
                Some(c) if c.is_ascii_alphabetic() || c == '_' => UiArg::Ident(self.ident()?),
                _ => return Err(self.err("expected UI argument")),
            };
            args.push(arg);
            self.skip_ws();
            match self.peek() {
                Some(',') => {
                    self.bump();
                }
                Some(')') => {
                    self.bump();
                    break;
                }
                _ => return Err(self.err("expected `,` or `)` in UI arguments")),
            }
        }
        Ok(args)
    }

    fn parse_ui_nodes(&mut self, stop_at_brace: bool) -> Result<Vec<UiNode>, String> {
        let mut nodes = Vec::new();
        loop {
            self.skip_ws();
            match self.peek() {
                None => break,
                Some('}') if stop_at_brace => {
                    self.bump();
                    break;
                }
                Some('}') => return Err(self.err("unexpected `}` in UI block")),
                _ => {}
            }
            let kind = self.ident()?;
            self.skip_ws();
            let args = if self.peek() == Some('(') {
                self.bump();
                self.parse_ui_args()?
            } else {
                Vec::new()
            };
            self.skip_ws();
            let children = if self.peek() == Some('{') {
                self.bump();
                self.parse_ui_nodes(true)?
            } else {
                Vec::new()
            };
            nodes.push(UiNode { kind, args, children });
        }
        Ok(nodes)
    }

    fn parse_screen(&mut self) -> Result<Screen, String> {
        let name = self.string()?;
        self.expect('{')?;
        let nodes = self.parse_ui_nodes(true)?;
        Ok(Screen { name, nodes })
    }

    fn parse_state(&mut self) -> Result<(String, Expr), String> {
        let name = self.ident()?;
        self.expect('=')?;
        self.skip_ws();
        let start = self.i;
        let mut in_str = false;
        let mut escape = false;
        while let Some(c) = self.peek() {
            if in_str {
                self.bump();
                if escape {
                    escape = false;
                } else if c == '\\' {
                    escape = true;
                } else if c == '"' {
                    in_str = false;
                }
                continue;
            }
            if c == '"' {
                in_str = true;
                self.bump();
            } else if c == '\n' || c == '#' || (c == '/' && self.s[self.i..].starts_with("//")) || c == '}' {
                break;
            } else {
                self.bump();
            }
        }
        let expr_text = self.s[start..self.i].trim().trim_end_matches(';').trim();
        if expr_text.is_empty() {
            return Err(self.err("empty state expression"));
        }
        let src = format!("let {name} = {expr_text}\n");
        let prog = parser::parse_source(&src).map_err(|e| e.to_string())?;
        match prog.into_iter().next() {
            Some(Stmt::Let { name: got, expr, .. }) if got == name => Ok((name, expr)),
            _ => Err(self.err("state expression did not parse as a let binding")),
        }
    }

    fn parse_fn(&mut self) -> Result<Function, String> {
        self.skip_ws();
        let start = self.i;
        // Consume the header up to the opening brace, then use the balanced block.
        while let Some(c) = self.peek() {
            if c == '{' {
                break;
            }
            self.bump();
        }
        let _block = self.balanced_brace_text()?;
        let text = format!("fn {}", self.s[start..self.i].trim());
        let prog = parser::parse_source(&text).map_err(|e| e.to_string())?;
        match prog.into_iter().next() {
            Some(Stmt::FnDef(f)) => Ok(f),
            _ => Err(self.err("function did not parse as fn")),
        }
    }

    fn parse_top(&mut self) -> Result<App, String> {
        self.skip_ws();
        let kw = self.ident()?;
        if kw != "app" {
            return Err(self.err("expected `app`"));
        }
        let name = self.string()?;
        self.expect('{')?;
        let mut states = Vec::new();
        let mut functions = Vec::new();
        let mut components = Vec::new();
        let mut screens = Vec::new();
        loop {
            self.skip_ws();
            match self.peek() {
                None => return Err(self.err("unterminated app block")),
                Some('}') => {
                    self.bump();
                    break;
                }
                _ => {}
            }
            let kw = self.ident()?;
            match kw.as_str() {
                "state" => states.push(self.parse_state()?),
                "fn" => functions.push(self.parse_fn()?),
                "component" => {
                    let name = self.string()?;
                    self.expect('{')?;
                    let nodes = self.parse_ui_nodes(true)?;
                    components.push(Component { name, nodes });
                }
                "screen" => screens.push(self.parse_screen()?),
                other => return Err(self.err(format!("unknown app item {other:?}"))),
            }
        }
        if screens.is_empty() {
            return Err(self.err("app needs at least one screen"));
        }
        Ok(App { name, states, functions, components, screens })
    }
}

pub fn parse_app(source: &str) -> Result<App, String> {
    let mut p = Parser::new(source);
    p.parse_top()
}

pub fn parse_app_file(path: &str) -> Result<App, String> {
    let src = fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    parse_app(&src)
}

pub fn json_string(s: &str) -> String { js_string(s) }

fn js_string(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            other => out.push(other),
        }
    }
    out.push('"');
    out
}

fn js_number(n: &Fraction) -> String {
    if n.is_complex() || !n.is_real() {
        return "0".to_string();
    }
    let v = n.to_f64();
    if v.fract() == 0.0 && v.abs() < 1e15 {
        format!("{}", v as i64)
    } else {
        format!("{v}")
    }
}

fn ui_arg_string(arg: &UiArg) -> Result<String, String> {
    match arg {
        UiArg::Str(s) | UiArg::Ident(s) => Ok(s.clone()),
        UiArg::Num(n) => Ok(format!("{n}")),
    }
}

fn ui_node_js(node: &UiNode) -> Result<String, String> {
    let args = &node.args;
    match node.kind.as_str() {
        "text" => {
            let v = args.first().ok_or("text needs an argument")?;
            let expr = match v {
                UiArg::Str(s) => js_string(s),
                UiArg::Num(n) => format!("{n}"),
                UiArg::Ident(i) => format!("String(typeof {i} !== 'undefined' ? {i} : '')"),
            };
            Ok(format!("__ui.text({expr})"))
        }
        "input" => {
            let id = ui_arg_string(args.first().ok_or("input needs an id")?)?;
            let ph = args.get(1).map(ui_arg_string).transpose()?.unwrap_or_default();
            Ok(format!("__ui.input({}, {})", js_string(&id), js_string(&ph)))
        }
        "button" => {
            let label = ui_arg_string(args.first().ok_or("button needs a label")?)?;
            let handler = ui_arg_string(args.get(1).ok_or("button needs a handler")?)?;
            Ok(format!("__ui.button({}, {})", js_string(&label), js_string(&handler)))
        }
        "list" => {
            let name = ui_arg_string(args.first().ok_or("list needs a state name")?)?;
            Ok(format!("__ui.list({})", js_string(&name)))
        }
        "image" => {
            let url = ui_arg_string(args.first().ok_or("image needs a url")?)?;
            Ok(format!("__ui.image({})", js_string(&url)))
        }
        "column" | "row" => {
            let children: Result<Vec<String>, String> = node.children.iter().map(ui_node_js).collect();
            Ok(format!("__ui.{}([{}])", node.kind, children?.join(", ")))
        }
        "component" => {
            let name = ui_arg_string(args.first().ok_or("component needs a name")?)?;
            let base = APP_COMPONENTS.with(|c| c.borrow().get(&name).cloned())
                .ok_or_else(|| format!("unknown component {name:?}"))?;
            let children: Result<Vec<String>, String> = base.iter().chain(node.children.iter()).map(ui_node_js).collect();
            Ok(format!("__ui.fragment([{}])", children?.join(", ")))
        }
        other => Err(format!("unknown UI node {other:?}")),
    }
}

fn emit_expr(expr: &Expr) -> Result<String, String> {
    Ok(match expr {
        Expr::Number(n, _) => js_number(n),
        Expr::String(s, _) => js_string(s),
        Expr::Array(items, _) => {
            let xs: Result<Vec<String>, String> = items.iter().map(emit_expr).collect();
            format!("[{}]", xs?.join(", "))
        }
        Expr::Struct { fields, .. } => {
            let xs: Result<Vec<String>, String> = fields
                .iter()
                .map(|(k, v)| Ok(format!("{}: {}", js_string(k), emit_expr(v)?)))
                .collect();
            format!("{{{}}}", xs?.join(", "))
        }
        Expr::Var(name, _) => name.clone(),
        Expr::Index { target, index, .. } => {
            format!("({})[{}]", emit_expr(target)?, emit_expr(index)?)
        }
        Expr::FieldAccess { target, field, .. } => {
            format!("({}).{}", emit_expr(target)?, field)
        }
        Expr::Neg(inner, _) => format!("(-{})", emit_expr(inner)?),
        Expr::Binary { op, left, right, .. } => {
            let op = match op {
                BinOp::Add => "+",
                BinOp::Sub => "-",
                BinOp::Mul => "*",
                BinOp::Div => "/",
                BinOp::Mod => "%",
                BinOp::Pow => "**",
            };
            format!("({} {} {})", emit_expr(left)?, op, emit_expr(right)?)
        }
        Expr::Call { name, args, .. } => {
            let xs: Result<Vec<String>, String> = args.iter().map(emit_expr).collect();
            let xs = xs?.join(", ");
            let mapped = match name.as_str() {
                "ui_value" => "__ui.value",
                "ui_clear" => "__ui.clear",
                "navigate" => "__ui.navigate",
                "storage_get" => "__rt.storage_get",
                "storage_set" => "__rt.storage_set",
                "json_parse" => "__rt.json_parse",
                "json_stringify" => "__rt.json_stringify",
                "map_new" => "__rt.map_new",
                "map_get" => "__rt.map_get",
                "map_set" => "__rt.map_set",
                "map_has" => "__rt.map_has",
                "map_delete" => "__rt.map_delete",
                "map_keys" => "__rt.map_keys",
                "map_values" => "__rt.map_values",
                "map_size" => "__rt.map_size",
                "http_get" => "__rt.http_get",
                "http_post" => "__rt.http_post",
                "append" => "__rt.append",
                "len" => "__rt.len",
                "str" | "to_string" => "__rt.str",
                "concat" => "__rt.concat",
                "split_str" => "__rt.split_str",
                "join_str" => "__rt.join_str",
                "range" => "__rt.range",
                "abs" => "Math.abs",
                "floor" => "Math.floor",
                "ceil" => "Math.ceil",
                "round" => "Math.round",
                "sqrt" => "Math.sqrt",
                "min" => "Math.min",
                "max" => "Math.max",
                "print" => "__rt.print",
                _ => name,
            };
            let mut call = format!("{mapped}({xs})");
            if is_app_fn(name) || matches!(name.as_str(), "http_get" | "http_post") {
                call = format!("await {call}");
            }
            call
        }
        // App subset does not expose the field/phase layers.
        Expr::Kappa(_) | Expr::Field(..) | Expr::Mu(..) | Expr::MassFactor(..)
        | Expr::Rci(..) | Expr::Cost(_) | Expr::Steps(_) | Expr::Energy { .. }
        | Expr::Progress { .. } => return Err("app: field/phase expressions are not supported".to_string()),
    })
}

fn emit_bool(expr: &BoolExpr) -> Result<String, String> {
    Ok(match expr {
        BoolExpr::Compare { left, op, right, .. } => {
            let op = match op {
                CmpOp::Eq => "===",
                CmpOp::Ne => "!==",
                CmpOp::Lt => "<",
                CmpOp::Le => "<=",
                CmpOp::Gt => ">",
                CmpOp::Ge => ">=",
            };
            format!("({} {} {})", emit_expr(left)?, op, emit_expr(right)?)
        }
        BoolExpr::Truthy { expr, .. } => format!("Boolean({})", emit_expr(expr)?),
        BoolExpr::Not(inner, _) => format!("(!{})", emit_bool(inner)?),
        BoolExpr::And(a, b, _) => format!("({} && {})", emit_bool(a)?, emit_bool(b)?),
        BoolExpr::Or(a, b, _) => format!("({} || {})", emit_bool(a)?, emit_bool(b)?),
    })
}

fn indent(n: usize) -> String {
    "  ".repeat(n)
}

fn emit_stmts(stmts: &[Stmt], depth: usize, out: &mut String) -> Result<(), String> {
    for st in stmts {
        emit_stmt(st, depth, out)?;
    }
    Ok(())
}

fn emit_stmt(st: &Stmt, depth: usize, out: &mut String) -> Result<(), String> {
    let pad = indent(depth);
    match st {
        Stmt::Let { name, expr, .. } => {
            out.push_str(&format!("{pad}let {name} = {};\n", emit_expr(expr)?));
        }
        Stmt::Set { name, expr, .. } => {
            out.push_str(&format!("{pad}{name} = {};\n", emit_expr(expr)?));
        }
        Stmt::SetField { name, expr, .. } => {
            out.push_str(&format!("{pad}{name} = {};\n", emit_expr(expr)?));
        }
        Stmt::Print { expr, .. } => {
            out.push_str(&format!("{pad}__rt.print({});\n", emit_expr(expr)?));
        }
        Stmt::Assert { cond, .. } => {
            out.push_str(&format!(
                "{pad}if (!({})) throw new Error('assert failed');\n",
                emit_bool(cond)?
            ));
        }
        Stmt::AssertField { .. } => {
            return Err("app: assert field is not supported".to_string());
        }
        Stmt::If { cond, then_body, else_body, .. } => {
            out.push_str(&format!("{pad}if ({}) {{\n", emit_bool(cond)?));
            emit_stmts(then_body, depth + 1, out)?;
            if !else_body.is_empty() {
                out.push_str(&format!("{pad}}} else {{\n"));
                emit_stmts(else_body, depth + 1, out)?;
            }
            out.push_str(&format!("{pad}}}\n"));
        }
        Stmt::While { cond, body, .. } => {
            out.push_str(&format!("{pad}while ({}) {{\n", emit_bool(cond)?));
            emit_stmts(body, depth + 1, out)?;
            out.push_str(&format!("{pad}}}\n"));
        }
        Stmt::Repeat { count, body, .. } => {
            out.push_str(&format!("{pad}for (let __r = 0; __r < {count}; __r++) {{\n"));
            emit_stmts(body, depth + 1, out)?;
            out.push_str(&format!("{pad}}}\n"));
        }
        Stmt::For { var, start, end, inclusive, body, .. } => {
            let cmp = if *inclusive { "<=" } else { "<" };
            out.push_str(&format!(
                "{pad}for (let {var} = {}; {var} {cmp} {}; {var}++) {{\n",
                emit_expr(start)?,
                emit_expr(end)?
            ));
            emit_stmts(body, depth + 1, out)?;
            out.push_str(&format!("{pad}}}\n"));
        }
        Stmt::ForEach { var, iterable, body, .. } => {
            out.push_str(&format!(
                "{pad}for (const {var} of {}) {{\n",
                emit_expr(iterable)?
            ));
            emit_stmts(body, depth + 1, out)?;
            out.push_str(&format!("{pad}}}\n"));
        }
        Stmt::Break { .. } => out.push_str(&format!("{pad}break;\n")),
        Stmt::Continue { .. } => out.push_str(&format!("{pad}continue;\n")),
        Stmt::Return { expr, .. } => {
            out.push_str(&format!("{pad}return {};\n", emit_expr(expr)?));
        }
        Stmt::FnDef(f) => {
            out.push_str(&format!(
                "{pad}async function {}({}) {{\n",
                f.name,
                f.params.join(", ")
            ));
            emit_stmts(&f.body, depth + 1, out)?;
            out.push_str(&format!("{pad}}}\n"));
        }
        Stmt::Module { .. } | Stmt::Import { .. } | Stmt::Use { .. } | Stmt::Export { .. } => {
            return Err("app: modules/imports are not supported in the MVP app parser".to_string());
        }
        other => {
            return Err(format!("app: unsupported statement {other:?}"));
        }
    }
    Ok(())
}

fn runtime_js() -> &'static str {
    r##"
const __inputs = {};
let __route = null;
function __showError(err) {
  const el = document.getElementById("error");
  if (el) {
    el.hidden = false;
    el.textContent = "应用错误：" + (err && err.message ? err.message : String(err));
  }
  console.error(err);
}
const __ui = {
  value(id) { return (__inputs[id] === undefined) ? "" : __inputs[id]; },
  clear(id) { delete __inputs[id]; const el = document.getElementById(id); if (el) el.value = ""; },
  navigate(route) { __go(route); },
  text(s) { return { tag: "p", children: [String(s)] }; },
  input(id, ph) {
    return { tag: "input", attrs: { id, placeholder: ph, "aria-label": ph || id, autocomplete: "off", value: __inputs[id] || "" },
      oninput: (e) => { __inputs[id] = e.target.value; } };
  },
  button(label, handler) {
    return { tag: "button", attrs: { type: "button" }, children: [String(label)],
      onclick: () => {
        try {
          if (handler.startsWith("navigate:")) { __go(handler.slice(9)); return; }
          const f = window[handler];
          if (typeof f !== "function") { __showError(new Error("missing handler: " + handler)); return; }
          const r = f();
          if (r && typeof r.then === "function") r.then(() => __render()).catch(__showError);
          else __render();
        } catch (e) { __showError(e); }
      } };
  },
  list(name) {
    const arr = window[name] || [];
    return { tag: "ul", attrs: { role: "list" }, children: arr.map((x) => ({ tag: "li", children: [String(x)] })) };
  },
  image(src) { return { tag: "img", attrs: { src, alt: "" } }; },
  column(children) { return { tag: "div", attrs: { class: "column" }, children }; },
  row(children) { return { tag: "div", attrs: { class: "row" }, children }; },
  fragment(children) { return { tag: "div", attrs: { class: "fragment" }, children }; },
};
const __rt = {
  print(x) { console.log(x); return 0; },
  append(a, b) { return Array.isArray(a) ? a.concat([b]) : [a, b]; },
  len(x) { return (x == null) ? 0 : x.length; },
  str(x) { return String(x); },
  concat(a, b) { return Array.isArray(a) ? a.concat(b) : String(a) + String(b); },
  split_str(s, sep) { return String(s).split(String(sep)); },
  join_str(a, sep) { return (a || []).map(String).join(String(sep)); },
  range(a, b) { const out = []; for (let i = a; i < b; i++) out.push(i); return out; },
  storage_get(k) { try { const v = localStorage.getItem(String(k)); return v === null ? "" : v; } catch (e) { return ""; } },
  storage_set(k, v) { try { localStorage.setItem(String(k), String(v)); } catch (e) {} return 1; },
  json_parse(s) { return JSON.parse(String(s)); },
  json_stringify(v) { return JSON.stringify(v); },
  map_new() { return Object.create(null); },
  map_get(m, k) { if (!m) return ""; const v = m[String(k)]; return v === undefined ? "" : v; },
  map_set(m, k, v) { if (!m) m = Object.create(null); m[String(k)] = v; return m; },
  map_has(m, k) { return !!m && Object.prototype.hasOwnProperty.call(m, String(k)); },
  map_delete(m, k) { if (m) delete m[String(k)]; return m; },
  map_keys(m) { return m ? Object.keys(m) : []; },
  map_values(m) { return m ? Object.keys(m).map((k) => m[k]) : []; },
  map_size(m) { return m ? Object.keys(m).length : 0; },
  async http_get(url, timeout = 10000) {
    const c = new AbortController();
    const t = setTimeout(() => c.abort(), timeout);
    try {
      const r = await fetch(String(url), { signal: c.signal });
      if (!r.ok) throw new Error("http " + r.status);
      return await r.text();
    } finally { clearTimeout(t); }
  },
  async http_post(url, body, timeout = 10000) {
    const c = new AbortController();
    const t = setTimeout(() => c.abort(), timeout);
    try {
      const r = await fetch(String(url), { method: "POST", headers: { "Content-Type": "application/json" }, body: String(body), signal: c.signal });
      if (!r.ok) throw new Error("http " + r.status);
      return await r.text();
    } finally { clearTimeout(t); }
  },
};
function __mount(node) {
  const el = document.createElement(node.tag || "div");
  if (node.attrs) for (const k in node.attrs) el.setAttribute(k, node.attrs[k]);
  if (node.onclick) el.onclick = node.onclick;
  if (node.oninput) el.oninput = node.oninput;
  if (node.children) for (const c of node.children) {
    if (typeof c === "string") el.appendChild(document.createTextNode(c));
    else el.appendChild(__mount(c));
  }
  return el;
}
function __render() {
  const root = document.getElementById("app");
  if (!root) return;
  root.replaceChildren();
  const names = Object.keys(__screens);
  const key = __route && __screens[__route] ? __route : names[0];
  const nodes = __screens[key]();
  for (const n of nodes) root.appendChild(__mount(n));
}
function __go(route) {
  __route = String(route);
  try { if (window.history && history.pushState) history.pushState({ route: __route }, "", "#" + encodeURIComponent(__route)); } catch (e) {}
  __render();
}
window.addEventListener("popstate", () => {
  let r = "";
  try { r = decodeURIComponent(location.hash.slice(1)); } catch (e) {}
  __route = (r && __screens[r]) ? r : Object.keys(__screens)[0];
  __render();
});
window.__luckNavigate = __ui.navigate;
window.addEventListener("error", (e) => __showError(e.error || e.message));
window.addEventListener("unhandledrejection", (e) => __showError(e.reason));
if (location.protocol === "http:" || location.protocol === "https:") {
  window.addEventListener("load", () => {
    if ("serviceWorker" in navigator) navigator.serviceWorker.register("./sw.js").catch(console.error);
  });
}
"##
}

fn emit_app_js(app: &App) -> Result<String, String> {
    let fns: BTreeSet<String> = app.functions.iter().map(|f| f.name.clone()).collect();
    APP_FNS.with(|slot| *slot.borrow_mut() = fns);
    let comps: BTreeMap<String, Vec<UiNode>> = app.components.iter().map(|c| (c.name.clone(), c.nodes.clone())).collect();
    APP_COMPONENTS.with(|slot| *slot.borrow_mut() = comps);
    let mut out = String::new();
    out.push_str("// generated by luck app build — do not edit by hand\n");
    out.push_str(runtime_js());
    for (name, expr) in &app.states {
        out.push_str(&format!("var {name} = {};\n", emit_expr(expr)?));
    }
    out.push('\n');
    for f in &app.functions {
        emit_stmt(&Stmt::FnDef(f.clone()), 0, &mut out)?;
    }
    out.push_str("\nconst __screens = {\n");
    for screen in &app.screens {
        let nodes: Result<Vec<String>, String> = screen.nodes.iter().map(ui_node_js).collect();
        out.push_str(&format!(
            "  {}: () => [{}],\n",
            js_string(&screen.name),
            nodes?.join(", ")
        ));
    }
    out.push_str("};\n");
    out.push_str(&format!("__route = {};\ntry {{ const __h = decodeURIComponent(location.hash.slice(1)); if (__h && __screens[__h]) __route = __h; }} catch (e) {{}}\n__render();\n", js_string(&app.screens[0].name)));
    Ok(out)
}

const APP_CSS: &str = r#":root { font-family: system-ui, -apple-system, "Segoe UI", sans-serif; }
* { box-sizing: border-box; }
body { margin: 0; background: #f6f7f9; color: #1b1f24; }
#app { max-width: 760px; margin: 0 auto; padding: 24px; }
.column { display: flex; flex-direction: column; gap: 12px; }
.row { display: flex; flex-direction: row; gap: 8px; align-items: center; flex-wrap: wrap; }
.fragment { display: contents; }
input { padding: 8px 10px; font-size: 16px; border: 1px solid #c9ced6; border-radius: 6px; width: 100%; }
button { padding: 8px 14px; font-size: 15px; border: 0; border-radius: 6px; background: #2563eb; color: white; cursor: pointer; }
button:hover { background: #1d4ed8; }
button:focus-visible, input:focus-visible { outline: 3px solid #93c5fd; outline-offset: 2px; }
ul { padding-left: 20px; }
li { margin: 4px 0; }
h1 { font-size: 24px; }
#error { margin: 0 auto; max-width: 760px; padding: 12px 24px; color: #7f1d1d; background: #fee2e2; }
"#;

const SW_JS: &str = r#"const CACHE = "luck-app-v1";
const ASSETS = ["./", "./index.html", "./app.js", "./styles.css", "./manifest.webmanifest", "./icon-192.png", "./icon-512.png"];
self.addEventListener("install", (event) => {
  event.waitUntil(caches.open(CACHE).then((c) => c.addAll(ASSETS)).then(() => self.skipWaiting()));
});
self.addEventListener("activate", (event) => {
  event.waitUntil(caches.keys().then((keys) => Promise.all(keys.filter((k) => k !== CACHE).map((k) => caches.delete(k)))).then(() => self.clients.claim()));
});
self.addEventListener("fetch", (event) => {
  if (event.request.method !== "GET") return;
  event.respondWith(
    fetch(event.request).then((res) => {
      const copy = res.clone();
      caches.open(CACHE).then((c) => c.put(event.request, copy)).catch(() => {});
      return res;
    }).catch(() => caches.match(event.request).then((r) => r || caches.match("./index.html")))
  );
});
"#;

const ICON_192: &[u8] = include_bytes!("../app_assets/icon-192.png");
const ICON_512: &[u8] = include_bytes!("../app_assets/icon-512.png");

fn html_template(app: &App) -> String {
    format!(
        r##"<!doctype html>
<html lang="zh-CN">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta http-equiv="Content-Security-Policy" content="default-src 'self'; script-src 'self'; style-src 'self'; img-src 'self' data: https:; connect-src 'self' https: http:; object-src 'none'; base-uri 'self'; form-action 'self'">
<meta name="theme-color" content="#2563eb">
<title>{}</title>
<link rel="manifest" href="./manifest.webmanifest">
<link rel="stylesheet" href="./styles.css">
</head>
<body>
<div id="error" role="alert" aria-live="assertive" hidden></div>
<main id="app"></main>
<script src="./app.js" defer></script>
</body>
</html>
"##,
        html_escape(&app.name)
    )
}

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn manifest_json(app: &App) -> String {
    format!(
        "{{\n  \"name\": {},\n  \"short_name\": {},\n  \"start_url\": \"./index.html\",\n  \"display\": \"standalone\",\n  \"background_color\": \"#f6f7f9\",\n  \"theme_color\": \"#2563eb\",\n  \"icons\": [\n    {{\"src\": \"./icon-192.png\", \"sizes\": \"192x192\", \"type\": \"image/png\"}},\n    {{\"src\": \"./icon-512.png\", \"sizes\": \"512x512\", \"type\": \"image/png\"}}\n  ]\n}}\n",
        js_string(&app.name),
        js_string(&app.name)
    )
}

fn write_out(dir: &Path, name: &str, bytes: &[u8]) -> Result<(), String> {
    let path = dir.join(name);
    fs::write(&path, bytes).map_err(|e| format!("app: cannot write {}: {e}", path.display()))
}

fn check_nodes(
    nodes: &[UiNode],
    fns: &BTreeSet<String>,
    states: &BTreeSet<String>,
    comps: &BTreeMap<String, Vec<UiNode>>,
    screens: &BTreeSet<String>,
    depth: usize,
) -> Result<(), String> {
    if depth > 32 {
        return Err("app: component recursion too deep".to_string());
    }
    for n in nodes {
        match n.kind.as_str() {
            "button" => {
                let h = n.args.get(1).map(ui_arg_string).transpose()?.unwrap_or_default();
                if let Some(route) = h.strip_prefix("navigate:") {
                    if !screens.contains(route) {
                        return Err(format!("app: navigate target {route:?} is not a screen"));
                    }
                } else if !fns.contains(&h) {
                    return Err(format!("app: button handler {h:?} is not a function"));
                }
            }
            "list" => {
                let name = n.args.first().map(ui_arg_string).transpose()?.unwrap_or_default();
                if !states.contains(&name) {
                    return Err(format!("app: list state {name:?} is not declared"));
                }
            }
            "component" => {
                let name = n.args.first().map(ui_arg_string).transpose()?.unwrap_or_default();
                let Some(body) = comps.get(&name) else {
                    return Err(format!("app: unknown component {name:?}"));
                };
                check_nodes(body, fns, states, comps, screens, depth + 1)?;
            }
            _ => {}
        }
        check_nodes(&n.children, fns, states, comps, screens, depth + 1)?;
    }
    Ok(())
}

pub fn validate_app(app: &App) -> Result<(), String> {
    let mut states = BTreeSet::new();
    for (name, _) in &app.states {
        if !states.insert(name.clone()) {
            return Err(format!("app: duplicate state {name:?}"));
        }
    }
    let mut fns = BTreeSet::new();
    for f in &app.functions {
        if !fns.insert(f.name.clone()) {
            return Err(format!("app: duplicate function {:?}", f.name));
        }
    }
    let mut comps = BTreeMap::new();
    for c in &app.components {
        if comps.insert(c.name.clone(), c.nodes.clone()).is_some() {
            return Err(format!("app: duplicate component {:?}", c.name));
        }
    }
    let mut screens = BTreeSet::new();
    for s in &app.screens {
        if !screens.insert(s.name.clone()) {
            return Err(format!("app: duplicate screen {:?}", s.name));
        }
    }
    for s in &app.screens {
        check_nodes(&s.nodes, &fns, &states, &comps, &screens, 0)?;
    }
    for c in &app.components {
        check_nodes(&c.nodes, &fns, &states, &comps, &screens, 0)?;
    }
    Ok(())
}

pub fn build_app_html(source: &str) -> Result<String, String> {
    let app = parse_app(source)?;
    validate_app(&app)?;
    let _ = emit_app_js(&app)?;
    Ok(html_template(&app))
}

fn write_app(app: &App, out_dir: &str) -> Result<String, String> {
    validate_app(app)?;
    let js = emit_app_js(app)?;
    let dir = Path::new(out_dir);
    fs::create_dir_all(dir).map_err(|e| format!("app: cannot create {}: {e}", dir.display()))?;
    write_out(dir, "index.html", html_template(app).as_bytes())?;
    write_out(dir, "app.js", js.as_bytes())?;
    write_out(dir, "styles.css", APP_CSS.as_bytes())?;
    write_out(dir, "manifest.webmanifest", manifest_json(app).as_bytes())?;
    write_out(dir, "sw.js", SW_JS.as_bytes())?;
    write_out(dir, "icon-192.png", ICON_192)?;
    write_out(dir, "icon-512.png", ICON_512)?;
    Ok(dir.join("index.html").display().to_string())
}

pub fn build_app_file(path: &str, out_dir: &str) -> Result<String, String> {
    let app = parse_app_file(path)?;
    write_app(&app, out_dir)
}

pub fn build_app_file_from_source(source: &str, out_dir: &str) -> Result<String, String> {
    let app = parse_app(source)?;
    write_app(&app, out_dir)
}


// ─── 格式化（`luck app fmt`）───────────────────────────────────────────────

fn fmt_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            other => out.push(other),
        }
    }
    out.push('"');
    out
}

fn fmt_ui_arg(arg: &UiArg) -> String {
    match arg {
        UiArg::Str(s) => fmt_string(s),
        // 数字参数走最短往返表示（1.0 -> "1"），保持格式化幂等。
        UiArg::Num(n) => fmt_number(*n),
        UiArg::Ident(name) => name.clone(),
    }
}

fn fmt_number(n: f64) -> String {
    if n.fract() == 0.0 && n.abs() < 1e15 {
        format!("{}", n as i64)
    } else {
        format!("{}", n)
    }
}

fn fmt_ui_nodes(nodes: &[UiNode], indent: usize, out: &mut String) {
    let pad = " ".repeat(indent);
    for node in nodes {
        let args: Vec<String> = node.args.iter().map(fmt_ui_arg).collect();
        let head = if args.is_empty() {
            format!("{pad}{}", node.kind)
        } else {
            format!("{pad}{}({})", node.kind, args.join(", "))
        };
        if node.children.is_empty() {
            out.push_str(&head);
            out.push('\n');
        } else {
            out.push_str(&head);
            out.push_str(" {\n");
            fmt_ui_nodes(&node.children, indent + 2, out);
            out.push_str(&pad);
            out.push_str("}\n");
        }
    }
}

/// 规范化格式化一个 app：条目顺序为 state → fn → component → screen，
/// 每个条目之间恰好一个空行；结果再解析后格式化保持不变（幂等）。
pub fn format_app(app: &App) -> String {
    let mut blocks: Vec<String> = Vec::new();
    if !app.states.is_empty() {
        let mut s = String::new();
        for (name, expr) in &app.states {
            s.push_str(&format!("  state {name} = {}\n", render_expr(expr)));
        }
        blocks.push(s);
    }
    for f in &app.functions {
        let mut s = String::new();
        s.push_str(&format!("  fn {}({}) {{\n", f.name, f.params.join(", ")));
        for st in &f.body {
            s.push_str(&render_stmt(st, 4));
            s.push('\n');
        }
        s.push_str("  }\n");
        blocks.push(s);
    }
    for c in &app.components {
        let mut s = String::new();
        s.push_str(&format!("  component {} {{\n", fmt_string(&c.name)));
        fmt_ui_nodes(&c.nodes, 4, &mut s);
        s.push_str("  }\n");
        blocks.push(s);
    }
    for sc in &app.screens {
        let mut s = String::new();
        s.push_str(&format!("  screen {} {{\n", fmt_string(&sc.name)));
        fmt_ui_nodes(&sc.nodes, 4, &mut s);
        s.push_str("  }\n");
        blocks.push(s);
    }
    let mut out = format!("app {} {{\n", fmt_string(&app.name));
    for (i, block) in blocks.iter().enumerate() {
        if i > 0 {
            out.push('\n');
        }
        out.push_str(block);
    }
    out.push_str("}\n");
    out
}

pub fn format_app_source(source: &str) -> Result<String, String> {
    let app = parse_app(source)?;
    Ok(format_app(&app))
}

/// 统计源码里的注释行数（`#` 或 `//` 开头的行），用于 `fmt --write` 的保护。
pub fn count_comment_lines(source: &str) -> usize {
    source
        .lines()
        .filter(|line| {
            let t = line.trim_start();
            t.starts_with('#') || t.starts_with("//")
        })
        .count()
}

pub fn app_template(name: &str) -> String {
    format!(
        r#"app "{name}" {{
  state items = ["Learn Luck", "Build an app"]

  fn add() {{
    let v = ui_value("new")
    if v != "" {{
      set items = append(items, v)
      let cleared = ui_clear("new")
    }}
  }}

  fn clear() {{
    set items = []
  }}

  screen "home" {{
    column {{
      text("{name}")
      input("new", "What to do?")
      row {{
        button("Add", "add")
        button("Clear", "clear")
      }}
      list("items")
      button("About", "navigate:about")
    }}
  }}

  screen "about" {{
    column {{
      text("Built with Luck App")
      button("Back", "navigate:home")
    }}
  }}
}}
"#
    )
}
