use std::collections::BTreeMap;

use crate::analyzer::Analysis;
use crate::ast::*;
use crate::fraction::Fraction;
use crate::LangError;

#[derive(Clone, Debug, PartialEq)]
pub enum AsmInstr {
    Field(String, Vec<Fraction>),
    Region(String, Vec<usize>),
    Snapshot(String, String),
    Mu(String, Fraction),
    Kappa(Fraction),
    Flatten(String, Option<String>),
    Update(String, String, String, Option<String>),
    Push(Fraction),
    LoadGlobal(String),
    LoadLocal(String),
    StoreGlobal(String),
    StoreLocal(String),
    Add,
    Sub,
    Mul,
    Div,
    Neg,
    Abs,
    Min,
    Max,
    Closure,
    SpinorSign,
    Threshold,
    Floor,
    Pass3,
    Pow,
    Det2,
    ProperTime,
    FlowDeviation,
    GordonTT,
    GordonProperTime,
    DefectMu,
    Capacity,
    HoloOk,
    MinDepth,
    FreqDepth,
    EnergyMin,
    MinEnergyBudget,
    Rank2MassSq,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    Not,
    And,
    Or,
    Jmp(String),
    Jz(String),
    Jnz(String),
    Func(String, Vec<String>),
    Label(String),
    Call(String, usize),
    Ret,
    Halt,
    Print,
    PrintNamed(String),
    PrintField(String),
    AssertTrue,
    AssertField(String, bool, Vec<Fraction>),
    PushMu(String),
    PushMassFactor(String),
    PushRci(String),
    PushEnergy(String, Option<String>),
    PushProgress(String, String, Option<String>),
    PushCost,
    PushSteps,
    PushKappa,
}

impl AsmInstr {
    pub fn render(&self) -> String {
        let vals = |xs: &[Fraction]| xs.iter().map(|x| x.display_exact()).collect::<Vec<_>>().join(" ");
        match self {
            AsmInstr::Field(name, xs) => format!("FIELD {name} {}", vals(xs)),
            AsmInstr::Region(name, xs) => {
                let parts: Vec<String> = xs.iter().map(|i| i.to_string()).collect();
                format!("REGION {name} {}", parts.join(" "))
            }
            AsmInstr::Snapshot(name, src) => format!("SNAPSHOT {name} {src}"),
            AsmInstr::Mu(name, v) => format!("MU {name} {}", v.display_exact()),
            AsmInstr::Kappa(v) => format!("KAPPA {}", v.display_exact()),
            AsmInstr::Flatten(r, f) => match f {
                Some(f) => format!("FLATTEN {r} {f}"),
                None => format!("FLATTEN {r}"),
            },
            AsmInstr::Update(m, r, s, f) => match f {
                Some(f) => format!("UPDATE {m} {r} {s} {f}"),
                None => format!("UPDATE {m} {r} {s}"),
            },
            AsmInstr::Push(v) => format!("PUSH {}", v.display_exact()),
            AsmInstr::LoadGlobal(n) => format!("LOAD_GLOBAL {n}"),
            AsmInstr::LoadLocal(n) => format!("LOAD_LOCAL {n}"),
            AsmInstr::StoreGlobal(n) => format!("STORE_GLOBAL {n}"),
            AsmInstr::StoreLocal(n) => format!("STORE_LOCAL {n}"),
            AsmInstr::Add => "ADD".to_string(),
            AsmInstr::Sub => "SUB".to_string(),
            AsmInstr::Mul => "MUL".to_string(),
            AsmInstr::Div => "DIV".to_string(),
            AsmInstr::Neg => "NEG".to_string(),
            AsmInstr::Abs => "ABS".to_string(),
            AsmInstr::Min => "MIN".to_string(),
            AsmInstr::Max => "MAX".to_string(),
            AsmInstr::Closure => "CLOSURE".to_string(),
            AsmInstr::SpinorSign => "SPINOR_SIGN".to_string(),
            AsmInstr::Threshold => "THRESHOLD".to_string(),
            AsmInstr::Floor => "FLOOR".to_string(),
            AsmInstr::Pass3 => "PASS3".to_string(),
            AsmInstr::Pow => "POW".to_string(),
            AsmInstr::Det2 => "DET2".to_string(),
            AsmInstr::ProperTime => "PROPER_TIME".to_string(),
            AsmInstr::FlowDeviation => "FLOW_DEVIATION".to_string(),
            AsmInstr::GordonTT => "GORDON_TT".to_string(),
            AsmInstr::GordonProperTime => "GORDON_PROPER_TIME".to_string(),
            AsmInstr::DefectMu => "DEFECT_MU".to_string(),
            AsmInstr::Capacity => "CAPACITY".to_string(),
            AsmInstr::HoloOk => "HOLO_OK".to_string(),
            AsmInstr::MinDepth => "MIN_DEPTH".to_string(),
            AsmInstr::FreqDepth => "FREQ_DEPTH".to_string(),
            AsmInstr::EnergyMin => "ENERGY_MIN".to_string(),
            AsmInstr::MinEnergyBudget => "MIN_ENERGY_BUDGET".to_string(),
            AsmInstr::Rank2MassSq => "RANK2_MASS_SQ".to_string(),
            AsmInstr::Eq => "EQ".to_string(),
            AsmInstr::Ne => "NE".to_string(),
            AsmInstr::Lt => "LT".to_string(),
            AsmInstr::Le => "LE".to_string(),
            AsmInstr::Gt => "GT".to_string(),
            AsmInstr::Ge => "GE".to_string(),
            AsmInstr::Not => "NOT".to_string(),
            AsmInstr::And => "AND".to_string(),
            AsmInstr::Or => "OR".to_string(),
            AsmInstr::Jmp(l) => format!("JMP {l}"),
            AsmInstr::Jz(l) => format!("JZ {l}"),
            AsmInstr::Jnz(l) => format!("JNZ {l}"),
            AsmInstr::Func(name, params) => {
                if params.is_empty() {
                    format!("FUNC {name}")
                } else {
                    format!("FUNC {name} {}", params.join(" "))
                }
            }
            AsmInstr::Label(l) => format!("LABEL {l}"),
            AsmInstr::Call(name, argc) => format!("CALL {name} {argc}"),
            AsmInstr::Ret => "RET".to_string(),
            AsmInstr::Halt => "HALT".to_string(),
            AsmInstr::Print => "PRINT".to_string(),
            AsmInstr::PrintNamed(label) => format!("PRINT_NAMED {}", quote_asm(label)),
            AsmInstr::PrintField(name) => format!("PRINT_FIELD {name}"),
            AsmInstr::AssertTrue => "ASSERT_TRUE".to_string(),
            AsmInstr::AssertField(name, eq, xs) => {
                format!("ASSERT_FIELD {name} {} {}", if *eq { "EQ" } else { "NE" }, vals(xs))
            }
            AsmInstr::PushMu(m) => format!("PUSH_MU {m}"),
            AsmInstr::PushMassFactor(m) => format!("PUSH_MASSFACTOR {m}"),
            AsmInstr::PushRci(m) => format!("PUSH_RCI {m}"),
            AsmInstr::PushEnergy(r, f) => match f {
                Some(f) => format!("PUSH_ENERGY {r} {f}"),
                None => format!("PUSH_ENERGY {r}"),
            },
            AsmInstr::PushProgress(r, s, f) => match f {
                Some(f) => format!("PUSH_PROGRESS {r} {s} {f}"),
                None => format!("PUSH_PROGRESS {r} {s}"),
            },
            AsmInstr::PushCost => "PUSH_COST".to_string(),
            AsmInstr::PushSteps => "PUSH_STEPS".to_string(),
            AsmInstr::PushKappa => "PUSH_KAPPA".to_string(),
        }
    }
}

fn quote_asm(s: &str) -> String {
    let mut out = String::from("\"");
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            _ => out.push(ch),
        }
    }
    out.push('"');
    out
}

pub fn render_asm(instrs: &[AsmInstr]) -> String {
    let mut out = String::new();
    for ins in instrs {
        out.push_str(&ins.render());
        out.push('\n');
    }
    out
}

// ───────────────────────────── compiler ─────────────────────────────

#[derive(Clone, Debug)]
enum Slot {
    Global(String),
    Local(String),
}

#[derive(Clone, Debug)]
struct LoopCtx {
    break_label: String,
    continue_label: String,
}

struct Compiler<'a> {
    _analysis: &'a Analysis,
    instrs: Vec<AsmInstr>,
    label_id: usize,
    temp_id: usize,
    var_id: usize,
    in_function: bool,
    scopes: Vec<BTreeMap<String, Slot>>,
    loops: Vec<LoopCtx>,
}

impl<'a> Compiler<'a> {
    fn new(analysis: &'a Analysis) -> Self {
        Self {
            _analysis: analysis,
            instrs: Vec::new(),
            label_id: 0,
            temp_id: 0,
            var_id: 0,
            in_function: false,
            scopes: Vec::new(),
            loops: Vec::new(),
        }
    }

    fn new_label(&mut self, prefix: &str) -> String {
        let id = self.label_id;
        self.label_id += 1;
        format!("{prefix}_{id}")
    }

    fn emit(&mut self, ins: AsmInstr) {
        self.instrs.push(ins);
    }

    fn declare(&mut self, name: &str) -> Slot {
        let id = self.var_id;
        self.var_id += 1;
        let key = format!("__v{id}_{name}");
        let slot = if self.in_function {
            Slot::Local(key)
        } else {
            Slot::Global(key)
        };
        self.scopes
            .last_mut()
            .expect("compiler scope stack is never empty")
            .insert(name.to_string(), slot.clone());
        slot
    }

    fn resolve(&self, name: &str, line: usize) -> Result<Slot, LangError> {
        for scope in self.scopes.iter().rev() {
            if let Some(slot) = scope.get(name) {
                return Ok(slot.clone());
            }
        }
        Err(LangError::at(line, format!("unknown variable {name:?}")))
    }

    fn emit_store_slot(&mut self, slot: &Slot) {
        match slot {
            Slot::Global(key) => self.emit(AsmInstr::StoreGlobal(key.clone())),
            Slot::Local(key) => self.emit(AsmInstr::StoreLocal(key.clone())),
        }
    }

    fn emit_load_slot(&mut self, slot: &Slot) {
        match slot {
            Slot::Global(key) => self.emit(AsmInstr::LoadGlobal(key.clone())),
            Slot::Local(key) => self.emit(AsmInstr::LoadLocal(key.clone())),
        }
    }

    fn compile_block(&mut self, stmts: &[Stmt], new_scope: bool) -> Result<(), LangError> {
        if new_scope {
            self.scopes.push(BTreeMap::new());
        }
        for st in stmts {
            self.compile_stmt(st)?;
        }
        if new_scope {
            self.scopes.pop();
        }
        Ok(())
    }

    fn compile_stmt(&mut self, st: &Stmt) -> Result<(), LangError> {
        match st {
            Stmt::FieldDecl { name, values, .. } => {
                self.emit(AsmInstr::Field(name.clone(), values.clone()));
            }
            Stmt::RegionDecl { name, indices, .. } => {
                self.emit(AsmInstr::Region(name.clone(), indices.clone()));
            }
            Stmt::SnapshotDecl { name, source, .. } => {
                self.emit(AsmInstr::Snapshot(name.clone(), source.clone()));
            }
            Stmt::MuDecl { name, value, .. } => {
                self.emit(AsmInstr::Mu(name.clone(), *value));
            }
            Stmt::ParamDecl { name, value, line } => {
                if name != "kappa" {
                    return Err(LangError::at(*line, format!("unknown parameter {name:?}")));
                }
                self.emit(AsmInstr::Kappa(*value));
            }
            Stmt::PhaseDecl { name, expr, .. } => {
                self.compile_expr(expr)?;
                let slot = self.declare(name);
                self.emit_store_slot(&slot);
            }
            Stmt::ShiftPhase { name, delta, line } => {
                let slot = self.resolve(name, *line)?;
                self.emit_load_slot(&slot);
                self.compile_expr(delta)?;
                self.emit(AsmInstr::Add);
                self.emit_store_slot(&slot);
            }
            Stmt::Flatten { region, field_name, .. } => {
                self.emit(AsmInstr::Flatten(region.clone(), field_name.clone()));
            }
            Stmt::UpdateMu { mu, region, snapshot, field_name, .. } => {
                self.emit(AsmInstr::Update(mu.clone(), region.clone(), snapshot.clone(), field_name.clone()));
            }
            Stmt::Let { name, expr, .. } => {
                self.compile_expr(expr)?;
                let slot = self.declare(name);
                self.emit_store_slot(&slot);
            }
            Stmt::Set { name, expr, line } => {
                self.compile_expr(expr)?;
                let slot = self.resolve(name, *line)?;
                self.emit_store_slot(&slot);
            }
            Stmt::Print { expr, .. } => match expr {
                Expr::Field(name, _) => self.emit(AsmInstr::PrintField(name.clone())),
                _ => {
                    self.compile_expr(expr)?;
                    self.emit(AsmInstr::PrintNamed(render_expr(expr)));
                }
            },
            Stmt::Assert { cond, .. } => {
                self.compile_bool(cond)?;
                self.emit(AsmInstr::AssertTrue);
            }
            Stmt::AssertField { name, op, values, .. } => {
                self.emit(AsmInstr::AssertField(name.clone(), op == "==", values.clone()));
            }
            Stmt::Repeat { count, body, .. } => {
                let tmp = format!("__rep_{}", self.temp_id);
                self.temp_id += 1;
                self.emit(AsmInstr::Push(Fraction::from_i128(*count as i128)));
                self.emit_store(&tmp);
                let start = self.new_label("rep");
                let step = self.new_label("rep_step");
                let end = self.new_label("rep_end");
                self.loops.push(LoopCtx {
                    break_label: end.clone(),
                    continue_label: step.clone(),
                });
                self.emit(AsmInstr::Label(start.clone()));
                self.compile_block(body, true)?;
                self.emit(AsmInstr::Label(step));
                self.emit_load(&tmp);
                self.emit(AsmInstr::Push(Fraction::one()));
                self.emit(AsmInstr::Sub);
                self.emit_store(&tmp);
                self.emit_load(&tmp);
                self.emit(AsmInstr::Jnz(start));
                self.emit(AsmInstr::Label(end));
                self.loops.pop();
            }
            Stmt::If { cond, then_body, else_body, .. } => {
                let else_lbl = self.new_label("else");
                let end_lbl = self.new_label("endif");
                self.compile_bool(cond)?;
                self.emit(AsmInstr::Jz(else_lbl.clone()));
                self.compile_block(then_body, true)?;
                self.emit(AsmInstr::Jmp(end_lbl.clone()));
                self.emit(AsmInstr::Label(else_lbl));
                self.compile_block(else_body, true)?;
                self.emit(AsmInstr::Label(end_lbl));
            }
            Stmt::While { cond, body, .. } => {
                let start = self.new_label("while");
                let end = self.new_label("endwhile");
                self.loops.push(LoopCtx {
                    break_label: end.clone(),
                    continue_label: start.clone(),
                });
                self.emit(AsmInstr::Label(start.clone()));
                self.compile_bool(cond)?;
                self.emit(AsmInstr::Jz(end.clone()));
                self.compile_block(body, true)?;
                self.emit(AsmInstr::Jmp(start));
                self.emit(AsmInstr::Label(end));
                self.loops.pop();
            }
            Stmt::For { var, start, end, inclusive, body, .. } => {
                let start_tmp = format!("__for_start_{}", self.temp_id);
                let end_tmp = format!("__for_end_{}", self.temp_id);
                self.temp_id += 1;
                // Range endpoints are evaluated once, left to right, in the
                // enclosing scope (so `for i in i..n` can read an outer i).
                self.compile_expr(start)?;
                self.emit_store(&start_tmp);
                self.compile_expr(end)?;
                self.emit_store(&end_tmp);

                self.scopes.push(BTreeMap::new());
                let var_slot = self.declare(var);
                self.emit_load(&start_tmp);
                self.emit_store_slot(&var_slot);

                let loop_lbl = self.new_label("for");
                let step_lbl = self.new_label("for_step");
                let end_lbl = self.new_label("for_end");
                self.loops.push(LoopCtx {
                    break_label: end_lbl.clone(),
                    continue_label: step_lbl.clone(),
                });
                self.emit(AsmInstr::Label(loop_lbl.clone()));
                self.emit_load_slot(&var_slot);
                self.emit_load(&end_tmp);
                self.emit(if *inclusive { AsmInstr::Le } else { AsmInstr::Lt });
                self.emit(AsmInstr::Jz(end_lbl.clone()));
                self.compile_block(body, false)?;
                self.emit(AsmInstr::Label(step_lbl));
                self.emit_load_slot(&var_slot);
                self.emit(AsmInstr::Push(Fraction::one()));
                self.emit(AsmInstr::Add);
                self.emit_store_slot(&var_slot);
                self.emit(AsmInstr::Jmp(loop_lbl));
                self.emit(AsmInstr::Label(end_lbl));
                self.loops.pop();
                self.scopes.pop();
            }
            Stmt::Break { line } => {
                let target = self
                    .loops
                    .last()
                    .map(|ctx| ctx.break_label.clone())
                    .ok_or_else(|| LangError::at(*line, "break is only allowed inside a loop"))?;
                self.emit(AsmInstr::Jmp(target));
            }
            Stmt::Continue { line } => {
                let target = self
                    .loops
                    .last()
                    .map(|ctx| ctx.continue_label.clone())
                    .ok_or_else(|| LangError::at(*line, "continue is only allowed inside a loop"))?;
                self.emit(AsmInstr::Jmp(target));
            }
            Stmt::Return { expr, .. } => {
                self.compile_expr(expr)?;
                self.emit(AsmInstr::Ret);
            }
            Stmt::FnDef(_) => {}
        }
        Ok(())
    }

    fn emit_store(&mut self, name: &str) {
        if self.in_function {
            self.emit(AsmInstr::StoreLocal(name.to_string()));
        } else {
            self.emit(AsmInstr::StoreGlobal(name.to_string()));
        }
    }

    fn emit_load(&mut self, name: &str) {
        if self.in_function {
            self.emit(AsmInstr::LoadLocal(name.to_string()));
        } else {
            self.emit(AsmInstr::LoadGlobal(name.to_string()));
        }
    }

    fn compile_bool(&mut self, expr: &BoolExpr) -> Result<(), LangError> {
        match expr {
            BoolExpr::Compare { left, op, right, .. } => {
                self.compile_expr(left)?;
                self.compile_expr(right)?;
                self.emit(match op {
                    CmpOp::Eq => AsmInstr::Eq,
                    CmpOp::Ne => AsmInstr::Ne,
                    CmpOp::Lt => AsmInstr::Lt,
                    CmpOp::Le => AsmInstr::Le,
                    CmpOp::Gt => AsmInstr::Gt,
                    CmpOp::Ge => AsmInstr::Ge,
                });
            }
            BoolExpr::Truthy { expr, .. } => {
                self.compile_expr(expr)?;
                self.emit(AsmInstr::Push(Fraction::zero()));
                self.emit(AsmInstr::Ne);
            }
            BoolExpr::Not(inner, _) => {
                self.compile_bool(inner)?;
                self.emit(AsmInstr::Not);
            }
            BoolExpr::And(left, right, _) => {
                let false_lbl = self.new_label("and_false");
                let end_lbl = self.new_label("and_end");
                self.compile_bool(left)?;
                self.emit(AsmInstr::Jz(false_lbl.clone()));
                self.compile_bool(right)?;
                self.emit(AsmInstr::Jmp(end_lbl.clone()));
                self.emit(AsmInstr::Label(false_lbl));
                self.emit(AsmInstr::Push(Fraction::zero()));
                self.emit(AsmInstr::Label(end_lbl));
            }
            BoolExpr::Or(left, right, _) => {
                let true_lbl = self.new_label("or_true");
                let end_lbl = self.new_label("or_end");
                self.compile_bool(left)?;
                self.emit(AsmInstr::Jnz(true_lbl.clone()));
                self.compile_bool(right)?;
                self.emit(AsmInstr::Jmp(end_lbl.clone()));
                self.emit(AsmInstr::Label(true_lbl));
                self.emit(AsmInstr::Push(Fraction::one()));
                self.emit(AsmInstr::Label(end_lbl));
            }
        }
        Ok(())
    }

    fn compile_expr(&mut self, expr: &Expr) -> Result<(), LangError> {
        match expr {
            Expr::Number(v, _) => self.emit(AsmInstr::Push(*v)),
            Expr::Var(name, line) => {
                let slot = self.resolve(name, *line)?;
                self.emit_load_slot(&slot);
            }
            Expr::Kappa(_) => self.emit(AsmInstr::PushKappa),
            Expr::Field(name, line) => {
                return Err(LangError::at(*line, format!("field {name:?} is not a scalar expression")));
            }
            Expr::Mu(name, _) => self.emit(AsmInstr::PushMu(name.clone())),
            Expr::MassFactor(name, _) => self.emit(AsmInstr::PushMassFactor(name.clone())),
            Expr::Rci(name, _) => self.emit(AsmInstr::PushRci(name.clone())),
            Expr::Energy { region, field_name, .. } => {
                self.emit(AsmInstr::PushEnergy(region.clone(), field_name.clone()));
            }
            Expr::Progress { region, source, field_name, .. } => {
                self.emit(AsmInstr::PushProgress(region.clone(), source.clone(), field_name.clone()));
            }
            Expr::Cost(_) => self.emit(AsmInstr::PushCost),
            Expr::Steps(_) => self.emit(AsmInstr::PushSteps),
            Expr::Neg(inner, _) => {
                self.compile_expr(inner)?;
                self.emit(AsmInstr::Neg);
            }
            Expr::Binary { op, left, right, .. } => {
                self.compile_expr(left)?;
                self.compile_expr(right)?;
                self.emit(match op {
                    BinOp::Add => AsmInstr::Add,
                    BinOp::Sub => AsmInstr::Sub,
                    BinOp::Mul => AsmInstr::Mul,
                    BinOp::Div => AsmInstr::Div,
                });
            }
            Expr::Call { name, args, line } => match name.as_str() {
                "abs" => {
                    if args.len() != 1 {
                        return Err(LangError::at(*line, "abs expects 1 argument"));
                    }
                    self.compile_expr(&args[0])?;
                    self.emit(AsmInstr::Abs);
                }
                "min" | "max" => {
                    if args.len() != 2 {
                        return Err(LangError::at(*line, format!("{name} expects 2 arguments")));
                    }
                    self.compile_expr(&args[0])?;
                    self.compile_expr(&args[1])?;
                    self.emit(if name == "min" { AsmInstr::Min } else { AsmInstr::Max });
                }
                "closure" | "spinor_sign" | "threshold" | "floor" => {
                    if args.len() != 1 {
                        return Err(LangError::at(*line, format!("{name} expects 1 argument")));
                    }
                    self.compile_expr(&args[0])?;
                    self.emit(match name.as_str() {
                        "closure" => AsmInstr::Closure,
                        "spinor_sign" => AsmInstr::SpinorSign,
                        "threshold" => AsmInstr::Threshold,
                        "floor" => AsmInstr::Floor,
                        _ => unreachable!(),
                    });
                }
                "pow" | "pass3" | "capacity" | "min_depth" | "gordon_tt" => {
                    if args.len() != 2 {
                        return Err(LangError::at(*line, format!("{name} expects 2 arguments")));
                    }
                    self.compile_expr(&args[0])?;
                    self.compile_expr(&args[1])?;
                    self.emit(match name.as_str() {
                        "pow" => AsmInstr::Pow,
                        "pass3" => AsmInstr::Pass3,
                        "capacity" => AsmInstr::Capacity,
                        "min_depth" => AsmInstr::MinDepth,
                        "gordon_tt" => AsmInstr::GordonTT,
                        _ => unreachable!(),
                    });
                }
                "proper_time" | "flow_deviation" | "defect_mu" | "freq_depth" => {
                    if args.len() != 3 {
                        return Err(LangError::at(*line, format!("{name} expects 3 arguments")));
                    }
                    for arg in args {
                        self.compile_expr(arg)?;
                    }
                    self.emit(match name.as_str() {
                        "proper_time" => AsmInstr::ProperTime,
                        "flow_deviation" => AsmInstr::FlowDeviation,
                        "defect_mu" => AsmInstr::DefectMu,
                        "freq_depth" => AsmInstr::FreqDepth,
                        _ => unreachable!(),
                    });
                }
                "det2" | "gordon_proper_time" | "rank2_mass_sq" | "holo_ok" | "energy_min" => {
                    if args.len() != 4 {
                        return Err(LangError::at(*line, format!("{name} expects 4 arguments")));
                    }
                    for arg in args {
                        self.compile_expr(arg)?;
                    }
                    self.emit(match name.as_str() {
                        "det2" => AsmInstr::Det2,
                        "gordon_proper_time" => AsmInstr::GordonProperTime,
                        "rank2_mass_sq" => AsmInstr::Rank2MassSq,
                        "holo_ok" => AsmInstr::HoloOk,
                        "energy_min" => AsmInstr::EnergyMin,
                        _ => unreachable!(),
                    });
                }
                "min_energy_budget" => {
                    if args.len() != 5 {
                        return Err(LangError::at(*line, "min_energy_budget expects 5 arguments"));
                    }
                    for arg in args {
                        self.compile_expr(arg)?;
                    }
                    self.emit(AsmInstr::MinEnergyBudget);
                }
                _ => {
                    for arg in args {
                        self.compile_expr(arg)?;
                    }
                    self.emit(AsmInstr::Call(name.clone(), args.len()));
                }
            },
        }
        Ok(())
    }

    fn compile_program(&mut self, program: &[Stmt]) -> Result<(), LangError> {
        let funcs: Vec<Function> = program
            .iter()
            .filter_map(|st| match st {
                Stmt::FnDef(f) => Some(f.clone()),
                _ => None,
            })
            .collect();
        // Main program has a root lexical scope. Declarations inside control-flow
        // blocks are block-scoped and do not leak into the root scope.
        self.in_function = false;
        self.scopes.clear();
        self.loops.clear();
        self.scopes.push(BTreeMap::new());
        for st in program {
            if !matches!(st, Stmt::FnDef(_)) {
                self.compile_stmt(st)?;
            }
        }
        let global_scope = self.scopes.pop().unwrap();
        self.emit(AsmInstr::Halt);

        for f in funcs {
            self.emit(AsmInstr::Func(f.name.clone(), f.params.clone()));
            let fn_label = format!("fn_{}", f.name);
            self.emit(AsmInstr::Label(fn_label));
            self.in_function = true;
            self.loops.clear();
            self.scopes.clear();
            // Globals are visible inside functions, but function locals/params shadow them.
            self.scopes.push(global_scope.clone());
            self.scopes.push(BTreeMap::new());
            for p in &f.params {
                // CALL seeds frame locals under the source parameter names.
                self.scopes
                    .last_mut()
                    .unwrap()
                    .insert(p.clone(), Slot::Local(p.clone()));
            }
            self.scopes.push(BTreeMap::new());
            for child in &f.body {
                self.compile_stmt(child)?;
            }
            self.scopes.clear();
            self.emit(AsmInstr::Push(Fraction::zero()));
            self.emit(AsmInstr::Ret);
            self.in_function = false;
        }
        Ok(())
    }
}

pub fn compile_program(program: &[Stmt], analysis: &Analysis) -> Result<Vec<AsmInstr>, LangError> {
    let mut c = Compiler::new(analysis);
    c.compile_program(program)?;
    Ok(c.instrs)
}

// ───────────────────────────── assembler ─────────────────────────────

fn split_asm_line(line: &str) -> Result<Vec<String>, LangError> {
    let chars: Vec<char> = line.chars().collect();
    let mut i = 0usize;
    let mut out = Vec::new();
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        if c == '#' || c == ';' {
            break;
        }
        if c == '"' {
            i += 1;
            let mut s = String::new();
            let mut closed = false;
            while i < chars.len() {
                let ch = chars[i];
                if ch == '\\' && i + 1 < chars.len() {
                    let next = chars[i + 1];
                    match next {
                        'n' => s.push('\n'),
                        't' => s.push('\t'),
                        '"' => s.push('"'),
                        '\\' => s.push('\\'),
                        _ => {
                            s.push('\\');
                            s.push(next);
                        }
                    }
                    i += 2;
                    continue;
                }
                if ch == '"' {
                    closed = true;
                    i += 1;
                    break;
                }
                s.push(ch);
                i += 1;
            }
            if !closed {
                return Err(LangError::new("unterminated string in assembly"));
            }
            out.push(s);
            continue;
        }
        let start = i;
        while i < chars.len() && !chars[i].is_whitespace() && chars[i] != '#' && chars[i] != ';' {
            i += 1;
        }
        out.push(chars[start..i].iter().collect());
    }
    Ok(out)
}

fn parse_frac(s: &str) -> Result<Fraction, LangError> {
    Fraction::parse(s).map_err(LangError::new)
}

fn need<'a>(toks: &'a [String], idx: usize, what: &str) -> Result<&'a str, LangError> {
    toks.get(idx)
        .map(|s| s.as_str())
        .ok_or_else(|| LangError::new(format!("assembly: expected {what}")))
}

fn parse_asm_fracs(toks: &[String], start: usize) -> Result<Vec<Fraction>, LangError> {
    let mut out = Vec::new();
    for t in &toks[start..] {
        out.push(parse_frac(t)?);
    }
    Ok(out)
}

pub fn parse_asm(source: &str) -> Result<Vec<AsmInstr>, LangError> {
    let mut instrs = Vec::new();
    for (lineno, raw) in source.lines().enumerate() {
        let toks = split_asm_line(raw).map_err(|e| LangError::at(lineno + 1, e.message))?;
        if toks.is_empty() {
            continue;
        }
        // support `label:` shorthand
        if toks.len() == 1 && toks[0].ends_with(':') && toks[0].len() > 1 {
            let label = toks[0][..toks[0].len() - 1].to_string();
            instrs.push(AsmInstr::Label(label));
            continue;
        }
        let op = toks[0].to_ascii_uppercase();
        let line_err = |msg: String| LangError::at(lineno + 1, msg);
        let ins = match op.as_str() {
            "FIELD" => {
                let name = need(&toks, 1, "field name")?.to_string();
                let vals = parse_asm_fracs(&toks, 2).map_err(|e| line_err(e.message))?;
                AsmInstr::Field(name, vals)
            }
            "REGION" => {
                let name = need(&toks, 1, "region name")?.to_string();
                let mut idx = Vec::new();
                for t in &toks[2..] {
                    idx.push(t.parse::<usize>().map_err(|_| line_err(format!("bad region index {t:?}")))?);
                }
                AsmInstr::Region(name, idx)
            }
            "SNAPSHOT" => {
                let name = need(&toks, 1, "snapshot name")?.to_string();
                let src = need(&toks, 2, "source field")?.to_string();
                AsmInstr::Snapshot(name, src)
            }
            "MU" => {
                let name = need(&toks, 1, "mu name")?.to_string();
                let v = parse_frac(need(&toks, 2, "mu value")?).map_err(|e| line_err(e.message))?;
                AsmInstr::Mu(name, v)
            }
            "KAPPA" | "PARAM" => {
                let idx = if op == "PARAM" { 2 } else { 1 };
                let v = parse_frac(need(&toks, idx, "kappa value")?).map_err(|e| line_err(e.message))?;
                AsmInstr::Kappa(v)
            }
            "FLATTEN" => {
                let r = need(&toks, 1, "region")?.to_string();
                let f = toks.get(2).cloned();
                AsmInstr::Flatten(r, f)
            }
            "UPDATE" => {
                let m = need(&toks, 1, "mu")?.to_string();
                let r = need(&toks, 2, "region")?.to_string();
                let s = need(&toks, 3, "snapshot")?.to_string();
                let f = toks.get(4).cloned();
                AsmInstr::Update(m, r, s, f)
            }
            "PUSH" => {
                let v = parse_frac(need(&toks, 1, "number")?).map_err(|e| line_err(e.message))?;
                AsmInstr::Push(v)
            }
            "LOAD_GLOBAL" => AsmInstr::LoadGlobal(need(&toks, 1, "name")?.to_string()),
            "LOAD_LOCAL" => AsmInstr::LoadLocal(need(&toks, 1, "name")?.to_string()),
            "STORE_GLOBAL" => AsmInstr::StoreGlobal(need(&toks, 1, "name")?.to_string()),
            "STORE_LOCAL" => AsmInstr::StoreLocal(need(&toks, 1, "name")?.to_string()),
            "ADD" => AsmInstr::Add,
            "SUB" => AsmInstr::Sub,
            "MUL" => AsmInstr::Mul,
            "DIV" => AsmInstr::Div,
            "NEG" => AsmInstr::Neg,
            "ABS" => AsmInstr::Abs,
            "MIN" => AsmInstr::Min,
            "MAX" => AsmInstr::Max,
            "CLOSURE" => AsmInstr::Closure,
            "SPINOR_SIGN" => AsmInstr::SpinorSign,
            "THRESHOLD" => AsmInstr::Threshold,
            "FLOOR" => AsmInstr::Floor,
            "PASS3" => AsmInstr::Pass3,
            "POW" => AsmInstr::Pow,
            "DET2" => AsmInstr::Det2,
            "PROPER_TIME" => AsmInstr::ProperTime,
            "FLOW_DEVIATION" => AsmInstr::FlowDeviation,
            "GORDON_TT" => AsmInstr::GordonTT,
            "GORDON_PROPER_TIME" => AsmInstr::GordonProperTime,
            "DEFECT_MU" => AsmInstr::DefectMu,
            "CAPACITY" => AsmInstr::Capacity,
            "HOLO_OK" => AsmInstr::HoloOk,
            "MIN_DEPTH" => AsmInstr::MinDepth,
            "FREQ_DEPTH" => AsmInstr::FreqDepth,
            "ENERGY_MIN" => AsmInstr::EnergyMin,
            "MIN_ENERGY_BUDGET" => AsmInstr::MinEnergyBudget,
            "RANK2_MASS_SQ" => AsmInstr::Rank2MassSq,
            "EQ" => AsmInstr::Eq,
            "NE" => AsmInstr::Ne,
            "LT" => AsmInstr::Lt,
            "LE" => AsmInstr::Le,
            "GT" => AsmInstr::Gt,
            "GE" => AsmInstr::Ge,
            "NOT" => AsmInstr::Not,
            "AND" => AsmInstr::And,
            "OR" => AsmInstr::Or,
            "JMP" => AsmInstr::Jmp(need(&toks, 1, "label")?.to_string()),
            "JZ" => AsmInstr::Jz(need(&toks, 1, "label")?.to_string()),
            "JNZ" => AsmInstr::Jnz(need(&toks, 1, "label")?.to_string()),
            "FUNC" => {
                let name = need(&toks, 1, "function name")?.to_string();
                let params = toks[2..].to_vec();
                AsmInstr::Func(name, params)
            }
            "LABEL" => AsmInstr::Label(need(&toks, 1, "label")?.to_string()),
            "CALL" => {
                let name = need(&toks, 1, "function name")?.to_string();
                let argc = need(&toks, 2, "arg count")?
                    .parse::<usize>()
                    .map_err(|_| line_err("bad call arg count".to_string()))?;
                AsmInstr::Call(name, argc)
            }
            "RET" => AsmInstr::Ret,
            "HALT" => AsmInstr::Halt,
            "PRINT" => AsmInstr::Print,
            "PRINT_NAMED" => AsmInstr::PrintNamed(need(&toks, 1, "label")?.to_string()),
            "PRINT_FIELD" => AsmInstr::PrintField(need(&toks, 1, "field")?.to_string()),
            "ASSERT_TRUE" => AsmInstr::AssertTrue,
            "ASSERT_FIELD" => {
                let name = need(&toks, 1, "field")?.to_string();
                let op = need(&toks, 2, "EQ/NE")?;
                let eq = match op.to_ascii_uppercase().as_str() {
                    "EQ" | "==" => true,
                    "NE" | "!=" => false,
                    _ => return Err(line_err(format!("bad ASSERT_FIELD op {op:?}"))),
                };
                let vals = parse_asm_fracs(&toks, 3).map_err(|e| line_err(e.message))?;
                AsmInstr::AssertField(name, eq, vals)
            }
            "PUSH_MU" => AsmInstr::PushMu(need(&toks, 1, "mu")?.to_string()),
            "PUSH_MASSFACTOR" => AsmInstr::PushMassFactor(need(&toks, 1, "mu")?.to_string()),
            "PUSH_RCI" => AsmInstr::PushRci(need(&toks, 1, "mu")?.to_string()),
            "PUSH_ENERGY" => {
                let r = need(&toks, 1, "region")?.to_string();
                let f = toks.get(2).cloned();
                AsmInstr::PushEnergy(r, f)
            }
            "PUSH_PROGRESS" => {
                let r = need(&toks, 1, "region")?.to_string();
                let s = need(&toks, 2, "snapshot")?.to_string();
                let f = toks.get(3).cloned();
                AsmInstr::PushProgress(r, s, f)
            }
            "PUSH_COST" => AsmInstr::PushCost,
            "PUSH_STEPS" => AsmInstr::PushSteps,
            "PUSH_KAPPA" => AsmInstr::PushKappa,
            _ => return Err(line_err(format!("unknown assembly instruction {op:?}"))),
        };
        instrs.push(ins);
    }
    Ok(instrs)
}

// ───────────────────────────── phase-vibration math helpers ─────────────────────────────

fn closure_sign(t: Fraction) -> Fraction {
    // Phase is measured in turns (theta / 2pi).  A closed phase has 2*t
    // integer: integer turns are bosonic (+1), half-integer turns are
    // fermionic (-1).  Other phases are open (0).
    let twice = t + t;
    if twice.den == 1 {
        if t.den == 1 { Fraction::one() } else { -Fraction::one() }
    } else {
        Fraction::zero()
    }
}

fn threshold_value(sigma: Fraction) -> Result<Fraction, LangError> {
    let denom = Fraction::one() + Fraction::from_i128(3) * sigma;
    if denom.is_zero() {
        return Err(LangError::new("threshold is undefined when 1 + 3*sigma = 0"));
    }
    Ok(Fraction::from_i128(3) * sigma / denom)
}

fn floor_fraction(x: Fraction) -> Fraction {
    let q = x.num / x.den;
    let floor = if x.num < 0 && x.num % x.den != 0 { q - 1 } else { q };
    Fraction::from_i128(floor)
}

fn pow_fraction(base: Fraction, exp: Fraction) -> Result<Fraction, LangError> {
    if exp.den != 1 || exp.num < 0 {
        return Err(LangError::new(format!(
            "pow exponent must be a non-negative integer, got {}",
            exp.display_exact()
        )));
    }
    if exp.num > 10000 {
        return Err(LangError::new(format!("pow exponent {} exceeds limit 10000", exp.num)));
    }
    let mut result = Fraction::one();
    let mut b = base;
    let mut n = exp.num as u128;
    while n > 0 {
        if n & 1 == 1 {
            result = result * b;
        }
        n >>= 1;
        if n > 0 {
            b = b * b;
        }
    }
    Ok(result)
}

fn min_sign_depth(l: Fraction, d: Fraction) -> Result<Fraction, LangError> {
    if l.den != 1 || d.den != 1 || l.num < 0 || d.num < 0 {
        return Err(LangError::new("min_depth requires non-negative integer L and d"));
    }
    let target = pow_fraction(l, d)?;
    let mut n = 0i128;
    let mut cap = Fraction::one();
    while cap < target {
        if n >= 10000 {
            return Err(LangError::new("min_depth exceeds limit 10000"));
        }
        cap = cap + cap;
        n += 1;
    }
    Ok(Fraction::from_i128(n))
}

fn quadratic_energy_bound(
    hbar: Fraction,
    c: Fraction,
    r: Fraction,
    n: Fraction,
) -> Result<Fraction, LangError> {
    if r.is_zero() {
        return Err(LangError::new("energy bound requires R != 0"));
    }
    let factor = hbar * c / (Fraction::from_i128(2) * r);
    let modes = n * (n - Fraction::one()) / Fraction::from_i128(2);
    Ok(factor * modes)
}

// ───────────────────────────── virtual machine ─────────────────────────────

#[derive(Clone, Debug, Default)]
pub struct VmResult {
    pub fields: BTreeMap<String, Vec<Fraction>>,
    pub snapshots: BTreeMap<String, Vec<Fraction>>,
    pub mus: BTreeMap<String, Fraction>,
    pub cost: Fraction,
    pub steps: usize,
    pub outputs: Vec<String>,
    pub warnings: Vec<String>,
    pub ledger: Vec<BTreeMap<String, String>>,
}

struct Frame {
    return_pc: usize,
    locals: BTreeMap<String, Fraction>,
}

pub fn run_asm(instrs: &[AsmInstr]) -> Result<VmResult, LangError> {
    let mut labels: BTreeMap<String, usize> = BTreeMap::new();
    let mut funcs: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (idx, ins) in instrs.iter().enumerate() {
        match ins {
            AsmInstr::Label(name) => {
                labels.insert(name.clone(), idx);
            }
            AsmInstr::Func(name, params) => {
                funcs.insert(name.clone(), params.clone());
            }
            _ => {}
        }
    }

    let mut fields: BTreeMap<String, Vec<Fraction>> = BTreeMap::new();
    let mut regions: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    let mut snapshots: BTreeMap<String, Vec<Fraction>> = BTreeMap::new();
    let mut mus: BTreeMap<String, Fraction> = BTreeMap::new();
    let mut globals: BTreeMap<String, Fraction> = BTreeMap::new();
    let mut kappa = Fraction::one();
    let mut cost = Fraction::zero();
    let mut steps = 0usize;
    let mut outputs: Vec<String> = Vec::new();
    let mut warnings: Vec<String> = Vec::new();
    let mut ledger: Vec<BTreeMap<String, String>> = Vec::new();
    let mut stack: Vec<Fraction> = Vec::new();
    let mut frames: Vec<Frame> = Vec::new();
    let mut pc = 0usize;
    let default_field = "flow".to_string();

    let err = |msg: String| LangError::new(msg);

    while pc < instrs.len() {
        let ins = instrs[pc].clone();
        pc += 1;
        match ins {
            AsmInstr::Field(name, values) => {
                if fields.contains_key(&name) {
                    return Err(err(format!("duplicate field {name:?}")));
                }
                if values.is_empty() {
                    return Err(err(format!("field {name:?} must be non-empty")));
                }
                if let Some(existing) = fields.values().next() {
                    if existing.len() != values.len() {
                        return Err(err(format!(
                            "field {name:?} has length {}, expected {}",
                            values.len(),
                            existing.len()
                        )));
                    }
                }
                fields.insert(name, values);
            }
            AsmInstr::Region(name, indices) => {
                if regions.contains_key(&name) {
                    return Err(err(format!("duplicate region {name:?}")));
                }
                if indices.is_empty() {
                    return Err(err(format!("region {name:?} is empty")));
                }
                if let Some(existing) = fields.values().next() {
                    let bad: Vec<usize> = indices.iter().copied().filter(|i| *i >= existing.len()).collect();
                    if !bad.is_empty() {
                        return Err(err(format!(
                            "region {name:?} has indices outside 0..{}: {:?}",
                            existing.len() - 1,
                            bad
                        )));
                    }
                }
                regions.insert(name, indices);
            }
            AsmInstr::Snapshot(name, source) => {
                if snapshots.contains_key(&name) {
                    return Err(err(format!("duplicate snapshot {name:?}")));
                }
                let src = fields
                    .get(&source)
                    .ok_or_else(|| err(format!("unknown field {source:?}")))?;
                snapshots.insert(name, src.clone());
            }
            AsmInstr::Mu(name, value) => {
                if mus.contains_key(&name) {
                    return Err(err(format!("duplicate mu state {name:?}")));
                }
                mus.insert(name, value);
            }
            AsmInstr::Kappa(v) => {
                if v <= Fraction::zero() {
                    return Err(err("kappa must be > 0".to_string()));
                }
                kappa = v;
            }
            AsmInstr::Flatten(region, field_name) => {
                let reg = regions
                    .get(&region)
                    .cloned()
                    .ok_or_else(|| err(format!("unknown region {region:?}")))?;
                if reg.is_empty() {
                    return Err(err(format!("region {region:?} is empty")));
                }
                let fname = field_name.unwrap_or_else(|| default_field.clone());
                let values = fields
                    .get(&fname)
                    .cloned()
                    .ok_or_else(|| err(format!("unknown field {fname:?}")))?;
                if let Some(bad) = reg.iter().copied().find(|i| *i >= values.len()) {
                    return Err(err(format!("region {region:?} index {bad} out of bounds")));
                }
                let q_before = fluctuation_energy(&reg, &values);
                let cost_added = kappa * q_before / Fraction::from_i128(2);
                cost = cost + cost_added;
                let mean = region_mean(&reg, &values);
                let mut new_values = values.clone();
                for &i in &reg {
                    new_values[i] = mean;
                }
                fields.insert(fname.clone(), new_values.clone());
                steps += 1;
                let mut entry = BTreeMap::new();
                entry.insert("step".to_string(), steps.to_string());
                entry.insert("op".to_string(), "flatten".to_string());
                entry.insert("region".to_string(), region);
                entry.insert("field".to_string(), fname);
                entry.insert("Q_before".to_string(), q_before.display_exact());
                entry.insert("cost".to_string(), cost_added.display_exact());
                entry.insert("field_after".to_string(), fmt_field(&new_values));
                ledger.push(entry);
            }
            AsmInstr::Update(mu_name, region, snapshot, field_name) => {
                let mu_before = *mus
                    .get(&mu_name)
                    .ok_or_else(|| err(format!("unknown mu state {mu_name:?}")))?;
                let ref_vals = snapshots
                    .get(&snapshot)
                    .cloned()
                    .ok_or_else(|| err(format!("unknown snapshot {snapshot:?}")))?;
                let reg = regions
                    .get(&region)
                    .cloned()
                    .ok_or_else(|| err(format!("unknown region {region:?}")))?;
                let fname = field_name.unwrap_or_else(|| default_field.clone());
                let values = fields
                    .get(&fname)
                    .cloned()
                    .ok_or_else(|| err(format!("unknown field {fname:?}")))?;
                if ref_vals.len() != values.len() {
                    return Err(err("snapshot and field lengths differ".to_string()));
                }
                if let Some(bad) = reg.iter().copied().find(|i| *i >= values.len()) {
                    return Err(err(format!("region {region:?} index {bad} out of bounds")));
                }
                let q0 = fluctuation_energy(&reg, &ref_vals);
                if q0.is_zero() {
                    return Err(err(format!(
                        "progress is undefined: snapshot {snapshot:?} is already flat on region {region:?} (Q=0)"
                    )));
                }
                let q = fluctuation_energy(&reg, &values);
                let eta = Fraction::one() - q / q0;
                let mu_after = mu_before + eta * (Fraction::one() - mu_before);
                if eta < Fraction::zero() || eta > Fraction::one() {
                    warnings.push(format!(
                        "η={} outside [0,1] for update {mu_name}; the μ update formula is still evaluated, but check the control order/model",
                        eta.display_exact()
                    ));
                }
                if mu_after < Fraction::zero() || mu_after > Fraction::one() {
                    warnings.push(format!("μ={} leaves the [0,1] window", mu_after.display_exact()));
                }
                mus.insert(mu_name.clone(), mu_after);
                steps += 1;
                let mut entry = BTreeMap::new();
                entry.insert("step".to_string(), steps.to_string());
                entry.insert("op".to_string(), "update".to_string());
                entry.insert("mu".to_string(), mu_name);
                entry.insert("region".to_string(), region);
                entry.insert("snapshot".to_string(), snapshot);
                entry.insert("Q".to_string(), q.display_exact());
                entry.insert("Q_ref".to_string(), q0.display_exact());
                entry.insert("eta".to_string(), eta.display_exact());
                entry.insert("mu_before".to_string(), mu_before.display_exact());
                entry.insert("mu_after".to_string(), mu_after.display_exact());
                ledger.push(entry);
            }
            AsmInstr::Push(v) => stack.push(v),
            AsmInstr::LoadGlobal(name) => {
                let v = *globals
                    .get(&name)
                    .ok_or_else(|| err(format!("unknown variable {name:?}")))?;
                stack.push(v);
            }
            AsmInstr::LoadLocal(name) => {
                let frame = frames.last().ok_or_else(|| err("LOAD_LOCAL outside function".to_string()))?;
                let v = *frame
                    .locals
                    .get(&name)
                    .ok_or_else(|| err(format!("unknown local variable {name:?}")))?;
                stack.push(v);
            }
            AsmInstr::StoreGlobal(name) => {
                let v = stack.pop().ok_or_else(|| err("stack underflow".to_string()))?;
                globals.insert(name, v);
            }
            AsmInstr::StoreLocal(name) => {
                let v = stack.pop().ok_or_else(|| err("stack underflow".to_string()))?;
                let frame = frames
                    .last_mut()
                    .ok_or_else(|| err("STORE_LOCAL outside function".to_string()))?;
                frame.locals.insert(name, v);
            }
            AsmInstr::Add | AsmInstr::Sub | AsmInstr::Mul | AsmInstr::Div
            | AsmInstr::Eq | AsmInstr::Ne | AsmInstr::Lt | AsmInstr::Le | AsmInstr::Gt | AsmInstr::Ge => {
                let b = stack.pop().ok_or_else(|| err("stack underflow".to_string()))?;
                let a = stack.pop().ok_or_else(|| err("stack underflow".to_string()))?;
                let out = match ins {
                    AsmInstr::Add => a + b,
                    AsmInstr::Sub => a - b,
                    AsmInstr::Mul => a * b,
                    AsmInstr::Div => {
                        if b.is_zero() {
                            return Err(err("division by zero".to_string()));
                        }
                        a / b
                    }
                    AsmInstr::Eq => if a == b { Fraction::one() } else { Fraction::zero() },
                    AsmInstr::Ne => if a != b { Fraction::one() } else { Fraction::zero() },
                    AsmInstr::Lt => if a < b { Fraction::one() } else { Fraction::zero() },
                    AsmInstr::Le => if a <= b { Fraction::one() } else { Fraction::zero() },
                    AsmInstr::Gt => if a > b { Fraction::one() } else { Fraction::zero() },
                    AsmInstr::Ge => if a >= b { Fraction::one() } else { Fraction::zero() },
                    _ => unreachable!(),
                };
                stack.push(out);
            }
            AsmInstr::Neg => {
                let a = stack.pop().ok_or_else(|| err("stack underflow".to_string()))?;
                stack.push(-a);
            }
            AsmInstr::Abs => {
                let a = stack.pop().ok_or_else(|| err("stack underflow".to_string()))?;
                stack.push(a.abs());
            }
            AsmInstr::Min | AsmInstr::Max => {
                let b = stack.pop().ok_or_else(|| err("stack underflow".to_string()))?;
                let a = stack.pop().ok_or_else(|| err("stack underflow".to_string()))?;
                let out = match ins {
                    AsmInstr::Min => if a <= b { a } else { b },
                    AsmInstr::Max => if a >= b { a } else { b },
                    _ => unreachable!(),
                };
                stack.push(out);
            }
            AsmInstr::Closure => {
                let t = stack.pop().ok_or_else(|| err("stack underflow".to_string()))?;
                stack.push(closure_sign(t));
            }
            AsmInstr::SpinorSign => {
                let t = stack.pop().ok_or_else(|| err("stack underflow".to_string()))?;
                // Phase t is measured in turns (theta / 2pi).  For U(theta) =
                // cos(theta/2) I + i sin(theta/2) sigma_3, U is +-I exactly at
                // integer turns: U(2pi) = -I, U(4pi) = +I.
                let out = if t.den == 1 {
                    if t.num.rem_euclid(2) == 0 { Fraction::one() } else { -Fraction::one() }
                } else {
                    Fraction::zero()
                };
                stack.push(out);
            }
            AsmInstr::Threshold => {
                let sigma = stack.pop().ok_or_else(|| err("stack underflow".to_string()))?;
                stack.push(threshold_value(sigma)?);
            }
            AsmInstr::Floor => {
                let x = stack.pop().ok_or_else(|| err("stack underflow".to_string()))?;
                stack.push(floor_fraction(x));
            }
            AsmInstr::Pass3 => {
                let sigma = stack.pop().ok_or_else(|| err("stack underflow".to_string()))?;
                let mu = stack.pop().ok_or_else(|| err("stack underflow".to_string()))?;
                if mu == Fraction::one() {
                    return Err(err("pass3 is undefined at mu = 1".to_string()));
                }
                let rci = mu / (Fraction::one() - mu);
                let out = if Fraction::from_i128(3) * sigma < rci {
                    Fraction::one()
                } else {
                    Fraction::zero()
                };
                stack.push(out);
            }
            AsmInstr::Pow => {
                let exp = stack.pop().ok_or_else(|| err("stack underflow".to_string()))?;
                let base = stack.pop().ok_or_else(|| err("stack underflow".to_string()))?;
                stack.push(pow_fraction(base, exp)?);
            }
            AsmInstr::Det2 => {
                let d = stack.pop().ok_or_else(|| err("stack underflow".to_string()))?;
                let c = stack.pop().ok_or_else(|| err("stack underflow".to_string()))?;
                let b = stack.pop().ok_or_else(|| err("stack underflow".to_string()))?;
                let a = stack.pop().ok_or_else(|| err("stack underflow".to_string()))?;
                stack.push(a * d - b * c);
            }
            AsmInstr::ProperTime => {
                let c = stack.pop().ok_or_else(|| err("stack underflow".to_string()))?;
                let dx = stack.pop().ok_or_else(|| err("stack underflow".to_string()))?;
                let dt = stack.pop().ok_or_else(|| err("stack underflow".to_string()))?;
                if c.is_zero() {
                    return Err(err("proper_time requires c != 0".to_string()));
                }
                stack.push(dt * dt - (dx * dx) / (c * c));
            }
            AsmInstr::FlowDeviation => {
                let c = stack.pop().ok_or_else(|| err("stack underflow".to_string()))?;
                let dt = stack.pop().ok_or_else(|| err("stack underflow".to_string()))?;
                let dx = stack.pop().ok_or_else(|| err("stack underflow".to_string()))?;
                if dt.is_zero() {
                    return Err(err("flow_deviation requires dt != 0".to_string()));
                }
                stack.push(dx / dt - c);
            }
            AsmInstr::GordonTT => {
                let c = stack.pop().ok_or_else(|| err("stack underflow".to_string()))?;
                let v = stack.pop().ok_or_else(|| err("stack underflow".to_string()))?;
                if c.is_zero() {
                    return Err(err("gordon_tt requires c != 0".to_string()));
                }
                stack.push(Fraction::one() - (v * v) / (c * c));
            }
            AsmInstr::GordonProperTime => {
                let c = stack.pop().ok_or_else(|| err("stack underflow".to_string()))?;
                let v = stack.pop().ok_or_else(|| err("stack underflow".to_string()))?;
                let dx = stack.pop().ok_or_else(|| err("stack underflow".to_string()))?;
                let dt = stack.pop().ok_or_else(|| err("stack underflow".to_string()))?;
                if c.is_zero() {
                    return Err(err("gordon_proper_time requires c != 0".to_string()));
                }
                let rel = dx - v * dt;
                stack.push(dt * dt - (rel * rel) / (c * c));
            }
            AsmInstr::DefectMu => {
                let defect = stack.pop().ok_or_else(|| err("stack underflow".to_string()))?;
                let coupling = stack.pop().ok_or_else(|| err("stack underflow".to_string()))?;
                let base = stack.pop().ok_or_else(|| err("stack underflow".to_string()))?;
                stack.push(base + coupling * defect);
            }
            AsmInstr::Capacity => {
                let n = stack.pop().ok_or_else(|| err("stack underflow".to_string()))?;
                let q = stack.pop().ok_or_else(|| err("stack underflow".to_string()))?;
                stack.push(pow_fraction(q, n)?);
            }
            AsmInstr::HoloOk => {
                let n = stack.pop().ok_or_else(|| err("stack underflow".to_string()))?;
                let q = stack.pop().ok_or_else(|| err("stack underflow".to_string()))?;
                let d = stack.pop().ok_or_else(|| err("stack underflow".to_string()))?;
                let l = stack.pop().ok_or_else(|| err("stack underflow".to_string()))?;
                let lhs = pow_fraction(l, d)?;
                let rhs = pow_fraction(q, n)?;
                stack.push(if lhs <= rhs { Fraction::one() } else { Fraction::zero() });
            }
            AsmInstr::MinDepth => {
                let d = stack.pop().ok_or_else(|| err("stack underflow".to_string()))?;
                let l = stack.pop().ok_or_else(|| err("stack underflow".to_string()))?;
                stack.push(min_sign_depth(l, d)?);
            }
            AsmInstr::FreqDepth => {
                let c = stack.pop().ok_or_else(|| err("stack underflow".to_string()))?;
                let omega = stack.pop().ok_or_else(|| err("stack underflow".to_string()))?;
                let r = stack.pop().ok_or_else(|| err("stack underflow".to_string()))?;
                if c.is_zero() {
                    return Err(err("freq_depth requires c != 0".to_string()));
                }
                let bound = Fraction::from_i128(2) * r * omega / c;
                stack.push(floor_fraction(bound) + Fraction::one());
            }
            AsmInstr::EnergyMin => {
                let n = stack.pop().ok_or_else(|| err("stack underflow".to_string()))?;
                let r = stack.pop().ok_or_else(|| err("stack underflow".to_string()))?;
                let c = stack.pop().ok_or_else(|| err("stack underflow".to_string()))?;
                let hbar = stack.pop().ok_or_else(|| err("stack underflow".to_string()))?;
                stack.push(quadratic_energy_bound(hbar, c, r, n)?);
            }
            AsmInstr::MinEnergyBudget => {
                let d = stack.pop().ok_or_else(|| err("stack underflow".to_string()))?;
                let l = stack.pop().ok_or_else(|| err("stack underflow".to_string()))?;
                let r = stack.pop().ok_or_else(|| err("stack underflow".to_string()))?;
                let c = stack.pop().ok_or_else(|| err("stack underflow".to_string()))?;
                let hbar = stack.pop().ok_or_else(|| err("stack underflow".to_string()))?;
                let n = min_sign_depth(l, d)?;
                stack.push(quadratic_energy_bound(hbar, c, r, n)?);
            }
            AsmInstr::Rank2MassSq => {
                let d = stack.pop().ok_or_else(|| err("stack underflow".to_string()))?;
                let c = stack.pop().ok_or_else(|| err("stack underflow".to_string()))?;
                let b = stack.pop().ok_or_else(|| err("stack underflow".to_string()))?;
                let a = stack.pop().ok_or_else(|| err("stack underflow".to_string()))?;
                let det = a * d - b * c;
                stack.push(det * det);
            }
            AsmInstr::Not => {
                let a = stack.pop().ok_or_else(|| err("stack underflow".to_string()))?;
                stack.push(if a.is_zero() { Fraction::one() } else { Fraction::zero() });
            }
            AsmInstr::And | AsmInstr::Or => {
                let b = stack.pop().ok_or_else(|| err("stack underflow".to_string()))?;
                let a = stack.pop().ok_or_else(|| err("stack underflow".to_string()))?;
                let out = match ins {
                    AsmInstr::And => if !a.is_zero() && !b.is_zero() { Fraction::one() } else { Fraction::zero() },
                    AsmInstr::Or => if !a.is_zero() || !b.is_zero() { Fraction::one() } else { Fraction::zero() },
                    _ => unreachable!(),
                };
                stack.push(out);
            }
            AsmInstr::Jmp(label) => {
                pc = *labels.get(&label).ok_or_else(|| err(format!("unknown label {label:?}")))?;
            }
            AsmInstr::Jz(label) => {
                let v = stack.pop().ok_or_else(|| err("stack underflow".to_string()))?;
                if v.is_zero() {
                    pc = *labels.get(&label).ok_or_else(|| err(format!("unknown label {label:?}")))?;
                }
            }
            AsmInstr::Jnz(label) => {
                let v = stack.pop().ok_or_else(|| err("stack underflow".to_string()))?;
                if !v.is_zero() {
                    pc = *labels.get(&label).ok_or_else(|| err(format!("unknown label {label:?}")))?;
                }
            }
            AsmInstr::Func(_, _) | AsmInstr::Label(_) => {}
            AsmInstr::Call(name, argc) => {
                let params = funcs
                    .get(&name)
                    .cloned()
                    .ok_or_else(|| err(format!("unknown function {name:?}")))?;
                if params.len() != argc {
                    return Err(err(format!(
                        "function {name:?} expects {} argument(s), got {argc}",
                        params.len()
                    )));
                }
                if stack.len() < argc {
                    return Err(err("stack underflow in CALL".to_string()));
                }
                let start = stack.len() - argc;
                let args: Vec<Fraction> = stack.drain(start..).collect();
                let mut locals = BTreeMap::new();
                for (p, v) in params.into_iter().zip(args.into_iter()) {
                    locals.insert(p, v);
                }
                let fn_label = format!("fn_{name}");
                let target = *labels
                    .get(&fn_label)
                    .or_else(|| labels.get(&name))
                    .ok_or_else(|| err(format!("missing label for function {name:?}")))?;
                if frames.len() >= 512 {
                    return Err(err("call stack overflow".to_string()));
                }
                frames.push(Frame { return_pc: pc, locals });
                pc = target;
            }
            AsmInstr::Ret => {
                let v = stack.pop().ok_or_else(|| err("stack underflow at RET".to_string()))?;
                let frame = frames.pop().ok_or_else(|| err("RET outside function".to_string()))?;
                stack.push(v);
                pc = frame.return_pc;
            }
            AsmInstr::Halt => break,
            AsmInstr::Print => {
                let v = stack.pop().ok_or_else(|| err("stack underflow at PRINT".to_string()))?;
                outputs.push(v.display_exact());
            }
            AsmInstr::PrintNamed(label) => {
                let v = stack.pop().ok_or_else(|| err("stack underflow at PRINT".to_string()))?;
                outputs.push(format!("{label} = {}", v.display_exact()));
            }
            AsmInstr::PrintField(name) => {
                let vals = fields
                    .get(&name)
                    .ok_or_else(|| err(format!("unknown field {name:?}")))?;
                outputs.push(format!("field {name} = {}", fmt_field(vals)));
            }
            AsmInstr::AssertTrue => {
                let v = stack.pop().ok_or_else(|| err("stack underflow at ASSERT".to_string()))?;
                if v.is_zero() {
                    return Err(err("assertion failed".to_string()));
                }
            }
            AsmInstr::AssertField(name, eq, expected) => {
                let actual = fields
                    .get(&name)
                    .ok_or_else(|| err(format!("unknown field {name:?}")))?;
                let ok = *actual == expected;
                if (eq && !ok) || (!eq && ok) {
                    return Err(err(format!(
                        "field assertion failed: field {name} is {}, expected {} {}",
                        fmt_field(actual),
                        if eq { "==" } else { "!=" },
                        fmt_field(&expected)
                    )));
                }
            }
            AsmInstr::PushMu(name) => {
                let v = *mus
                    .get(&name)
                    .ok_or_else(|| err(format!("unknown mu state {name:?}")))?;
                stack.push(v);
            }
            AsmInstr::PushMassFactor(name) => {
                let v = *mus
                    .get(&name)
                    .ok_or_else(|| err(format!("unknown mu state {name:?}")))?;
                stack.push(Fraction::one() - v);
            }
            AsmInstr::PushRci(name) => {
                let v = *mus
                    .get(&name)
                    .ok_or_else(|| err(format!("unknown mu state {name:?}")))?;
                if v == Fraction::one() {
                    return Err(err(format!("rci is undefined at mu {name} = 1")));
                }
                stack.push(v / (Fraction::one() - v));
            }
            AsmInstr::PushEnergy(region, field_name) => {
                let reg = regions
                    .get(&region)
                    .cloned()
                    .ok_or_else(|| err(format!("unknown region {region:?}")))?;
                let fname = field_name.unwrap_or_else(|| default_field.clone());
                let values = fields
                    .get(&fname)
                    .ok_or_else(|| err(format!("unknown field {fname:?}")))?;
                if let Some(bad) = reg.iter().copied().find(|i| *i >= values.len()) {
                    return Err(err(format!("region {region:?} index {bad} out of bounds")));
                }
                stack.push(fluctuation_energy(&reg, values));
            }
            AsmInstr::PushProgress(region, snapshot, field_name) => {
                let reg = regions
                    .get(&region)
                    .cloned()
                    .ok_or_else(|| err(format!("unknown region {region:?}")))?;
                let ref_vals = snapshots
                    .get(&snapshot)
                    .ok_or_else(|| err(format!("unknown snapshot {snapshot:?}")))?;
                let fname = field_name.unwrap_or_else(|| default_field.clone());
                let values = fields
                    .get(&fname)
                    .ok_or_else(|| err(format!("unknown field {fname:?}")))?;
                if ref_vals.len() != values.len() {
                    return Err(err("snapshot and field lengths differ".to_string()));
                }
                let q0 = fluctuation_energy(&reg, ref_vals);
                if q0.is_zero() {
                    return Err(err(format!(
                        "progress is undefined: snapshot {snapshot:?} is already flat on region {region:?} (Q=0)"
                    )));
                }
                let q = fluctuation_energy(&reg, values);
                stack.push(Fraction::one() - q / q0);
            }
            AsmInstr::PushCost => stack.push(cost),
            AsmInstr::PushSteps => stack.push(Fraction::from_i128(steps as i128)),
            AsmInstr::PushKappa => stack.push(kappa),
        }
    }

    if !frames.is_empty() {
        return Err(err("function did not return".to_string()));
    }

    Ok(VmResult { fields, snapshots, mus, cost, steps, outputs, warnings, ledger })
}

pub fn region_mean(region: &[usize], values: &[Fraction]) -> Fraction {
    let mut sum = Fraction::zero();
    for &i in region {
        sum = sum + values[i];
    }
    sum / Fraction::from_i128(region.len() as i128)
}

pub fn fluctuation_energy(region: &[usize], values: &[Fraction]) -> Fraction {
    let mean = region_mean(region, values);
    let mut total = Fraction::zero();
    for &i in region {
        let d = values[i] - mean;
        total = total + d * d;
    }
    total
}
