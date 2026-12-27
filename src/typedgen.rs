//! Typed native backend (experimental): static type inference + unboxed Rust
//! emission for the same subset as `rustgen`. Falls back to `rustgen` on any
//! unresolved type or unsupported construct.
//!
//! Types: Int -> i64, Str -> Arc<Sd> (`LS`), Arr(T) -> Arc<Vec<T>>, Tuple for
//! multi-return builtins (next_token/tokenize_all), Nil -> ().

use std::collections::BTreeMap;

use crate::ast::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ty {
    Int,
    Str,
    Arr(Box<Ty>),
    Tuple(Vec<Ty>),
    Nil,
}

fn ty_str(t: &Ty) -> String {
    match t {
        Ty::Int => "i64".to_string(),
        Ty::Str => "LS".to_string(),
        Ty::Arr(e) => format!("Arc<Vec<{}>>", ty_str(e)),
        Ty::Tuple(ts) => format!(
            "({})",
            ts.iter().map(ty_str).collect::<Vec<_>>().join(", ")
        ),
        Ty::Nil => "()".to_string(),
    }
}

fn ty_default(t: &Ty) -> String {
    match t {
        Ty::Int => "0i64".to_string(),
        Ty::Str => "ls_new()".to_string(),
        Ty::Arr(_) => "Arc::new(Vec::new())".to_string(),
        Ty::Tuple(ts) => format!(
            "({})",
            ts.iter().map(ty_default).collect::<Vec<_>>().join(", ")
        ),
        Ty::Nil => "()".to_string(),
    }
}

#[derive(Clone, Debug)]
struct FuncTy {
    params: Vec<Ty>,
    ret: Ty,
}

#[derive(Clone, Debug)]
struct InferOut {
    globals: BTreeMap<String, Ty>,
    funcs: BTreeMap<String, FuncTy>,
    locals: BTreeMap<String, BTreeMap<String, Ty>>,
    node_ty: std::collections::HashMap<usize, Ty>,
}

#[derive(Clone, Debug)]
enum ITy {
    Var(usize),
    Int,
    Str,
    Arr(Box<ITy>),
    Tuple(Vec<ITy>),
    Nil,
}

struct Infer {
    bind: Vec<Option<ITy>>,
    node_ty: std::collections::HashMap<usize, ITy>,
    globals: BTreeMap<String, ITy>,
    func_params: BTreeMap<String, Vec<ITy>>,
    func_ret: BTreeMap<String, ITy>,
    func_has_ret: BTreeMap<String, bool>,
    locals: BTreeMap<String, BTreeMap<String, ITy>>,
    deferred_len: Vec<(ITy, usize, String)>,
    deferred_index_of: Vec<(ITy, ITy)>,
    deferred_index: Vec<(ITy, ITy, Option<i64>, ITy)>,
}

impl Infer {
    fn new() -> Self {
        Infer {
            bind: Vec::new(),
            node_ty: std::collections::HashMap::new(),
            globals: BTreeMap::new(),
            func_params: BTreeMap::new(),
            func_ret: BTreeMap::new(),
            func_has_ret: BTreeMap::new(),
            locals: BTreeMap::new(),
            deferred_len: Vec::new(),
            deferred_index_of: Vec::new(),
            deferred_index: Vec::new(),
        }
    }
    fn fresh(&mut self) -> ITy {
        self.bind.push(None);
        ITy::Var(self.bind.len() - 1)
    }
    fn walk(&self, t: &ITy) -> ITy {
        let mut cur = t.clone();
        loop {
            match cur {
                ITy::Var(i) => {
                    if let Some(Some(x)) = self.bind.get(i) {
                        cur = x.clone();
                    } else {
                        return ITy::Var(i);
                    }
                }
                _ => return cur,
            }
        }
    }
    fn deep(&self, t: &ITy) -> ITy {
        match self.walk(t) {
            ITy::Arr(e) => ITy::Arr(Box::new(self.deep(&e))),
            ITy::Tuple(ts) => ITy::Tuple(ts.iter().map(|x| self.deep(x)).collect()),
            other => other,
        }
    }
    fn occurs(&self, v: usize, t: &ITy) -> bool {
        match self.walk(t) {
            ITy::Var(i) => i == v,
            ITy::Arr(e) => self.occurs(v, &e),
            ITy::Tuple(ts) => ts.iter().any(|x| self.occurs(v, x)),
            _ => false,
        }
    }
    fn unify(&mut self, a: ITy, b: ITy) -> Result<(), String> {
        let a = self.walk(&a);
        let b = self.walk(&b);
        match (a, b) {
            (ITy::Var(i), ITy::Var(j)) if i == j => Ok(()),
            (ITy::Var(i), t) | (t, ITy::Var(i)) => {
                if self.occurs(i, &t) {
                    return Err("recursive type".to_string());
                }
                self.bind[i] = Some(t);
                Ok(())
            }
            (ITy::Int, ITy::Int) | (ITy::Str, ITy::Str) | (ITy::Nil, ITy::Nil) => Ok(()),
            (ITy::Arr(x), ITy::Arr(y)) => self.unify(*x, *y),
            (ITy::Tuple(xs), ITy::Tuple(ys)) => {
                if xs.len() != ys.len() {
                    return Err("tuple arity mismatch".to_string());
                }
                for (x, y) in xs.into_iter().zip(ys.into_iter()) {
                    self.unify(x, y)?;
                }
                Ok(())
            }
            (x, y) => Err(format!("type mismatch {:?} vs {:?}", x, y)),
        }
    }
    fn elem(&mut self) -> ITy {
        self.fresh()
    }
    fn arr(&mut self) -> (ITy, ITy) {
        let e = self.fresh();
        (ITy::Arr(Box::new(e.clone())), e)
    }
    fn mark(&mut self, e: &Expr, t: ITy) {
        self.node_ty.insert(e as *const Expr as usize, t);
    }
    fn lookup(&self, fn_name: &str, name: &str) -> Option<ITy> {
        if let Some(m) = self.locals.get(fn_name) {
            if let Some(t) = m.get(name) {
                return Some(t.clone());
            }
        }
        self.globals.get(name).cloned()
    }
    fn walk_bool(&mut self, fn_name: &str, b: &BoolExpr) -> Result<(), String> {
        match b {
            BoolExpr::Compare { left, op: _, right, .. } => {
                let l = self.walk_expr(fn_name, left)?;
                let r = self.walk_expr(fn_name, right)?;
                self.unify(l, r)
            }
            BoolExpr::Truthy { expr, .. } => {
                let _ = self.walk_expr(fn_name, expr)?;
                Ok(())
            }
            BoolExpr::Not(inner, _) => self.walk_bool(fn_name, inner),
            BoolExpr::And(a, b, _) | BoolExpr::Or(a, b, _) => {
                self.walk_bool(fn_name, a)?;
                self.walk_bool(fn_name, b)
            }
        }
    }
    fn walk_stmts(&mut self, fn_name: &str, body: &[Stmt]) -> Result<(), String> {
        for st in body {
            match st {
                Stmt::Let { name, expr, .. } => {
                    let t = self.walk_expr(fn_name, expr)?;
                    if fn_name == "" {
                        if let Some(gt) = self.globals.get(name).cloned() {
                            self.unify(gt, t)?;
                        }
                    } else {
                        let v = self.fresh();
                        self.unify(v.clone(), t)?;
                        self.locals
                            .entry(fn_name.to_string())
                            .or_default()
                            .insert(name.clone(), v);
                    }
                }
                Stmt::Set { name, expr, .. } => {
                    let t = self.walk_expr(fn_name, expr)?;
                    let vt = self
                        .lookup(fn_name, name)
                        .ok_or_else(|| format!("unknown variable {name}"))?;
                    self.unify(vt, t)?;
                }
                Stmt::Print { expr, .. } => {
                    let _ = self.walk_expr(fn_name, expr)?;
                }
                Stmt::Assert { cond, .. } => self.walk_bool(fn_name, cond)?,
                Stmt::If { cond, then_body, else_body, .. } => {
                    self.walk_bool(fn_name, cond)?;
                    self.walk_stmts(fn_name, then_body)?;
                    self.walk_stmts(fn_name, else_body)?;
                }
                Stmt::While { cond, body, .. } => {
                    self.walk_bool(fn_name, cond)?;
                    self.walk_stmts(fn_name, body)?;
                }
                Stmt::Return { expr, .. } => {
                    let t = self.walk_expr(fn_name, expr)?;
                    if fn_name != "" {
                        let rt = self.func_ret.get(fn_name).cloned().ok_or("bad fn")?;
                        self.unify(rt, t)?;
                        self.func_has_ret.insert(fn_name.to_string(), true);
                    }
                }
                Stmt::Break { .. } | Stmt::Continue { .. } => {}
                Stmt::FnDef(_) => {}
                _ => return Err("unsupported statement".to_string()),
            }
        }
        Ok(())
    }
    fn walk_expr(&mut self, fn_name: &str, e: &Expr) -> Result<ITy, String> {
        let t = match e {
            Expr::Number(_, _) => ITy::Int,
            Expr::String(_, _) => ITy::Str,
            Expr::Array(items, _) => {
                let (arr, elem) = self.arr();
                for it in items {
                    let it_t = self.walk_expr(fn_name, it)?;
                    self.unify(elem.clone(), it_t)?;
                }
                arr
            }
            Expr::Var(name, _) => self
                .lookup(fn_name, name)
                .ok_or_else(|| format!("unknown variable {name}"))?,
            Expr::Neg(inner, _) => {
                let it = self.walk_expr(fn_name, inner)?;
                self.unify(it, ITy::Int)?;
                ITy::Int
            }
            Expr::Binary { op, left, right, .. } => {
                let l = self.walk_expr(fn_name, left)?;
                let r = self.walk_expr(fn_name, right)?;
                match op {
                    BinOp::Add => {
                        self.unify(l.clone(), r)?;
                        l
                    }
                    _ => {
                        self.unify(l, ITy::Int)?;
                        self.unify(r, ITy::Int)?;
                        ITy::Int
                    }
                }
            }
            Expr::Index { target, index, .. } => {
                let tt = self.walk_expr(fn_name, target)?;
                let it = self.walk_expr(fn_name, index)?;
                let res = self.fresh();
                let k = match index.as_ref() {
                    Expr::Number(f, _) => {
                        if let Some(n) = f.display_exact().parse::<i64>().ok() {
                            Some(n)
                        } else {
                            None
                        }
                    }
                    _ => None,
                };
                self.deferred_index.push((tt, res.clone(), k, it));
                res
            }
            Expr::Call { name, args, line } => {
                if name == "parallel_available" {
                    if !args.is_empty() {
                        return Err("parallel_available takes no args".to_string());
                    }
                    ITy::Int
                } else if name == "parallel_call" {
                    if args.len() != 2 {
                        return Err("parallel_call takes 2 args".to_string());
                    }
                    let fname = match &args[0] {
                        Expr::String(s, _) => s.clone(),
                        _ => return Err("parallel_call fn must be string literal".to_string()),
                    };
                    let ret = self
                        .func_ret
                        .get(&fname)
                        .cloned()
                        .ok_or_else(|| format!("parallel_call unknown fn {fname}"))?;
                    let it = self.walk_expr(fn_name, &args[1])?;
                    self.unify(it, ITy::Arr(Box::new(ITy::Int)))?;
                    ITy::Arr(Box::new(ret))
                } else {
                    let arg_tys: Vec<ITy> = args
                        .iter()
                        .map(|a| self.walk_expr(fn_name, a))
                        .collect::<Result<_, _>>()?;
                    self.walk_call(name, arg_tys, *line)?
                }
            }
            _ => return Err("unsupported expression".to_string()),
        };
        self.mark(e, t.clone());
        Ok(t)
    }
    fn walk_call(&mut self, name: &str, args: Vec<ITy>, line: usize) -> Result<ITy, String> {
        if let Some(ps) = self.func_params.get(name).cloned() {
            if ps.len() != args.len() {
                return Err(format!("arity mismatch calling {name}"));
            }
            for (p, a) in ps.into_iter().zip(args.into_iter()) {
                self.unify(p, a)?;
            }
            return Ok(self.func_ret.get(name).cloned().unwrap());
        }
        let need = |name: &str, args: &Vec<ITy>, n: usize| -> Result<(), String> {
            if args.len() != n {
                Err(format!("builtin {name} expects {n} args"))
            } else {
                Ok(())
            }
        };
        match name {
            "len" => {
                need(name, &args, 1)?;
                self.deferred_len.push((args[0].clone(), line, name.to_string()));
                Ok(ITy::Int)
            }
            "append" => {
                need(name, &args, 2)?;
                let (arr, elem) = self.arr();
                self.unify(args[0].clone(), arr.clone())?;
                self.unify(elem, args[1].clone())?;
                Ok(arr)
            }
            "slice" => {
                need(name, &args, 3)?;
                self.deferred_len.push((args[0].clone(), line, name.to_string()));
                self.unify(args[1].clone(), ITy::Int)?;
                self.unify(args[2].clone(), ITy::Int)?;
                Ok(args[0].clone())
            }
            "index_of" => {
                need(name, &args, 2)?;
                self.deferred_index_of
                    .push((args[0].clone(), args[1].clone()));
                Ok(ITy::Int)
            }
            "in_list" => {
                need(name, &args, 2)?;
                let (arr, elem) = self.arr();
                self.unify(args[0].clone(), arr)?;
                self.unify(elem, args[1].clone())?;
                Ok(ITy::Int)
            }
            "ord" => {
                need(name, &args, 1)?;
                self.unify(args[0].clone(), ITy::Str)?;
                Ok(ITy::Int)
            }
            "chr" => {
                need(name, &args, 1)?;
                self.unify(args[0].clone(), ITy::Int)?;
                Ok(ITy::Str)
            }
            "str" | "to_string" => {
                need(name, &args, 1)?;
                Ok(ITy::Str)
            }
            "scan_span" | "scan_until" => {
                need(name, &args, 3)?;
                self.unify(args[0].clone(), ITy::Str)?;
                self.unify(args[1].clone(), ITy::Int)?;
                self.unify(args[2].clone(), ITy::Str)?;
                Ok(ITy::Int)
            }
            "char_class" => {
                need(name, &args, 1)?;
                self.unify(args[0].clone(), ITy::Str)?;
                Ok(ITy::Int)
            }
            "char_class_at" => {
                need(name, &args, 2)?;
                self.unify(args[0].clone(), ITy::Str)?;
                self.unify(args[1].clone(), ITy::Int)?;
                Ok(ITy::Int)
            }
            "env" | "read_file" | "hash_str" | "cache_get" => {
                need(name, &args, 1)?;
                self.unify(args[0].clone(), ITy::Str)?;
                Ok(ITy::Str)
            }
            "write_file" | "cache_put" | "split_str" => {
                need(name, &args, 2)?;
                self.unify(args[0].clone(), ITy::Str)?;
                self.unify(args[1].clone(), ITy::Str)?;
                if name == "split_str" {
                    Ok(ITy::Arr(Box::new(ITy::Str)))
                } else {
                    Ok(ITy::Int)
                }
            }
            "file_exists" => {
                need(name, &args, 1)?;
                self.unify(args[0].clone(), ITy::Str)?;
                Ok(ITy::Int)
            }
            "join_str" => {
                need(name, &args, 2)?;
                self.unify(args[0].clone(), ITy::Arr(Box::new(ITy::Str)))?;
                self.unify(args[1].clone(), ITy::Str)?;
                Ok(ITy::Str)
            }
            "tokenize_all" => {
                need(name, &args, 1)?;
                self.unify(args[0].clone(), ITy::Str)?;
                Ok(ITy::Tuple(vec![
                    ITy::Arr(Box::new(ITy::Str)),
                    ITy::Arr(Box::new(ITy::Int)),
                    ITy::Arr(Box::new(ITy::Int)),
                ]))
            }
            "next_token" => {
                need(name, &args, 2)?;
                self.unify(args[0].clone(), ITy::Str)?;
                self.unify(args[1].clone(), ITy::Int)?;
                Ok(ITy::Tuple(vec![ITy::Int, ITy::Str, ITy::Int]))
            }
            "brace_pairs" => {
                need(name, &args, 1)?;
                self.unify(args[0].clone(), ITy::Arr(Box::new(ITy::Str)))?;
                Ok(ITy::Arr(Box::new(ITy::Int)))
            }
            "fn_span_key" => {
                need(name, &args, 4)?;
                self.unify(args[0].clone(), ITy::Arr(Box::new(ITy::Str)))?;
                self.unify(args[1].clone(), ITy::Int)?;
                self.unify(args[2].clone(), ITy::Int)?;
                self.unify(args[3].clone(), ITy::Str)?;
                Ok(ITy::Str)
            }
            "cache_get_many" => {
                need(name, &args, 1)?;
                self.unify(args[0].clone(), ITy::Arr(Box::new(ITy::Str)))?;
                Ok(ITy::Arr(Box::new(ITy::Str)))
            }
            "fn_cache_blocks" => {
                need(name, &args, 5)?;
                for i in [0usize, 1] {
                    self.unify(args[i].clone(), ITy::Arr(Box::new(ITy::Str)))?;
                }
                self.unify(
                    args[2].clone(),
                    ITy::Arr(Box::new(ITy::Arr(Box::new(ITy::Str)))),
                )?;
                self.unify(args[3].clone(), ITy::Arr(Box::new(ITy::Int)))?;
                self.unify(args[4].clone(), ITy::Arr(Box::new(ITy::Int)))?;
                Ok(ITy::Arr(Box::new(ITy::Str)))
            }
            "token_cache_key" => {
                need(name, &args, 2)?;
                self.unify(args[0].clone(), ITy::Arr(Box::new(ITy::Str)))?;
                self.unify(args[1].clone(), ITy::Arr(Box::new(ITy::Int)))?;
                Ok(ITy::Str)
            }
            "token_key_scan" => {
                need(name, &args, 1)?;
                self.unify(args[0].clone(), ITy::Str)?;
                Ok(ITy::Str)
            }
            "fn_cache_save" => {
                need(name, &args, 6)?;
                self.unify(args[0].clone(), ITy::Arr(Box::new(ITy::Str)))?;
                self.unify(args[1].clone(), ITy::Str)?;
                self.unify(args[2].clone(), ITy::Arr(Box::new(ITy::Str)))?;
                self.unify(args[3].clone(), ITy::Int)?;
                self.unify(args[4].clone(), ITy::Int)?;
                self.unify(args[5].clone(), ITy::Str)?;
                Ok(ITy::Int)
            }
            other => Err(format!("unsupported builtin {other}")),
        }
    }
    fn conv(&self, t: &ITy) -> Result<Ty, String> {
        let t = self.deep(t);
        match t {
            ITy::Int => Ok(Ty::Int),
            ITy::Str => Ok(Ty::Str),
            ITy::Arr(e) => Ok(Ty::Arr(Box::new(self.conv(&e)?))),
            ITy::Tuple(ts) => Ok(Ty::Tuple(
                ts.iter().map(|x| self.conv(x)).collect::<Result<_, _>>()?,
            )),
            ITy::Nil => Ok(Ty::Nil),
            ITy::Var(i) => Err(format!("unresolved type var {i}")),
        }
    }
}

fn infer(program: &[Stmt]) -> Result<InferOut, String> {
    let mut inf = Infer::new();
    // collect top-level globals and function signatures
    for st in program {
        match st {
            Stmt::Let { name, .. } => {
                let t = inf.fresh();
                inf.globals.insert(name.clone(), t);
            }
            Stmt::FnDef(f) => {
                let ps: Vec<ITy> = f.params.iter().map(|_| inf.fresh()).collect();
                let rt = inf.fresh();
                inf.func_params.insert(f.name.clone(), ps);
                inf.func_ret.insert(f.name.clone(), rt);
                inf.func_has_ret.insert(f.name.clone(), false);
                inf.locals.entry(f.name.clone()).or_default();
            }
            _ => {}
        }
    }
    // walk top-level statements (fn defs skipped)
    for st in program {
        if matches!(st, Stmt::FnDef(_)) {
            continue;
        }
        inf.walk_stmts("", std::slice::from_ref(st))?;
    }
    // walk function bodies
    for st in program {
        if let Stmt::FnDef(f) = st {
            let params = f.params.clone();
            for p in params {
                let pt = inf
                    .func_params
                    .get(&f.name)
                    .and_then(|v| v.get(f.params.iter().position(|x| x == &p).unwrap()))
                    .cloned()
                    .unwrap();
                inf.locals
                    .entry(f.name.clone())
                    .or_default()
                    .insert(p, pt);
            }
            inf.walk_stmts(&f.name, &f.body)?;
        }
    }
    for (a, b) in std::mem::take(&mut inf.deferred_index_of) {
        let d = inf.deep(&a);
        match d {
            ITy::Str => inf.unify(b, ITy::Str)?,
            ITy::Arr(e) => inf.unify(b, *e)?,
            other => return Err(format!("index_of arg not str/arr: {:?}", other)),
        }
    }
    for (target, res, const_i, idx_ty) in std::mem::take(&mut inf.deferred_index) {
        let d = inf.deep(&target);
        match d {
            ITy::Tuple(ts) => {
                let k = const_i.ok_or("tuple index must be constant")?;
                if k < 0 || k as usize >= ts.len() {
                    return Err("tuple index out of range".to_string());
                }
                inf.unify(res, ts[k as usize].clone())?;
                inf.unify(idx_ty, ITy::Int)?;
            }
            ITy::Arr(e) => {
                inf.unify(res, *e)?;
                inf.unify(idx_ty, ITy::Int)?;
            }
            ITy::Str => {
                inf.unify(res, ITy::Str)?;
                inf.unify(idx_ty, ITy::Int)?;
            }
            ITy::Var(_) => {
                let (arr, e) = inf.arr();
                inf.unify(d, arr)?;
                inf.unify(res, e)?;
                inf.unify(idx_ty, ITy::Int)?;
            }
            other => return Err(format!("index target type {:?}", other)),
        }
    }
    // deferred constraints
    for (t, line, bname) in std::mem::take(&mut inf.deferred_len) {
        let d = inf.deep(&t);
        match d {
            ITy::Str | ITy::Arr(_) => {}
            other => return Err(format!("len/slice arg not str/arr at line {line} ({bname}): {:?}", other)),
        }
    }
    // Resolve function returns: no return => Nil
    let names: Vec<String> = inf.func_ret.keys().cloned().collect();
    for n in names {
        let has = *inf.func_has_ret.get(&n).unwrap_or(&false);
        if !has {
            let rt = inf.func_ret.get(&n).cloned().unwrap();
            inf.unify(rt, ITy::Nil)?;
        }
    }
    // deep resolve all stored types
    let mut out = InferOut {
        globals: BTreeMap::new(),
        funcs: BTreeMap::new(),
        locals: BTreeMap::new(),
        node_ty: std::collections::HashMap::new(),
    };
    for (k, v) in inf.globals.clone() {
        out.globals.insert(k, inf.conv(&v)?);
    }
    for (fname, ps) in inf.func_params.clone() {
        let ret = inf.func_ret.get(&fname).cloned().unwrap();
        let mut pout = Vec::new();
        for p in ps {
            pout.push(inf.conv(&p)?);
        }
        out.funcs.insert(fname, FuncTy { params: pout, ret: inf.conv(&ret)? });
    }
    for (fname, m) in inf.locals.clone() {
        let mut mout = BTreeMap::new();
        for (n, t) in m {
            mout.insert(n, inf.conv(&t)?);
        }
        out.locals.insert(fname, mout);
    }
    for (addr, t) in inf.node_ty.clone() {
        out.node_ty.insert(addr, inf.conv(&t)?);
    }
    Ok(out)
}

pub fn emit_rust_typed(program: &[Stmt]) -> Result<String, String> {
    let out = infer(program)?;
    let mut g = Gen { out: out.clone(), globals: out.globals.clone(), funcs: out.funcs.clone(), locals: out.locals.clone(), node_ty: out.node_ty.clone(), lits: Vec::new(), lit_ids: BTreeMap::new(), in_fn: false, cur_fn: String::new(), indent: 0, temp_id: 0 };
    let mut s = String::new();
    s.push_str(PRELUDE);
    s.push('\n');
    s.push_str("#[derive(Clone)]\nstruct State {\n");
    for (name, ty) in &g.globals {
        s.push_str(&format!("    g_{}: {},\n", mangle(name), ty_str(ty)));
    }
    s.push_str("}\nimpl State {\n    fn new() -> Self {\n        State {\n");
    for (name, ty) in &g.globals {
        s.push_str(&format!("            g_{}: {},\n", mangle(name), ty_default(ty)));
    }
    s.push_str("        }\n    }\n");
    // function bodies
    for st in program {
        if let Stmt::FnDef(f) = st {
            s.push_str(&g.emit_function(f)?);
        }
    }
    // top-level run
    s.push_str("    fn run(&mut self) -> Result<(), String> {\n");
    g.indent = 2;
    g.in_fn = false;
    for st in program {
        if matches!(st, Stmt::FnDef(_)) {
            continue;
        }
        s.push_str(&g.stmt(st)?);
    }
    s.push_str("        Ok(())\n    }\n}\n");
    s.push_str("fn lits_init() {\n    let v = vec![\n");
    for l in &g.lits {
        s.push_str(&format!("        l_str_of({}),\n", rust_str_escape(l)));
    }
    s.push_str("    ];\n    let _ = LITS.set(v);\n}\n");
    s.push_str(r#"fn serve_check(src: &str, out: &str) -> Result<(), String> {
    if src.is_empty() || out.is_empty() { return Err("empty path".to_string()); }
    if src.len() > 4096 || out.len() > 4096 { return Err("path too long".to_string()); }
    if src.contains('\0') || out.contains('\0') { return Err("bad path".to_string()); }
    let max_src: u64 = std::env::var("LUCK_SERVE_MAX_SRC").ok().and_then(|x| x.parse().ok()).unwrap_or(16 * 1024 * 1024);
    let md = std::fs::metadata(src).map_err(|_| "src missing".to_string())?;
    if md.len() > max_src { return Err("src too large".to_string()); }
    let root = std::env::var("LUCK_SERVE_ROOT").unwrap_or_default();
    if !root.is_empty() {
        let rc = std::fs::canonicalize(&root).map_err(|_| "bad root".to_string())?;
        let sc = std::fs::canonicalize(src).map_err(|_| "bad src".to_string())?;
        if !sc.starts_with(&rc) { return Err("src outside root".to_string()); }
        let op = std::path::Path::new(out);
        let parent = op.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(std::path::Path::new("."));
        let pc = std::fs::canonicalize(parent).map_err(|_| "bad out dir".to_string())?;
        if !pc.starts_with(&rc) { return Err("out outside root".to_string()); }
        if op.file_name().is_none() { return Err("bad out".to_string()); }
    }
    Ok(())
}
fn serve_sandbox_run(src: &str, out: &str) -> Result<(), String> {
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let root = std::env::var("LUCK_SERVE_ROOT").unwrap_or_default();
    if root.is_empty() { return Err("sandbox requires LUCK_SERVE_ROOT".to_string()); }
    let rc = std::fs::canonicalize(&root).map_err(|_| "bad root".to_string())?;
    let sc = std::fs::canonicalize(src).map_err(|_| "bad src".to_string())?;
    if !sc.starts_with(&rc) { return Err("src outside root".to_string()); }
    let op = std::path::Path::new(out);
    if let Ok(md) = std::fs::symlink_metadata(op) { if md.file_type().is_symlink() { return Err("out is symlink".to_string()); } }
    let parent = op.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(std::path::Path::new("."));
    let pc = std::fs::canonicalize(parent).map_err(|_| "bad out dir".to_string())?;
    if !pc.starts_with(&rc) { return Err("out outside root".to_string()); }
    let base = std::env::var("LUCK_SANDBOX_DIR").unwrap_or_else(|_| "/tmp/luck-sbx".to_string());
    let _ = std::fs::create_dir_all(&base);
    let _ = std::fs::set_permissions(&base, std::os::unix::fs::PermissionsExt::from_mode(0o711));
    let n = SEQ.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let sbx = format!("{}/{}_{}", base, std::process::id(), n);
    let _ = std::fs::remove_dir_all(&sbx);
    std::fs::create_dir_all(&sbx).map_err(|_| "mkdir sandbox".to_string())?;
    let _ = std::fs::set_permissions(&sbx, std::os::unix::fs::PermissionsExt::from_mode(0o700));
    let _ = std::os::unix::fs::chown(&sbx, Some(65534), Some(65534));
    let in_path = format!("{sbx}/in.lk");
    std::fs::copy(&sc, &in_path).map_err(|_| "copy src".to_string())?;
    let _ = std::fs::set_permissions(&in_path, std::os::unix::fs::PermissionsExt::from_mode(0o644));
    let out_in = format!("{sbx}/out.lasm");
    let exe = std::env::current_exe().map_err(|_| "current_exe".to_string())?;
    let wrapper = std::env::var("LUCK_SANDBOX_WRAPPER").unwrap_or_else(|_| "scripts/luck-sandbox-worker.py".to_string());
    let py = std::env::var("LUCK_SANDBOX_PYTHON").unwrap_or_else(|_| "/usr/bin/python3".to_string());
    let output = std::process::Command::new(&py)
        .arg(&wrapper).arg(&exe).arg(&sbx)
        .env("LUCK_SRC", &in_path)
        .env("LUCK_OUT", &out_in)
        .env("LUCK_CACHE", "0")
        .env("LUCK_TYPED", "1")
        .output();
    let res = match output {
        Ok(o) if o.status.success() => {
            match std::fs::read(&out_in) {
                Ok(bytes) => {
                    if std::fs::write(op, &bytes).is_ok() { Ok(()) } else { Err("write out failed".to_string()) }
                }
                Err(_) => Err("sandbox produced no output".to_string()),
            }
        }
        Ok(o) => {
            let msg = String::from_utf8_lossy(&o.stderr);
            let msg: String = msg.chars().rev().take(200).collect::<String>().chars().rev().collect();
            Err(format!("sandbox failed: {}", msg.trim()))
        }
        Err(e) => Err(format!("sandbox spawn failed: {e}")),
    };
    let _ = std::fs::remove_dir_all(&sbx);
    res
}
fn serve_line(line: &str, w: &mut dyn std::io::Write) -> bool {
    if line.len() > 65536 { let _ = writeln!(w, "ERR line too long"); let _ = w.flush(); return true; }
    let mut it = line.splitn(2, '\t');
    let src = it.next().unwrap_or("");
    let out = it.next().unwrap_or("");
    if let Err(e) = serve_check(src, out) { let _ = writeln!(w, "ERR {e}"); let _ = w.flush(); return true; }
    if std::env::var("LUCK_SERVE_SANDBOX").unwrap_or_default() == "1" {
        let r = serve_sandbox_run(src, out);
        let ok = match r {
            Ok(()) => writeln!(w, "OK").is_ok(),
            Err(e) => writeln!(w, "ERR {e}").is_ok(),
        };
        let _ = w.flush();
        return ok;
    }
    std::env::set_var("LUCK_SRC", src);
    std::env::set_var("LUCK_OUT", out);
    let mut st = State::new();
    let ok = match st.run() {
        Ok(()) => writeln!(w, "OK").is_ok(),
        Err(e) => writeln!(w, "ERR {e}").is_ok(),
    };
    let _ = w.flush();
    ok
}
fn main() {
    lits_init();
    let sock = std::env::var("LUCK_SERVE_SOCKET").unwrap_or_default();
    let stdin_mode = std::env::var("LUCK_SERVE").unwrap_or_default() == "1";
    if !sock.is_empty() {
        use std::io::{BufRead, BufReader, Write};
        use std::os::unix::fs::PermissionsExt;
        use std::os::unix::net::UnixListener;
        let _ = std::fs::remove_file(&sock);
        let listener = match UnixListener::bind(&sock) {
            Ok(l) => l,
            Err(e) => { eprintln!("error: bind {sock}: {e}"); std::process::exit(1); }
        };
        let _ = std::fs::set_permissions(&sock, std::fs::Permissions::from_mode(0o600));
        for stream in listener.incoming() {
            let mut s = match stream { Ok(x) => x, Err(_) => continue };
            let r = match s.try_clone() { Ok(x) => x, Err(_) => continue };
            let reader = BufReader::new(r);
            for line in reader.lines() {
                let line = match line { Ok(l) => l, Err(_) => break };
                if line.is_empty() { continue; }
                if !serve_line(&line, &mut s) { break; }
            }
        }
        return;
    }
    if stdin_mode {
        use std::io::{BufRead, Write};
        let stdin = std::io::stdin();
        let mut out = std::io::stdout();
        for line in stdin.lock().lines() {
            let line = match line { Ok(l) => l, Err(_) => break };
            if line.is_empty() { continue; }
            if !serve_line(&line, &mut out) { break; }
        }
        return;
    }
    let mut st = State::new();
    if let Err(e) = st.run() {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}
"#);
    Ok(s)
}

fn mangle(name: &str) -> String {
    let mut out = String::new();
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            out.push(ch);
        } else {
            out.push('_');
        }
    }
    out
}

struct Gen {
    out: InferOut,
    globals: BTreeMap<String, Ty>,
    funcs: BTreeMap<String, FuncTy>,
    locals: BTreeMap<String, BTreeMap<String, Ty>>,
    node_ty: std::collections::HashMap<usize, Ty>,
    lits: Vec<String>,
    lit_ids: BTreeMap<String, usize>,
    in_fn: bool,
    cur_fn: String,
    indent: usize,
    temp_id: usize,
}

impl Gen {
    fn nty(&self, e: &Expr) -> Option<Ty> {
        self.node_ty.get(&(e as *const Expr as usize)).cloned()
    }
    fn pad(&self) -> String {
        "    ".repeat(self.indent)
    }
    fn lit(&mut self, s: &str) -> String {
        if let Some(id) = self.lit_ids.get(s) {
            return format!("vlit({id})");
        }
        let id = self.lits.len();
        self.lits.push(s.to_string());
        self.lit_ids.insert(s.to_string(), id);
        format!("vlit({id})")
    }
    fn var_ty(&self, name: &str) -> Result<Ty, String> {
        if self.in_fn {
            if let Some(m) = self.locals.get(&self.cur_fn) {
                if let Some(t) = m.get(name) {
                    return Ok(t.clone());
                }
            }
        }
        self.globals
            .get(name)
            .cloned()
            .ok_or_else(|| format!("unknown var {name}"))
    }
    fn var_ref(&self, name: &str) -> Result<String, String> {
        if self.in_fn {
            if let Some(m) = self.locals.get(&self.cur_fn) {
                if m.contains_key(name) {
                    return Ok(format!("l_{}", mangle(name)));
                }
            }
        }
        if self.globals.contains_key(name) {
            Ok(format!("self.g_{}", mangle(name)))
        } else {
            Err(format!("unknown var {name}"))
        }
    }
    fn emit_function(&mut self, f: &Function) -> Result<String, String> {
        let ft = self.funcs.get(&f.name).cloned().ok_or("no functy")?;
        let mut out = String::new();
        out.push_str(&format!(
            "    fn f_{}(&mut self",
            mangle(&f.name)
        ));
        for (p, t) in f.params.iter().zip(ft.params.iter()) {
            out.push_str(&format!(", mut l_{}: {}", mangle(p), ty_str(t)));
        }
        out.push_str(&format!(") -> {} {{\n", ty_str(&ft.ret)));
        // declare all locals (except params)
        let locals = self.locals.get(&f.name).cloned().unwrap_or_default();
        for (name, ty) in &locals {
            if f.params.contains(name) {
                continue;
            }
            out.push_str(&format!(
                "        let mut l_{}: {} = {};\n",
                mangle(name),
                ty_str(ty),
                ty_default(ty)
            ));
        }
        self.in_fn = true;
        self.cur_fn = f.name.clone();
        self.indent = 2;
        for st in &f.body {
            out.push_str(&self.stmt(st)?);
        }
        out.push_str(&format!("        return {};\n    }}\n", ty_default(&ft.ret)));
        self.in_fn = false;
        Ok(out)
    }
    fn stmt(&mut self, st: &Stmt) -> Result<String, String> {
        let pad = self.pad();
        let mut out = String::new();
        match st {
            Stmt::Let { name, expr, .. } => {
                let e = self.expr(expr)?;
                if self.in_fn {
                    out.push_str(&format!("{}l_{} = {};\n", pad, mangle(name), e));
                } else {
                    out.push_str(&format!("{}self.g_{} = {};\n", pad, mangle(name), e));
                }
            }
            Stmt::Set { name, expr, .. } => {
                let target = self.var_ref(name)?;
                if let Some(elem) = append_self_arg(name, expr) {
                    let tmp = self.next_temp();
                    out.push_str(&format!("{}let {} = {};\n", pad, tmp, self.expr(elem)?));
                    out.push_str(&format!("{}l_append_self(&mut {}, {});\n", pad, target, tmp));
                    return Ok(out);
                }
                if let Some(terms) = add_chain_terms(name, expr) {
                    let mut tmps = Vec::new();
                    for term in terms {
                        let tmp = self.next_temp();
                        out.push_str(&format!("{}let {} = {};\n", pad, tmp, self.expr(term)?));
                        tmps.push(tmp);
                    }
                    for t in tmps {
                        out.push_str(&format!("{}l_add_self(&mut {}, {});\n", pad, target, t));
                    }
                    return Ok(out);
                }
                out.push_str(&format!("{}{} = {};\n", pad, target, self.expr(expr)?));
            }
            Stmt::Print { expr, .. } => {
                let label = render_expr(expr);
                out.push_str(&format!(
                    "{}println!(\"{{}} = {{}}\", {}, l_disp_string(&{}));\n",
                    pad,
                    rust_str_escape(&label),
                    self.expr(expr)?
                ));
            }
            Stmt::Assert { cond, .. } => {
                out.push_str(&format!(
                    "{}if !({}) {{ return Err(\"assertion failed\".to_string()); }}\n",
                    pad,
                    self.bool_expr(cond)?
                ));
            }
            Stmt::If { cond, then_body, else_body, .. } => {
                out.push_str(&format!("{}if {} {{\n", pad, self.bool_expr(cond)?));
                self.indent += 1;
                for s in then_body {
                    out.push_str(&self.stmt(s)?);
                }
                self.indent -= 1;
                if !else_body.is_empty() {
                    out.push_str(&format!("{}}} else {{\n", pad));
                    self.indent += 1;
                    for s in else_body {
                        out.push_str(&self.stmt(s)?);
                    }
                    self.indent -= 1;
                }
                out.push_str(&format!("{}}}\n", pad));
            }
            Stmt::While { cond, body, .. } => {
                out.push_str(&format!("{}while {} {{\n", pad, self.bool_expr(cond)?));
                self.indent += 1;
                for s in body {
                    out.push_str(&self.stmt(s)?);
                }
                self.indent -= 1;
                out.push_str(&format!("{}}}\n", pad));
            }
            Stmt::Break { .. } => out.push_str(&format!("{}break;\n", pad)),
            Stmt::Continue { .. } => out.push_str(&format!("{}continue;\n", pad)),
            Stmt::Return { expr, .. } => {
                out.push_str(&format!("{}return {};\n", pad, self.expr(expr)?));
            }
            _ => return Err("unsupported stmt".to_string()),
        }
        Ok(out)
    }
    fn next_temp(&mut self) -> String {
        self.temp_id += 1;
        format!("__t{}", self.temp_id)
    }
    fn expr(&mut self, e: &Expr) -> Result<String, String> {
        match e {
            Expr::Number(f, line) => {
                if !f.is_integer() {
                    return Err(format!("native backend: non-integer at line {line}"));
                }
                let n: i64 = f
                    .display_exact()
                    .parse()
                    .map_err(|_| format!("native backend: integer out of range at line {line}"))?;
                Ok(format!("{n}i64"))
            }
            Expr::String(s, _) => Ok(self.lit(s)),
            Expr::Array(items, _) => {
                if items.is_empty() {
                    let ty = self
                        .node_ty
                        .get(&(e as *const Expr as usize))
                        .cloned()
                        .ok_or("no node ty")?;
                    if let Ty::Arr(el) = ty {
                        return Ok(format!("arr_new::<{}>()", ty_str(&el)));
                    }
                    return Err("empty array type".to_string());
                }
                let mut parts = Vec::new();
                for it in items {
                    parts.push(self.expr(it)?);
                }
                Ok(format!("Arc::new(vec![{}])", parts.join(", ")))
            }
            Expr::Var(name, _) => {
                let r = self.var_ref(name)?;
                Ok(format!("{}.clone()", r))
            }
            Expr::Neg(inner, _) => {
                if self.nty(e) == Some(Ty::Int) {
                    Ok(format!("(-({}))", self.expr(inner)?))
                } else {
                    Err("neg type".to_string())
                }
            }
            Expr::Binary { op, left, right, .. } => {
                let l = self.expr(left)?;
                let r = self.expr(right)?;
                if self.nty(e) == Some(Ty::Int) {
                    return match op {
                        BinOp::Add => Ok(format!("(({l}) + ({r}))")),
                        BinOp::Sub => Ok(format!("(({l}) - ({r}))")),
                        BinOp::Mul => Ok(format!("(({l}) * ({r}))")),
                        BinOp::Div => Ok(format!("(({l}) / ({r}))")),
                        BinOp::Mod => Ok(format!("(({l}) % ({r}))")),
                        BinOp::Pow => Ok(format!("l_pow({l}, {r})")),
                    };
                }
                let f = match op {
                    BinOp::Add => "l_add",
                    BinOp::Sub => "l_sub",
                    BinOp::Mul => "l_mul",
                    BinOp::Div => "l_div",
                    BinOp::Mod => "l_mod",
                    BinOp::Pow => "l_pow",
                };
                Ok(format!("{f}({l}, {r})"))
            }
            Expr::Index { target, index, .. } => {
                let target_ty = self
                    .node_ty
                    .get(&(target.as_ref() as *const Expr as usize))
                    .cloned()
                    .unwrap_or(Ty::Nil);
                if let Ty::Tuple(_) = target_ty {
                    if let Expr::Number(f, _) = index.as_ref() {
                        let k = f.display_exact().parse::<usize>().map_err(|_| "tuple index")?;
                        return Ok(format!("({}).{}.clone()", self.expr(target)?, k));
                    }
                    return Err("tuple index nonconst".to_string());
                }
                Ok(format!(
                    "l_index(&({}), {})",
                    self.expr(target)?,
                    self.expr(index)?
                ))
            }
            Expr::Call { name, args, line } => {
                if name == "parallel_available" {
                    return Ok("(if std::env::var(\"LUCK_PARALLEL\").unwrap_or_default() == \"1\" { 1i64 } else { 0i64 })".to_string());
                }
                if name == "parallel_call" {
                    if args.len() != 2 {
                        return Err("parallel_call arity".to_string());
                    }
                    let fname = match &args[0] {
                        Expr::String(s, _) => s.clone(),
                        _ => return Err("parallel_call fn must be literal".to_string()),
                    };
                    let items = self.expr(&args[1])?;
                    return Ok(format!(
                        "Arc::new(par_map_state(&*self, &({}).as_slice(), |st: &mut State, it: i64| st.f_{}(it)))",
                        items,
                        mangle(&fname)
                    ));
                }
                if self.funcs.contains_key(name) {
                    let mut block = String::from("{ ");
                    let mut names = Vec::new();
                    for (i, a) in args.iter().enumerate() {
                        let tmp = format!("__a{i}");
                        block.push_str(&format!("let {tmp} = {}; ", self.expr(a)?));
                        names.push(tmp);
                    }
                    block.push_str(&format!("self.f_{}({}) }}", mangle(name), names.join(", ")));
                    return Ok(block);
                }
                let mut parts = Vec::new();
                for a in args {
                    parts.push(self.expr(a)?);
                }
                let call = match name.as_str() {
                    "len" => {
                        let at = args.first().and_then(|a| self.nty(a));
                        match at {
                            Some(Ty::Str) => format!("(({}).clen() as i64)", parts[0]),
                            Some(Ty::Arr(_)) => format!("(({}).len() as i64)", parts[0]),
                            _ => format!("l_len(&{})", parts[0]),
                        }
                    }
                    "append" => format!("l_append(&{}, {})", parts[0], parts[1]),
                    "slice" => format!("l_slice(&{}, {}, {})", parts[0], parts[1], parts[2]),
                    "index_of" => format!("l_index_of(&{}, &{})", parts[0], parts[1]),
                    "in_list" => format!("l_in_list(&{}, &{})", parts[0], parts[1]),
                    "str" | "to_string" => format!("l_str(&{})", parts[0]),
                    "ord" => format!("l_ord(&{})", parts[0]),
                    "chr" => format!("l_chr({})", parts[0]),
                    "scan_span" => format!("l_scan_span(&{}, {}, &{})", parts[0], parts[1], parts[2]),
                    "scan_until" => format!("l_scan_until(&{}, {}, &{})", parts[0], parts[1], parts[2]),
                    "char_class" => format!("l_char_class(&{})", parts[0]),
                    "char_class_at" => format!("l_char_class_at(&{}, {})", parts[0], parts[1]),
                    "env" => format!("l_env(&{})", parts[0]),
                    "read_file" => format!("l_read_file(&{})", parts[0]),
                    "write_file" => format!("l_write_file(&{}, &{})", parts[0], parts[1]),
                    "file_exists" => format!("l_file_exists(&{})", parts[0]),
                    "join_str" => format!("l_join_str(&{}, &{})", parts[0], parts[1]),
                    "split_str" => format!("l_split_str(&{}, &{})", parts[0], parts[1]),
                    "hash_str" => format!("l_hash_str(&{})", parts[0]),
                    "token_cache_key" => format!("l_token_cache_key(&{}, &{})", parts[0], parts[1]),
                    "token_key_scan" => format!("l_token_key_scan(&{})", parts[0]),
                    "cache_get" => format!("l_cache_get(&{})", parts[0]),
                    "cache_put" => format!("l_cache_put(&{}, &{})", parts[0], parts[1]),
                    "tokenize_all" => format!("l_tokenize_all(&{})", parts[0]),
                    "next_token" => format!("l_next_token(&{}, {})", parts[0], parts[1]),
                    "brace_pairs" => format!("l_brace_pairs(&{})", parts[0]),
                    "fn_span_key" => format!("l_fn_span_key(&{}, {}, {}, &{})", parts[0], parts[1], parts[2], parts[3]),
                    "cache_get_many" => format!("l_cache_get_many(&{})", parts[0]),
                    "fn_cache_blocks" => format!("l_fn_cache_blocks(&{}, &{}, &{}, &{}, &{})", parts[0], parts[1], parts[2], parts[3], parts[4]),
                    "fn_cache_save" => format!("l_fn_cache_save(&{}, &{}, &{}, {}, {}, &{})", parts[0], parts[1], parts[2], parts[3], parts[4], parts[5]),
                    other => return Err(format!("native backend: unsupported builtin {other} at line {line}")),
                };
                Ok(call)
            }
            other => Err(format!("typedgen unsupported expr: {:?}", std::mem::discriminant(other))),
        }
    }
    fn bool_expr(&mut self, b: &BoolExpr) -> Result<String, String> {
        match b {
            BoolExpr::Compare { left, op, right, .. } => {
                let l = self.expr(left)?;
                let r = self.expr(right)?;
                let lt = self.nty(left);
                let sym = match op {
                    CmpOp::Eq => "==",
                    CmpOp::Ne => "!=",
                    CmpOp::Lt => "<",
                    CmpOp::Le => "<=",
                    CmpOp::Gt => ">",
                    CmpOp::Ge => ">=",
                };
                if lt == Some(Ty::Int) {
                    return Ok(format!("(({l}) {sym} ({r}))"));
                }
                if lt == Some(Ty::Str) {
                    return Ok(format!("(({l}).text {sym} ({r}).text)"));
                }
                let f = match op {
                    CmpOp::Eq => "l_eq",
                    CmpOp::Ne => "l_ne",
                    CmpOp::Lt => "l_lt",
                    CmpOp::Le => "l_le",
                    CmpOp::Gt => "l_gt",
                    CmpOp::Ge => "l_ge",
                };
                Ok(format!("{f}(&({l}), &({r}))"))
            }
            BoolExpr::Truthy { expr, .. } => {
                let e = self.expr(expr)?;
                match self.nty(expr) {
                    Some(Ty::Int) => Ok(format!("(({e}) != 0)")),
                    Some(Ty::Str) => Ok(format!("!({e}).text.is_empty()")),
                    Some(Ty::Arr(_)) => Ok(format!("!({e}).is_empty()")),
                    _ => Ok(format!("l_truthy(&({e}))")),
                }
            }
            BoolExpr::Not(inner, _) => Ok(format!("!({})", self.bool_expr(inner)?)),
            BoolExpr::And(a, b, _) => Ok(format!("if {} {{ {} }} else {{ false }}", self.bool_expr(a)?, self.bool_expr(b)?)),
            BoolExpr::Or(a, b, _) => Ok(format!("if {} {{ true }} else {{ {} }}", self.bool_expr(a)?, self.bool_expr(b)?)),
        }
    }
}

fn append_self_arg<'a>(name: &str, expr: &'a Expr) -> Option<&'a Expr> {
    if let Expr::Call { name: cname, args, .. } = expr {
        if cname == "append" && args.len() == 2 {
            if let Expr::Var(v, _) = &args[0] {
                if v == name {
                    return Some(&args[1]);
                }
            }
        }
    }
    None
}

fn add_chain_terms<'a>(name: &str, expr: &'a Expr) -> Option<Vec<&'a Expr>> {
    let mut terms: Vec<&Expr> = Vec::new();
    let mut cur = expr;
    loop {
        match cur {
            Expr::Binary { op: BinOp::Add, left, right, .. } => {
                terms.push(right.as_ref());
                cur = left.as_ref();
            }
            Expr::Var(v, _) if v == name => {
                if terms.is_empty() || terms.iter().any(|t| mentions_var(t, name)) {
                    return None;
                }
                terms.reverse();
                return Some(terms);
            }
            _ => return None,
        }
    }
}

fn mentions_var(e: &Expr, name: &str) -> bool {
    match e {
        Expr::Var(v, _) => v == name,
        Expr::Binary { left, right, .. } => mentions_var(left, name) || mentions_var(right, name),
        Expr::Neg(inner, _) => mentions_var(inner, name),
        Expr::Index { target, index, .. } => mentions_var(target, name) || mentions_var(index, name),
        Expr::Call { args, .. } => args.iter().any(|a| mentions_var(a, name)),
        Expr::Array(items, _) => items.iter().any(|a| mentions_var(a, name)),
        _ => false,
    }
}

fn rust_str_escape(s: &str) -> String {
    let mut out = String::from("\"");
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

const PRELUDE: &str = r#"#![allow(unused, non_snake_case, non_fmt_panics)]
use std::sync::{Arc, OnceLock};
use std::cell::RefCell;
use std::cmp::Ordering;

#[derive(Clone)]
pub struct Sd {
    text: String,
    ascii: bool,
    offs: OnceLock<Vec<u32>>,
}
type LS = Arc<Sd>;

static LITS: OnceLock<Vec<LS>> = OnceLock::new();
#[inline(always)]
fn vlit(i: usize) -> LS {
    LITS.get().unwrap()[i].clone()
}

#[inline(always)]
fn ls_new() -> LS { Arc::new(Sd::new(String::new())) }
#[inline(always)]
fn ls_of(t: String) -> LS { Arc::new(Sd::new(t)) }
#[inline(always)]
fn l_str_of(s: &str) -> LS { Arc::new(Sd::new(s.to_string())) }

impl Sd {
    #[inline(always)]
    fn new(t: String) -> Self {
        let a = t.is_ascii();
        Sd { text: t, ascii: a, offs: OnceLock::new() }
    }
    #[inline(always)]
    fn clen(&self) -> usize {
        if self.ascii { self.text.len() } else { self.ensure_offs(); self.offs.get().unwrap().len() - 1 }
    }
    #[inline(always)]
    fn ensure_offs(&self) {
        self.offs.get_or_init(|| {
            let mut v: Vec<u32> = self.text.char_indices().map(|(b, _)| b as u32).collect();
            v.push(self.text.len() as u32);
            v
        });
    }
    #[inline(always)]
    fn char_at(&self, idx: usize) -> Option<char> {
        if self.ascii { self.text.as_bytes().get(idx).map(|b| *b as char) }
        else { self.ensure_offs(); let offs = self.offs.get().unwrap(); let tot = offs.len() - 1; if idx >= tot { None } else { self.text[offs[idx] as usize..offs[idx+1] as usize].chars().next() } }
    }
    #[inline(always)]
    fn slice_chars(&self, start: usize, end: usize) -> String {
        if self.ascii { self.text[start..end].to_string() }
        else { self.ensure_offs(); let offs = self.offs.get().unwrap(); let tot = offs.len() - 1; let s = start.min(tot); let e = end.min(tot); self.text[offs[s] as usize..offs[e] as usize].to_string() }
    }
    #[inline(always)]
    fn scan_str(&self, start: usize, set: &str, want_in: bool) -> usize {
        if self.ascii && set.is_ascii() {
            let bytes = self.text.as_bytes();
            let mut mask = [false; 256];
            for b in set.bytes() { mask[b as usize] = true; }
            let mut j = start.min(bytes.len());
            while j < bytes.len() && mask[bytes[j] as usize] == want_in { j += 1; }
            return j;
        }
        self.ensure_offs();
        let offs = self.offs.get().unwrap();
        let total = offs.len() - 1;
        let ascii_set = set.is_ascii();
        let mut mask = [false; 256];
        if ascii_set { for b in set.bytes() { mask[b as usize] = true; } }
        let setc: Vec<char> = if ascii_set { Vec::new() } else { set.chars().collect() };
        let mut j = start.min(total);
        while j < total {
            let ch = self.text[offs[j] as usize..offs[j + 1] as usize].chars().next().unwrap();
            let in_set = if ascii_set { let o = ch as u32; o < 256 && mask[o as usize] } else { setc.contains(&ch) };
            if in_set == want_in { j += 1; } else { break; }
        }
        j
    }
}

#[inline(always)]
fn cc_of(c: char) -> i64 {
    let o = c as u32;
    if o == 32 || o == 9 || o == 10 || o == 13 || o == 59 { 0 }
    else if (97..=122).contains(&o) || (65..=90).contains(&o) || o == 95 { 1 }
    else if (48..=57).contains(&o) { 2 }
    else if o == 34 { 3 }
    else if o == 47 { 4 }
    else if o == 35 { 5 }
    else { 6 }
}

trait LAdd: Sized { fn l_add(self, r: Self) -> Self; }
impl LAdd for i64 { fn l_add(self, r: i64) -> i64 { self + r } }
impl LAdd for LS {
    #[inline(always)]
    fn l_add(mut self, r: LS) -> LS {
        if Arc::strong_count(&self) == 1 {
            if let Some(sd) = Arc::get_mut(&mut self) {
                sd.text.push_str(&r.text);
                return self;
            }
        }
        let mut t = String::with_capacity(self.text.len() + r.text.len());
        t.push_str(&self.text); t.push_str(&r.text);
        ls_of(t)
    }
}
impl<T: Clone> LAdd for Arc<Vec<T>> {
    #[inline(always)]
    fn l_add(mut self, r: Arc<Vec<T>>) -> Arc<Vec<T>> {
        if Arc::strong_count(&self) == 1 {
            if let Some(v) = Arc::get_mut(&mut self) {
                v.extend(r.iter().cloned());
                return self;
            }
        }
        let mut v = (*self).clone();
        v.extend(r.iter().cloned());
        Arc::new(v)
    }
}
#[inline(always)]
fn l_add<T: LAdd>(a: T, b: T) -> T { a.l_add(b) }
trait LAddSelf { fn l_add_self(&mut self, r: Self); }
impl LAddSelf for i64 { fn l_add_self(&mut self, r: i64) { *self += r; } }
impl LAddSelf for LS {
    #[inline(always)]
    fn l_add_self(&mut self, r: LS) { Arc::make_mut(self).text.push_str(&r.text); }
}
impl<T: Clone> LAddSelf for Arc<Vec<T>> {
    #[inline(always)]
    fn l_add_self(&mut self, r: Arc<Vec<T>>) { Arc::make_mut(self).extend(r.iter().cloned()); }
}
#[inline(always)]
fn l_add_self<T: LAddSelf>(a: &mut T, b: T) { a.l_add_self(b); }

#[inline(always)]
fn l_sub(a: i64, b: i64) -> i64 { a - b }
#[inline(always)]
fn l_mul(a: i64, b: i64) -> i64 { a * b }
#[inline(always)]
fn l_div(a: i64, b: i64) -> i64 { a / b }
#[inline(always)]
fn l_mod(a: i64, b: i64) -> i64 { a % b }
#[inline(always)]
fn l_pow(a: i64, b: i64) -> i64 { a.pow(b as u32) }
#[inline(always)]
fn l_neg(a: i64) -> i64 { -a }

trait LLen { fn l_len(&self) -> i64; }
impl LLen for LS { fn l_len(&self) -> i64 { self.clen() as i64 } }
impl<T> LLen for Arc<Vec<T>> { fn l_len(&self) -> i64 { self.len() as i64 } }
#[inline(always)]
fn l_len<T: LLen>(a: &T) -> i64 { a.l_len() }

trait LIndex { type Out; fn l_idx(&self, i: i64) -> Self::Out; }
impl LIndex for LS {
    type Out = LS;
    #[inline(always)]
    fn l_idx(&self, i: i64) -> LS {
        let i = i as usize;
        if self.ascii {
            let b = *self.text.as_bytes().get(i).unwrap_or_else(|| panic!("string index out of bounds"));
            l_str_of(&(b as char).to_string())
        } else { l_str_of(&self.char_at(i).unwrap_or_else(|| panic!("string index out of bounds")).to_string()) }
    }
}
impl<T: Clone> LIndex for Arc<Vec<T>> {
    type Out = T;
    #[inline(always)]
    fn l_idx(&self, i: i64) -> T { self[i as usize].clone() }
}
#[inline(always)]
fn l_index<T: LIndex>(a: &T, i: i64) -> T::Out { a.l_idx(i) }

trait LSlice { fn l_slice(&self, s: i64, e: i64) -> Self; }
impl LSlice for LS {
    #[inline(always)]
    fn l_slice(&self, s: i64, e: i64) -> LS {
        let s = s as usize; let e = e as usize;
        if e > self.clen() { panic!("slice out of bounds"); }
        if self.ascii && e <= self.text.len() { l_str_of(&self.text[s..e]) }
        else { l_str_of(&self.slice_chars(s, e)) }
    }
}
impl<T: Clone> LSlice for Arc<Vec<T>> {
    #[inline(always)]
    fn l_slice(&self, s: i64, e: i64) -> Arc<Vec<T>> { Arc::new(self[s as usize..e as usize].to_vec()) }
}
#[inline(always)]
fn l_slice<T: LSlice>(a: &T, s: i64, e: i64) -> T { a.l_slice(s, e) }

trait LAppend<E> { fn l_append(&self, e: E) -> Self; }
impl<T: Clone> LAppend<T> for Arc<Vec<T>> {
    #[inline(always)]
    fn l_append(&self, e: T) -> Arc<Vec<T>> { let mut v = (**self).clone(); v.push(e); Arc::new(v) }
}
#[inline(always)]
fn l_append<T: LAppend<E>, E>(a: &T, e: E) -> T { a.l_append(e) }
#[inline(always)]
fn l_append_self<T: Clone>(a: &mut Arc<Vec<T>>, e: T) { Arc::make_mut(a).push(e); }

trait LEq { fn l_eq(&self, o: &Self) -> bool; }
impl LEq for i64 { fn l_eq(&self, o: &i64) -> bool { self == o } }
impl LEq for LS { fn l_eq(&self, o: &LS) -> bool { self.text == o.text } }
impl<T: LEq> LEq for Arc<Vec<T>> {
    #[inline(always)]
    fn l_eq(&self, o: &Arc<Vec<T>>) -> bool { self.len() == o.len() && self.iter().zip(o.iter()).all(|(a, b)| a.l_eq(b)) }
}
#[inline(always)]
fn l_eq<T: LEq>(a: &T, b: &T) -> bool { a.l_eq(b) }
#[inline(always)]
fn l_ne<T: LEq>(a: &T, b: &T) -> bool { !a.l_eq(b) }

trait LOrd { fn l_cmp(&self, o: &Self) -> Ordering; }
impl LOrd for i64 { fn l_cmp(&self, o: &i64) -> Ordering { self.cmp(o) } }
impl LOrd for LS { fn l_cmp(&self, o: &LS) -> Ordering { self.text.cmp(&o.text) } }
#[inline(always)]
fn l_lt<T: LOrd>(a: &T, b: &T) -> bool { a.l_cmp(b) == Ordering::Less }
#[inline(always)]
fn l_le<T: LOrd>(a: &T, b: &T) -> bool { a.l_cmp(b) != Ordering::Greater }
#[inline(always)]
fn l_gt<T: LOrd>(a: &T, b: &T) -> bool { a.l_cmp(b) == Ordering::Greater }
#[inline(always)]
fn l_ge<T: LOrd>(a: &T, b: &T) -> bool { a.l_cmp(b) != Ordering::Less }

trait LTruthy { fn l_truthy(&self) -> bool; }
impl LTruthy for i64 { fn l_truthy(&self) -> bool { *self != 0 } }
impl LTruthy for LS { fn l_truthy(&self) -> bool { !self.text.is_empty() } }
impl<T> LTruthy for Arc<Vec<T>> { fn l_truthy(&self) -> bool { !self.is_empty() } }
#[inline(always)]
fn l_truthy<T: LTruthy>(a: &T) -> bool { a.l_truthy() }

trait LDisp { fn l_disp(&self) -> String; }
impl LDisp for i64 { fn l_disp(&self) -> String { self.to_string() } }
impl LDisp for LS { fn l_disp(&self) -> String { self.text.clone() } }
impl<T> LDisp for Arc<Vec<T>> { fn l_disp(&self) -> String { "[array]".to_string() } }
#[inline(always)]
fn l_str<T: LDisp>(a: &T) -> LS { ls_of(a.l_disp()) }
#[inline(always)]
fn l_disp_string<T: LDisp>(a: &T) -> String { a.l_disp() }

trait LIndexOf<X> { fn l_index_of(&self, x: &X) -> i64; }
impl LIndexOf<LS> for LS { fn l_index_of(&self, x: &LS) -> i64 { self.text.find(&x.text).map(|b| self.text[..b].chars().count() as i64).unwrap_or(-1) } }
impl<T: LEq> LIndexOf<T> for Arc<Vec<T>> {
    #[inline(always)]
    fn l_index_of(&self, x: &T) -> i64 { self.iter().position(|v| v.l_eq(x)).map(|i| i as i64).unwrap_or(-1) }
}
#[inline(always)]
fn l_index_of<T: LIndexOf<X>, X>(a: &T, x: &X) -> i64 { a.l_index_of(x) }

trait LInList<X> { fn l_in_list(&self, x: &X) -> i64; }
impl<T: LEq> LInList<T> for Arc<Vec<T>> {
    #[inline(always)]
    fn l_in_list(&self, x: &T) -> i64 { if self.iter().any(|v| v.l_eq(x)) { 1 } else { 0 } }
}
#[inline(always)]
fn l_in_list<T: LInList<X>, X>(a: &T, x: &X) -> i64 { a.l_in_list(x) }

#[inline(always)]
fn arr_new<T>() -> Arc<Vec<T>> { Arc::new(Vec::new()) }

#[inline(always)]
fn l_ord(s: &LS) -> i64 { s.text.chars().next().map(|c| c as i64).unwrap_or(0) }
#[inline(always)]
fn l_chr(n: i64) -> LS { ls_of(char::from_u32(n as u32).unwrap_or('?').to_string()) }
#[inline(always)]
fn l_char_class(s: &LS) -> i64 { s.text.chars().next().map(cc_of).unwrap_or(0) }
#[inline(always)]
fn l_char_class_at(s: &LS, i: i64) -> i64 { s.char_at(i as usize).map(cc_of).unwrap_or(0) }
#[inline(always)]
fn l_scan_span(s: &LS, start: i64, set: &LS) -> i64 { s.scan_str(start as usize, &set.text, true) as i64 }
#[inline(always)]
fn l_scan_until(s: &LS, start: i64, set: &LS) -> i64 { s.scan_str(start as usize, &set.text, false) as i64 }
#[inline(always)]
fn l_env(name: &LS) -> LS { l_str_of(&std::env::var(&name.text).unwrap_or_default()) }
#[inline(always)]
fn l_read_file(p: &LS) -> LS {
    match std::fs::read_to_string(&p.text) {
        Ok(t) => l_str_of(&t),
        Err(e) => {
            eprintln!("read_file {}: {e}", p.text);
            std::process::exit(1);
        }
    }
}
#[inline(always)]
fn l_file_exists(p: &LS) -> i64 { if std::path::Path::new(&p.text).exists() { 1 } else { 0 } }
#[inline(always)]
fn l_write_file(p: &LS, c: &LS) -> i64 {
    if let Some(parent) = std::path::Path::new(&p.text).parent() {
        if !parent.as_os_str().is_empty() {
            if let Err(e) = std::fs::create_dir_all(parent) {
                eprintln!("write_file {}: {e}", p.text);
                std::process::exit(1);
            }
        }
    }
    match std::fs::write(&p.text, &c.text) {
        Ok(()) => c.text.len() as i64,
        Err(e) => {
            eprintln!("write_file {}: {e}", p.text);
            std::process::exit(1);
        }
    }
}
#[inline(always)]
fn l_join_str(arr: &Arc<Vec<LS>>, sep: &LS) -> LS {
    let mut out = String::new();
    for (i, v) in arr.iter().enumerate() {
        if i > 0 { out.push_str(&sep.text); }
        out.push_str(&v.text);
    }
    ls_of(out)
}
#[inline(always)]
fn l_split_str(s: &LS, sep: &LS) -> Arc<Vec<LS>> {
    if sep.text.is_empty() { return Arc::new(vec![ls_of(s.text.clone())]); }
    Arc::new(s.text.split(&sep.text).map(|p| ls_of(p.to_string())).collect())
}
#[inline(always)]
fn fnv_hex_str(text: &str) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in text.as_bytes() { h ^= *b as u64; h = h.wrapping_mul(0x100000001b3); }
    let mut h2: u64 = 0x84222325cbf29ce4;
    for b in text.as_bytes().iter().rev() { h2 ^= *b as u64; h2 = h2.wrapping_mul(0x100000001b3); }
    format!("{h:016x}{h2:016x}")
}
#[inline(always)]

fn sip_round_s(v: &mut [u64; 4]) {
    v[0] = v[0].wrapping_add(v[1]); v[1] = v[1].rotate_left(13); v[1] ^= v[0]; v[0] = v[0].rotate_left(32);
    v[2] = v[2].wrapping_add(v[3]); v[3] = v[3].rotate_left(16); v[3] ^= v[2];
    v[0] = v[0].wrapping_add(v[3]); v[3] = v[3].rotate_left(21); v[3] ^= v[0];
    v[2] = v[2].wrapping_add(v[1]); v[1] = v[1].rotate_left(17); v[1] ^= v[2]; v[2] = v[2].rotate_left(32);
}
fn sip24_s(key: &[u8; 16], msg: &[u8]) -> u64 {
    let mut k0b = [0u8; 8]; k0b.copy_from_slice(&key[0..8]);
    let mut k1b = [0u8; 8]; k1b.copy_from_slice(&key[8..16]);
    let k0 = u64::from_le_bytes(k0b);
    let k1 = u64::from_le_bytes(k1b);
    let mut v: [u64; 4] = [
        0x736f6d6570736575u64 ^ k0, 0x646f72616e646f6d ^ k1,
        0x6c7967656e657261 ^ k0, 0x7465646279746573 ^ k1,
    ];
    let mut i = 0usize;
    while i + 8 <= msg.len() {
        let mut mb = [0u8; 8]; mb.copy_from_slice(&msg[i..i + 8]);
        let m = u64::from_le_bytes(mb);
        v[3] ^= m; sip_round_s(&mut v); sip_round_s(&mut v); v[0] ^= m;
        i += 8;
    }
    let mut tail = [0u8; 8];
    tail[..msg.len() - i].copy_from_slice(&msg[i..]);
    let mut b = ((msg.len() as u64) & 0xff) << 56;
    b |= u64::from_le_bytes(tail);
    v[3] ^= b; sip_round_s(&mut v); sip_round_s(&mut v); v[0] ^= b;
    v[2] ^= 0xff; sip_round_s(&mut v); sip_round_s(&mut v); sip_round_s(&mut v); sip_round_s(&mut v);
    v[0] ^ v[1] ^ v[2] ^ v[3]
}
fn cache_ckey_s() -> [u8; 32] {
    static K: std::sync::OnceLock<[u8; 32]> = std::sync::OnceLock::new();
    *K.get_or_init(|| {
        let p = "lucky/.cache_key";
        if let Ok(s) = std::fs::read_to_string(p) {
            let t = s.trim();
            if t.len() == 64 {
                let mut k = [0u8; 32];
                let mut ok = true;
                for i in 0..32 {
                    match u8::from_str_radix(&t[i * 2..i * 2 + 2], 16) { Ok(v) => k[i] = v, Err(_) => { ok = false; break; } }
                }
                if ok { return k; }
            }
        }
        let _ = std::fs::create_dir_all("lucky");
        let _ = std::fs::set_permissions("lucky", std::os::unix::fs::PermissionsExt::from_mode(0o700));
        let mut k = [0u8; 32];
        {
            use std::io::Read;
            if let Ok(mut f) = std::fs::File::open("/dev/urandom") { let _ = f.read_exact(&mut k); }
        }
        if k.iter().all(|x| *x == 0) {
            let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(0);
            let p2 = std::process::id() as u64;
            for i in 0..32 { k[i] = ((t.wrapping_mul(i as u64 + 1) ^ p2.rotate_left((i % 64) as u32)) >> ((i % 8) * 8)) as u8; }
        }
        let hex: String = k.iter().map(|b| format!("{:02x}", b)).collect();
        let tmp = format!("lucky/.cache_key.tmp.{}", std::process::id());
        {
            use std::io::Write;
            use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
            if let Ok(mut f) = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&tmp) {
                let _ = f.write_all(hex.as_bytes());
            }
            let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600));
        }
        let _ = std::fs::rename(&tmp, p);
        let _ = std::fs::set_permissions(p, std::os::unix::fs::PermissionsExt::from_mode(0o600));
        k
    })
}
fn cache_mac_s(body: &str) -> String {
    let k = cache_ckey_s();
    let mut a = [0u8; 16]; a.copy_from_slice(&k[0..16]);
    let mut b = [0u8; 16]; b.copy_from_slice(&k[16..32]);
    format!("{:016x}{:016x}", sip24_s(&a, body.as_bytes()), sip24_s(&b, body.as_bytes()))
}
fn cache_pack_s(body: &str) -> String {
    format!(";LUCK3 {} {}\n{}", body.len(), cache_mac_s(body), body)
}
fn cache_unpack_s(raw: &str) -> String {
    let rest = match raw.strip_prefix(";LUCK3 ") { Some(r) => r, None => return String::new() };
    let nl = match rest.find('\n') { Some(i) => i, None => return String::new() };
    let hdr = &rest[..nl];
    let body = &rest[nl + 1..];
    let mut it = hdr.split_whitespace();
    let len: usize = match it.next().and_then(|x| x.parse().ok()) { Some(v) => v, None => return String::new() };
    let hash = match it.next() { Some(h) => h, None => return String::new() };
    if body.len() != len || cache_mac_s(body) != hash { return String::new(); }
    body.to_string()
}
fn cache_write_atomic_s(path: &str, body: &str) -> bool {
    let _ = std::fs::create_dir_all("lucky");
    let packed = cache_pack_s(body);
    let tmp = format!("{path}.tmp.{}", std::process::id());
    {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        match std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&tmp) {
            Ok(mut f) => { if f.write_all(packed.as_bytes()).is_err() { let _ = std::fs::remove_file(&tmp); return false; } }
            Err(_) => { let _ = std::fs::remove_file(&tmp); return false; }
        }
    }
    if std::fs::rename(&tmp, path).is_err() { let _ = std::fs::remove_file(&tmp); return false; }
    true
}
fn cache_read_valid_s(path: &str) -> String {
    std::fs::read_to_string(path).map(|r| cache_unpack_s(&r)).unwrap_or_default()
}
#[inline(always)]
fn l_hash_str(s: &LS) -> LS { l_str_of(&fnv_hex_str(&s.text)) }
#[inline(always)]
fn l_token_cache_key(toks: &Arc<Vec<LS>>, kinds: &Arc<Vec<i64>>) -> LS {
    let mut h: u64 = 0xcbf29ce484222325;
    for i in 0..toks.len() {
        for b in toks[i].text.as_bytes() { h ^= *b as u64; h = h.wrapping_mul(0x100000001b3); }
        h ^= 0x1f; h = h.wrapping_mul(0x100000001b3);
        if let Some(k) = kinds.get(i) { for b in k.to_string().as_bytes() { h ^= *b as u64; h = h.wrapping_mul(0x100000001b3); } }
        h ^= 0x1e; h = h.wrapping_mul(0x100000001b3);
    }
    l_str_of(&format!("tok|{h:016x}"))
}
#[inline(always)]
fn l_cache_get(s: &LS) -> LS {
    if std::env::var("LUCK_CACHE").unwrap_or_default() != "1" { return ls_new(); }
    let path = format!("lucky/hull_v3_{}.lasm", fnv_hex_str(&s.text));
    l_str_of(&cache_read_valid_s(&path))
}
#[inline(always)]
fn l_cache_put(k: &LS, body: &LS) -> i64 {
    if std::env::var("LUCK_CACHE").unwrap_or_default() != "1" { return 0; }
    let _ = std::fs::create_dir_all("lucky");
    let path = format!("lucky/hull_v3_{}.lasm", fnv_hex_str(&k.text));
    if cache_write_atomic_s(&path, &body.text) { 1 } else { 0 }
}
#[inline(always)]
fn lex_next_typed(sv: &Sd, start: usize) -> (usize, String, i64) {
    let n = sv.clen();
    let mut i = start.min(n);
    loop {
        if i >= n { return (n, String::new(), 23); }
        let cl = sv.char_at(i).map(cc_of).unwrap_or(0);
        if cl == 0 { i = sv.scan_str(i, " \t\n\r;", true); }
        else if cl == 5 { i = sv.scan_str(i, "\n", false); }
        else if cl == 4 {
            if i + 1 < n && sv.char_at(i + 1).map(cc_of) == Some(4) { i = sv.scan_str(i, "\n", false); }
            else { return (i + 1, "/".to_string(), 12); }
        } else { break; }
    }
    let cl = sv.char_at(i).map(cc_of).unwrap_or(6);
    if cl == 1 {
        let j = sv.scan_str(i, "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789_", true);
        return (j, sv.slice_chars(i, j), 0);
    }
    if cl == 2 {
        let j = sv.scan_str(i, "0123456789", true);
        return (j, sv.slice_chars(i, j), 1);
    }
    if cl == 3 {
        let mut t = String::from("\"");
        let mut j = i + 1;
        while j < n {
            let k = sv.scan_str(j, "\"\\", false);
            t.push_str(&sv.slice_chars(j, k));
            if k >= n { j = k; break; }
            if sv.char_at(k) == Some('\\') && k + 1 < n { t.push_str(&sv.slice_chars(k, k + 2)); j = k + 2; }
            else { j = k; break; }
        }
        t.push('"');
        return (j + 1, t, 2);
    }
    let c1 = sv.char_at(i).map(|c| c.to_string()).unwrap_or_default();
    if i + 1 < n {
        let c2 = sv.char_at(i + 1).map(|c| c.to_string()).unwrap_or_default();
        let two = format!("{c1}{c2}");
        let two_kind = match two.as_str() { "==" => Some(3), "!=" => Some(4), "<=" => Some(6), ">=" => Some(8), _ => None };
        if let Some(kd) = two_kind { return (i + 2, two, kd); }
    }
    let kd = match c1.as_str() {
        "<" => 5, ">" => 7, "+" => 9, "-" => 10, "*" => 11, "/" => 12, "%" => 13,
        "(" => 14, ")" => 15, "[" => 16, "]" => 17, "{" => 18, "}" => 19,
        "," => 20, "." => 21, "=" => 22, _ => 23,
    };
    (i + 1, c1, kd)
}
#[inline(always)]
fn l_next_token(s: &LS, start: i64) -> (i64, LS, i64) {
    let (n, t, k) = lex_next_typed(s, start as usize);
    (n as i64, ls_of(t), k)
}
#[inline(always)]
#[inline(always)]
fn quotes_balanced_typed(t: &str) -> bool {
    let mut in_str = false;
    let mut esc = false;
    let mut in_comment = false;
    for ch in t.chars() {
        if in_comment { if ch == '\n' { in_comment = false; } continue; }
        if in_str {
            if esc { esc = false; }
            else if ch == '\\' { esc = true; }
            else if ch == '"' { in_str = false; }
        } else if ch == '"' { in_str = true; }
        else if ch == '#' { in_comment = true; }
    }
    !in_str
}
#[inline(always)]
fn lex_chunk_typed(chunk: &str) -> (Vec<LS>, Vec<i64>) {
    let sd = Sd::new(chunk.to_string());
    let cn = sd.clen();
    let mut toks: Vec<LS> = Vec::new();
    let mut kinds: Vec<i64> = Vec::new();
    let mut i = 0usize;
    while i < cn {
        let (next, tok, kd) = lex_next_typed(&sd, i);
        if next <= i { break; }
        i = next;
        if !tok.is_empty() { toks.push(ls_of(tok)); kinds.push(kd); }
    }
    (toks, kinds)
}
fn l_tokenize_all(s: &LS) -> (Arc<Vec<LS>>, Arc<Vec<i64>>, Arc<Vec<i64>>) {
    let text = &s.text;
    let total = text.len();
    let threads = std::thread::available_parallelism().map(|x| x.get()).unwrap_or(1).min(4);
    if total >= 1_000_000 && threads > 1 {
        let mut cuts: Vec<usize> = vec![0];
        for k in 1..threads {
            let target = total * k / threads;
            let mut pos = target;
            while pos < total && text.as_bytes()[pos] != b'\n' { pos += 1; }
            if pos < total { pos += 1; }
            if pos > *cuts.last().unwrap() && pos < total { cuts.push(pos); }
        }
        cuts.push(total);
        let mut ok = true;
        for w in cuts.windows(2) {
            if !quotes_balanced_typed(&text[w[0]..w[1]]) { ok = false; break; }
        }
        if ok && cuts.len() > 2 {
            let mut pieces: Vec<(Vec<LS>, Vec<i64>)> = Vec::new();
            std::thread::scope(|scope| {
                let mut handles = Vec::new();
                for w in cuts.windows(2) {
                    let chunk = &text[w[0]..w[1]];
                    handles.push(scope.spawn(move || lex_chunk_typed(chunk)));
                }
                let mut got: Vec<Option<(Vec<LS>, Vec<i64>)>> = Vec::new();
                for h in handles { got.push(h.join().ok()); }
                if got.iter().all(|x| x.is_some()) {
                    for g in got { pieces.push(g.unwrap()); }
                } else { pieces.clear(); }
            });
            if !pieces.is_empty() {
                let cap: usize = pieces.iter().map(|p| p.0.len()).sum();
                let mut toks: Vec<LS> = Vec::with_capacity(cap);
                let mut kinds: Vec<i64> = Vec::with_capacity(cap);
                for (mut t, mut k) in pieces { toks.append(&mut t); kinds.append(&mut k); }
                let mut ends: Vec<i64> = vec![-1; toks.len()];
                let mut stack: Vec<usize> = Vec::new();
                for (i, t) in toks.iter().enumerate() {
                    if t.text == "{" { stack.push(i); }
                    else if t.text == "}" { if let Some(o) = stack.pop() { ends[o] = i as i64; } }
                }
                return (Arc::new(toks), Arc::new(kinds), Arc::new(ends));
            }
        }
    }
    let n = s.clen();
    let mut toks: Vec<LS> = Vec::new();
    let mut kinds: Vec<i64> = Vec::new();
    let mut ends: Vec<i64> = Vec::new();
    let mut stack: Vec<usize> = Vec::new();
    let mut i = 0usize;
    while i < n {
        let (next, tok, kd) = lex_next_typed(s, i);
        if next <= i { break; }
        i = next;
        if !tok.is_empty() {
            let idx = toks.len();
            if tok == "{" { stack.push(idx); }
            else if tok == "}" { if let Some(o) = stack.pop() { ends[o] = idx as i64; } }
            ends.push(-1);
            toks.push(ls_of(tok));
            kinds.push(kd);
        }
    }
    (Arc::new(toks), Arc::new(kinds), Arc::new(ends))
}
#[inline(always)]
fn l_brace_pairs(toks: &Arc<Vec<LS>>) -> Arc<Vec<i64>> {
    let mut ends: Vec<i64> = vec![-1; toks.len()];
    let mut stack: Vec<usize> = Vec::new();
    for (i, t) in toks.iter().enumerate() {
        if t.text == "{" { stack.push(i); }
        else if t.text == "}" { if let Some(o) = stack.pop() { ends[o] = i as i64; } }
    }
    Arc::new(ends)
}
#[inline(always)]
fn fn_key_for_typed(toks: &[LS], start: usize, end: usize, sig: &str) -> String {
    let mut buf = String::new();
    buf.push_str(sig);
    buf.push('\u{1f}');
    let e = end.min(toks.len());
    let s0 = start.min(e);
    for idx in s0..e { buf.push_str(&toks[idx].text); buf.push('\u{1e}'); }
    format!("fnv1:{}", fnv_hex_str(&buf))
}
#[inline(always)]
fn tk_upd(h: &mut u64, h2: &mut u64, bytes: &[u8]) {
    for b in bytes {
        *h ^= *b as u64; *h = h.wrapping_mul(0x100000001b3);
        *h2 ^= (*b as u64).wrapping_add(0x9e); *h2 = h2.wrapping_mul(0x100000001b3);
    }
}
#[inline(always)]
fn tk_hash_tok(h: &mut u64, h2: &mut u64, bytes: &[u8], kind: i64) {
    tk_upd(h, h2, bytes);
    tk_upd(h, h2, &[0x1f]);
    tk_upd(h, h2, kind.to_string().as_bytes());
    tk_upd(h, h2, &[0x1e]);
}
fn l_token_key_scan(s: &LS) -> LS {
    if std::env::var("LUCK_CACHE").unwrap_or_default() != "1" { return ls_new(); }
    let b = s.text.as_bytes();
    let n = b.len();
    let mut h: u64 = 0xcbf29ce484222325;
    let mut h2: u64 = 0x84222325cbf29ce4;
    let mut ntoks: u64 = 0;
    let mut i = 0usize;
    let is_word = |c: u8| (c.is_ascii_alphanumeric() || c == b'_');
    while i < n {
        let c = b[i];
        if c == b' ' || c == b'\t' || c == b'\n' || c == b'\r' || c == b';' { i += 1; continue; }
        if c == b'#' { while i < n && b[i] != b'\n' { i += 1; } continue; }
        if c == b'/' && i + 1 < n && b[i + 1] == b'/' { while i < n && b[i] != b'\n' { i += 1; } continue; }
        if c == b'"' {
            let start = i;
            i += 1;
            let mut closed = false;
            while i < n {
                if b[i] == b'\\' && i + 1 < n { i += 2; }
                else if b[i] == b'"' { i += 1; closed = true; break; }
                else { i += 1; }
            }
            if !closed { return ls_new(); }
            tk_hash_tok(&mut h, &mut h2, &b[start..i], 2);
            ntoks += 1;
            continue;
        }
        if c >= 0x80 { return ls_new(); }
        if c.is_ascii_alphabetic() || c == b'_' {
            let start = i;
            while i < n && is_word(b[i]) { i += 1; }
            tk_hash_tok(&mut h, &mut h2, &b[start..i], 0);
            ntoks += 1;
            continue;
        }
        if c.is_ascii_digit() {
            let start = i;
            while i < n && b[i].is_ascii_digit() { i += 1; }
            tk_hash_tok(&mut h, &mut h2, &b[start..i], 1);
            ntoks += 1;
            continue;
        }
        let two = if i + 1 < n { Some((c, b[i + 1])) } else { None };
        if let Some((c1, c2)) = two {
            let k2 = match (c1, c2) {
                (b'=', b'=') => Some(3i64), (b'!', b'=') => Some(4),
                (b'<', b'=') => Some(6), (b'>', b'=') => Some(8),
                _ => None,
            };
            if let Some(k) = k2 { tk_hash_tok(&mut h, &mut h2, &b[i..i + 2], k); ntoks += 1; i += 2; continue; }
        }
        let k = match c {
            b'<' => 5, b'>' => 7, b'+' => 9, b'-' => 10, b'*' => 11, b'/' => 12, b'%' => 13,
            b'(' => 14, b')' => 15, b'[' => 16, b']' => 17, b'{' => 18, b'}' => 19,
            b',' => 20, b'.' => 21, b'=' => 22, _ => 23,
        };
        tk_hash_tok(&mut h, &mut h2, &b[i..i + 1], k);
        ntoks += 1;
        i += 1;
    }
    tk_upd(&mut h, &mut h2, &ntoks.to_le_bytes());
    l_str_of(&format!("tok|{h:016x}{h2:016x}"))
}
#[inline(always)]
fn l_fn_span_key(toks: &Arc<Vec<LS>>, start: i64, end: i64, extra: &LS) -> LS {
    l_str_of(&fn_key_for_typed(toks, start as usize, end as usize, &extra.text))
}
#[inline(always)]
fn l_cache_get_many(keys: &Arc<Vec<LS>>) -> Arc<Vec<LS>> {
    let enabled = std::env::var("LUCK_CACHE").unwrap_or_default() == "1";
    Arc::new(keys.iter().map(|k| {
        if !enabled { ls_new() } else {
            let path = format!("lucky/hull_v3_{}.lasm", fnv_hex_str(&k.text));
            l_str_of(&cache_read_valid_s(&path))
        }
    }).collect())
}
#[inline(always)]
fn l_fn_cache_blocks(toks: &Arc<Vec<LS>>, names: &Arc<Vec<LS>>, params: &Arc<Vec<Arc<Vec<LS>>>>, starts: &Arc<Vec<i64>>, ends: &Arc<Vec<i64>>) -> Arc<Vec<LS>> {
    let n = names.len();
    if n == 0 { return Arc::new(Vec::new()); }
    let enabled = std::env::var("LUCK_CACHE").unwrap_or_default() == "1";
    if !enabled { return Arc::new(vec![ls_new(); n]); }
    let mut keys: Vec<String> = Vec::with_capacity(n);
    for i in 0..n {
        let mut sig = String::from("FUNC ");
        sig.push_str(&names[i].text);
        if let Some(ps) = params.get(i) { for p in ps.iter() { sig.push(' '); sig.push_str(&p.text); } }
        let st = starts.get(i).copied().unwrap_or(0) as usize;
        let en = ends.get(i).copied().unwrap_or(0) as usize;
        keys.push(fn_key_for_typed(toks, st, en, &sig));
    }
    let mut out: Vec<LS> = vec![ls_new(); n];
    let threads = std::thread::available_parallelism().map(|x| x.get()).unwrap_or(1).min(4).min(n);
    let per = (n + threads - 1) / threads;
    std::thread::scope(|scope| {
        for (out_chunk, key_chunk) in out.chunks_mut(per).zip(keys.chunks(per)) {
            scope.spawn(move || {
                for (o, k) in out_chunk.iter_mut().zip(key_chunk.iter()) {
                    let path = format!("lucky/hull_v3_{}.lasm", fnv_hex_str(k));
                    *o = l_str_of(&cache_read_valid_s(&path));
                }
            });
        }
    });
    let _ = toks;
    Arc::new(out)
}
#[inline(always)]
fn l_fn_cache_save(toks: &Arc<Vec<LS>>, name: &LS, params: &Arc<Vec<LS>>, start: i64, end: i64, block: &LS) -> i64 {
    if std::env::var("LUCK_CACHE").unwrap_or_default() != "1" { return 0; }
    let mut sig = String::from("FUNC ");
    sig.push_str(&name.text);
    for p in params.iter() { sig.push(' '); sig.push_str(&p.text); }
    let key = fn_key_for_typed(toks, start as usize, end as usize, &sig);
    let _ = std::fs::create_dir_all("lucky");
    let path = format!("lucky/hull_v3_{}.lasm", fnv_hex_str(&key));
    if cache_write_atomic_s(&path, &block.text) { 1 } else { 0 }
}
fn par_map_state<T, R, F>(base: &T, items: &[i64], f: F) -> Vec<R>
where
    T: Clone + Send + Sync,
    R: Send,
    F: Fn(&mut T, i64) -> R + Sync + Send + Copy,
{
    let n = items.len();
    if n == 0 { return Vec::new(); }
    let threads = std::thread::available_parallelism().map(|x| x.get()).unwrap_or(1).min(4).min(n);
    let per = (n + threads - 1) / threads;
    let mut chunks: Vec<Vec<i64>> = Vec::new();
    let mut i = 0usize;
    while i < n {
        let e = (i + per).min(n);
        chunks.push(items[i..e].to_vec());
        i = e;
    }
    let mut parts: Vec<(usize, Vec<R>)> = Vec::new();
    std::thread::scope(|scope| {
        let mut handles = Vec::new();
        for (ci, chunk) in chunks.into_iter().enumerate() {
            handles.push(scope.spawn(move || {
                let mut st = base.clone();
                let mut out: Vec<R> = Vec::with_capacity(chunk.len());
                for it in chunk {
                    out.push(f(&mut st, it));
                }
                (ci, out)
            }));
        }
        for h in handles {
            if let Ok(p) = h.join() { parts.push(p); }
        }
    });
    parts.sort_by_key(|p| p.0);
    let mut out = Vec::with_capacity(n);
    for (_, mut v) in parts { out.append(&mut v); }
    out
}
"#;
