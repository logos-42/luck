use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};

use crate::analyzer::Analysis;
use crate::ast::*;
use crate::fraction::{Fraction, MAX_RATIONAL_BITS};
use crate::ops;
use crate::value::Value;
use crate::LangError;

/// 比较运算种类（用于 CMP_* 超级指令）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CmpKind {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

impl CmpKind {
    fn op_name(self) -> &'static str {
        match self {
            CmpKind::Eq => "EQ",
            CmpKind::Ne => "NE",
            CmpKind::Lt => "LT",
            CmpKind::Le => "LE",
            CmpKind::Gt => "GT",
            CmpKind::Ge => "GE",
        }
    }
    fn parse(s: &str) -> Option<CmpKind> {
        match s {
            "EQ" => Some(CmpKind::Eq),
            "NE" => Some(CmpKind::Ne),
            "LT" => Some(CmpKind::Lt),
            "LE" => Some(CmpKind::Le),
            "GT" => Some(CmpKind::Gt),
            "GE" => Some(CmpKind::Ge),
            _ => None,
        }
    }
}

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
    PushString(String),
    LoadField(String),
    MakeArray(usize),
    MakeStruct(String, Vec<String>),
    IndexGet,
    PhaseAlong,
    SetField(String),
    Builtin(String, usize),
    LoadGlobal(String),
    /// `x = x + rhs` 优化：弹出 rhs 并与全局/局部变量就地相加（字符串走 push_str）。
    /// 由高层编译器只在 rhs 不引用 x 时生成。
    AddGlobal(String),
    AddLocal(String),
    AddGlobalImm(String, Fraction),
    AddLocalImm(String, Fraction),
    /// `x = append(x, e)` 优化：就地 push（数组 Rc::make_mut），O(1) 摊还。
    AppendGlobal(String),
    AppendLocal(String),
    /// 超级指令：局部/全局变量与立即数比较（合并 LOAD_* + PUSH + CMP）。
    CmpLocal(String, CmpKind, Fraction),
    CmpGlobal(String, CmpKind, Fraction),
    /// 超级指令：局部/全局字符串与字面量 `==`（合并 LOAD_* + PUSH_STRING + EQ）。
    LocalEqStr(String, String),
    GlobalEqStr(String, String),
    /// 超级指令：栈顶值与字符串字面量 `==`（合并 PUSH_STRING + EQ）。
    EqStr(String),
    /// 比较+条件跳转融合（CMP_* 后紧跟 JZ/JNZ）：0 栈效果，条件命中时跳 target。
    CmpLocalJump { name: String, kind: CmpKind, imm: Fraction, jump_if_true: bool, target: String },
    CmpGlobalJump { name: String, kind: CmpKind, imm: Fraction, jump_if_true: bool, target: String },
    CmpLocalLocalJump { a: String, kind: CmpKind, b: String, jump_if_true: bool, target: String },
    CmpLocalLenJump { a: String, kind: CmpKind, b: String, jump_if_true: bool, target: String },
    CmpGlobalLen { a: String, kind: CmpKind, b: String },
    CmpGlobalLenJump { a: String, kind: CmpKind, b: String, jump_if_true: bool, target: String },
    LocalEqStrJump { name: String, lit: String, jump_if_true: bool, target: String },
    EqStrJump { lit: String, jump_if_true: bool, target: String },
    IndexGlobalEqStrJump { table: String, index: String, lit: String, jump_if_true: bool, target: String },
    StoreLocalCmpJump { name: String, kind: CmpKind, imm: Fraction, jump_if_true: bool, target: String },
    StoreLocalEqStrJump { name: String, lit: String, jump_if_true: bool, target: String },
    /// 超级指令：scan_span/scan_until(local_s, local_i, 字面量字符集)（0,1）。
    ScanLocalLit { until: bool, s: String, i: String, charset: String },
    /// 超级指令：INDEX_GG tbl idx; STORE_LOCAL_EQ_STR_J name ...（0,0）。
    IndexGlobalStoreEqStrJump { table: String, index: String, name: String, lit: String, jump_if_true: bool, target: String },
    /// 超级指令：CHAR_CLASS_AT s i; STORE_LOCAL_J name ...（0,0）。
    CharClassStoreCmpJump { s: String, i: String, name: String, kind: CmpKind, imm: Fraction, jump_if_true: bool, target: String },
    /// 比较：LOCAL a 与 len(GLOBAL b)（0,1）。
    CmpLocalGlobalLen { a: String, kind: CmpKind, b: String },
    CmpLocalGlobalLenJump { a: String, kind: CmpKind, b: String, jump_if_true: bool, target: String },
    /// 超级指令：两个局部变量比较（合并 LOAD_LOCAL + LOAD_LOCAL + CMP）。
    CmpLocalLocal(String, CmpKind, String),
    /// 超级指令：局部变量与另一个局部变量的 len 比较（LOAD a; LOAD b; BUILTIN len 1; CMP）。
    CmpLocalLen(String, CmpKind, String),
    /// 超级指令：局部变量的 len（LOAD_LOCAL + BUILTIN len 1）。
    LocalLen(String),
    /// 超级指令：`table[index]`（LOAD table; LOAD index; INDEX_GET）。
    IndexLocalLocal(String, String),
    IndexGlobalGlobal(String, String),
    IndexLocalGlobal(String, String),
    IndexGlobalLocal(String, String),
    /// 超级指令：char_class_at(local_s, local_i)（LOAD_LOCAL; LOAD_LOCAL; BUILTIN char_class_at 2）。
    CharClassAt(String, String),
    /// 连续压入两个局部变量（LOAD_LOCAL a; LOAD_LOCAL b 融合）。
    LoadLocalPair(String, String),
    /// 局部值常量下标：LOAD_LOCAL x; PUSH k; INDEX_GET（0,1）。
    IndexLocalImm(String, Fraction),
    /// len(local)>0 条件跳转（LocalLen + PUSH 0 + GT + JZ/JNZ，0,0）。
    LocalLenNonzeroJump { name: String, jump_if_nonzero: bool, target: String },
    /// LOAD_LOCAL2 a b; BUILTIN bn 2 -> 单条（0,1）。
    Builtin2Local { builtin: String, a: String, b: String },
    /// INDEX_GET_IMM src imm; STORE_LOCAL dst -> 单条（0,0）。
    IndexLocalImmStore { src: String, imm: Fraction, dst: String },
    /// LOAD_LOCAL src; APPEND_LOCAL dst -> 单条（0,0）。
    AppendLocalLocal { dst: String, src: String },
    /// INDEX_GET_IMM src imm; APPEND_LOCAL dst -> 单条（0,0）。
    AppendLocalIndexImm { dst: String, src: String, imm: Fraction },
    LoadLocal(String),
    StoreGlobal(String),
    StoreLocal(String),
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    PowOp,
    Neg,
    Abs,
    Min,
    Max,
    Sqrt,
    Sin,
    Cos,
    Tan,
    Asin,
    Acos,
    Atan,
    Sinh,
    Cosh,
    Tanh,
    Atanh,
    Exp,
    Ln,
    Ceil,
    Round,
    Sign,
    Conj,
    Re,
    Im,
    Arg,
    NormSq,
    CisTurns,
    SpinorU,
    Atan2,
    Complex,
    Polar,
    Gamma,
    Rapidity,
    LorentzT,
    LorentzX,
    GordonTx,
    GordonXX,
    GordonDet,
    MinkowskiDot1,
    GeodesicInterval,
    NewtonianPhi,
    EscapeVelocity,
    OrbitalVelocity,
    SchwarzschildRadius,
    Norm2,
    Norm3,
    Dot2,
    Dist2,
    Cross2,
    CrossX,
    CrossY,
    CrossZ,
    GramDet2,
    Dot3,
    Dist3,
    Det3,
    Det4,
    DetN,
    DotN,
    MinkowskiDot4,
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
    LorentzForce,
    LorentzPower,
    ChargeFlux,
    WilsonLoop,
    Hypercharge,
    WeakCharge,
    ColorSinglet,
    ColorTriality,
    TidalGradient,
    PhaseCanon,
    PhaseWinding,
    PhaseOrder,
    PhaseConj,
    PhaseMajorana,
    PhaseDiff,
    PhaseQuantized,
    FlavorOsc,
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
            AsmInstr::PushString(v) => format!("PUSH_STRING {}", quote_asm(v)),
            AsmInstr::LoadField(n) => format!("LOAD_FIELD {n}"),
            AsmInstr::MakeArray(n) => format!("MAKE_ARRAY {n}"),
            AsmInstr::MakeStruct(n, fields) => {
                if fields.is_empty() {
                    format!("MAKE_STRUCT {n}")
                } else {
                    format!("MAKE_STRUCT {n} {}", fields.join(" "))
                }
            }
            AsmInstr::IndexGet => "INDEX_GET".to_string(),
            AsmInstr::PhaseAlong => "PHASE_ALONG".to_string(),
            AsmInstr::SetField(n) => format!("SET_FIELD {n}"),
            AsmInstr::Builtin(n, argc) => format!("BUILTIN {n} {argc}"),
            AsmInstr::LoadGlobal(n) => format!("LOAD_GLOBAL {n}"),
            AsmInstr::AddGlobal(n) => format!("ADD_GLOBAL {n}"),
            AsmInstr::AddLocal(n) => format!("ADD_LOCAL {n}"),
            AsmInstr::AddGlobalImm(n, imm) => format!("ADD_GLOBAL_IMM {n} {}", imm.display_exact()),
            AsmInstr::AddLocalImm(n, imm) => format!("ADD_LOCAL_IMM {n} {}", imm.display_exact()),
            AsmInstr::AppendGlobal(n) => format!("APPEND_GLOBAL {n}"),
            AsmInstr::AppendLocal(n) => format!("APPEND_LOCAL {n}"),
            AsmInstr::CmpLocal(n, k, imm) => {
                format!("LOCAL_{} {} {}", k.op_name(), n, imm.display_exact())
            }
            AsmInstr::CmpGlobal(n, k, imm) => {
                format!("GLOBAL_{} {} {}", k.op_name(), n, imm.display_exact())
            }
            AsmInstr::LocalEqStr(n, v) => format!("LOCAL_EQ_STR {} {}", n, quote_asm(v)),
            AsmInstr::GlobalEqStr(n, v) => format!("GLOBAL_EQ_STR {} {}", n, quote_asm(v)),
            AsmInstr::EqStr(v) => format!("EQ_STR {}", quote_asm(v)),
            AsmInstr::CmpLocalJump { name, kind, imm, jump_if_true, target } => format!(
                "LOCAL_J{}_{} {} {} {}",
                if *jump_if_true { "T" } else { "F" },
                kind.op_name(),
                name,
                imm.display_exact(),
                target
            ),
            AsmInstr::CmpGlobalJump { name, kind, imm, jump_if_true, target } => format!(
                "GLOBAL_J{}_{} {} {} {}",
                if *jump_if_true { "T" } else { "F" },
                kind.op_name(),
                name,
                imm.display_exact(),
                target
            ),
            AsmInstr::CmpLocalLocalJump { a, kind, b, jump_if_true, target } => format!(
                "LOCAL_CMP_J{}_{} {} {} {}",
                if *jump_if_true { "T" } else { "F" },
                kind.op_name(),
                a,
                b,
                target
            ),
            AsmInstr::CmpLocalLenJump { a, kind, b, jump_if_true, target } => format!(
                "LOCAL_LEN_CMP_J{}_{} {} {} {}",
                if *jump_if_true { "T" } else { "F" },
                kind.op_name(),
                a,
                b,
                target
            ),
            AsmInstr::CmpGlobalLen { a, kind, b } => format!(
                "GLOBAL_LEN_CMP_{} {} {}",
                kind.op_name(),
                a,
                b
            ),
            AsmInstr::CmpGlobalLenJump { a, kind, b, jump_if_true, target } => format!(
                "GLOBAL_LEN_CMP_J{}_{} {} {} {}",
                if *jump_if_true { "T" } else { "F" },
                kind.op_name(),
                a,
                b,
                target
            ),
            AsmInstr::StoreLocalCmpJump { name, kind, imm, jump_if_true, target } => format!(
                "STORE_LOCAL_J{}_{} {} {} {}",
                if *jump_if_true { "T" } else { "F" },
                kind.op_name(),
                name,
                imm.display_exact(),
                target
            ),
            AsmInstr::StoreLocalEqStrJump { name, lit, jump_if_true, target } => format!(
                "STORE_LOCAL_EQ_STR_J{} {} {} {}",
                if *jump_if_true { "T" } else { "F" },
                name,
                quote_asm(lit),
                target
            ),
            AsmInstr::ScanLocalLit { until, s, i, charset } => format!(
                "SCAN_{}_LIT {} {} {}",
                if *until { "UNTIL" } else { "SPAN" },
                s,
                i,
                quote_asm(charset)
            ),
            AsmInstr::IndexGlobalStoreEqStrJump { table, index, name, lit, jump_if_true, target } => format!(
                "INDEX_GG_STORE_EQ_STR_J{} {} {} {} {} {}",
                if *jump_if_true { "T" } else { "F" },
                table,
                index,
                name,
                quote_asm(lit),
                target
            ),
            AsmInstr::CharClassStoreCmpJump { s, i, name, kind, imm, jump_if_true, target } => format!(
                "CHAR_CLASS_STORE_J{}_{} {} {} {} {} {}",
                if *jump_if_true { "T" } else { "F" },
                kind.op_name(),
                s,
                i,
                name,
                imm.display_exact(),
                target
            ),
            AsmInstr::CmpLocalGlobalLen { a, kind, b } => format!(
                "LOCAL_GLOBAL_LEN_CMP_{} {} {}",
                kind.op_name(),
                a,
                b
            ),
            AsmInstr::CmpLocalGlobalLenJump { a, kind, b, jump_if_true, target } => format!(
                "LOCAL_GLOBAL_LEN_CMP_J{}_{} {} {} {}",
                if *jump_if_true { "T" } else { "F" },
                kind.op_name(),
                a,
                b,
                target
            ),
            AsmInstr::LocalEqStrJump { name, lit, jump_if_true, target } => format!(
                "LOCAL_EQ_STR_J{} {} {} {}",
                if *jump_if_true { "T" } else { "F" },
                name,
                quote_asm(lit),
                target
            ),
            AsmInstr::EqStrJump { lit, jump_if_true, target } => format!(
                "EQ_STR_J{} {} {}",
                if *jump_if_true { "T" } else { "F" },
                quote_asm(lit),
                target
            ),
            AsmInstr::IndexGlobalEqStrJump { table, index, lit, jump_if_true, target } => format!(
                "INDEX_GG_EQ_STR_J{} {} {} {} {}",
                if *jump_if_true { "T" } else { "F" },
                table,
                index,
                quote_asm(lit),
                target
            ),
            AsmInstr::CmpLocalLocal(a, k, b) => {
                format!("LOCAL_CMP_{} {} {}", k.op_name(), a, b)
            }
            AsmInstr::CmpLocalLen(a, k, b) => {
                format!("LOCAL_LEN_CMP_{} {} {}", k.op_name(), a, b)
            }
            AsmInstr::LocalLen(n) => format!("LOCAL_LEN {n}"),
            AsmInstr::IndexLocalLocal(a, b) => format!("INDEX_LL {a} {b}"),
            AsmInstr::IndexGlobalGlobal(a, b) => format!("INDEX_GG {a} {b}"),
            AsmInstr::IndexLocalGlobal(a, b) => format!("INDEX_LG {a} {b}"),
            AsmInstr::IndexGlobalLocal(a, b) => format!("INDEX_GL {a} {b}"),
            AsmInstr::CharClassAt(a, b) => format!("CHAR_CLASS_AT {a} {b}"),
            AsmInstr::LoadLocalPair(a, b) => format!("LOAD_LOCAL2 {a} {b}"),
            AsmInstr::IndexLocalImm(a, imm) => format!("INDEX_GET_IMM {a} {}", imm.display_exact()),
            AsmInstr::LocalLenNonzeroJump { name, jump_if_nonzero, target } => format!(
                "LOCAL_LEN_NONZERO_J{} {} {}",
                if *jump_if_nonzero { "T" } else { "F" },
                name,
                target
            ),
            AsmInstr::Builtin2Local { builtin, a, b } => format!("BUILTIN2_LOCALS {builtin} {a} {b}"),
            AsmInstr::IndexLocalImmStore { src, imm, dst } => {
                format!("INDEX_GET_IMM_STORE {src} {} {dst}", imm.display_exact())
            }
            AsmInstr::AppendLocalLocal { dst, src } => format!("APPEND_LOCAL_LOCAL {dst} {src}"),
            AsmInstr::AppendLocalIndexImm { dst, src, imm } => format!(
                "APPEND_LOCAL_IMM {dst} {src} {}",
                imm.display_exact()
            ),
            AsmInstr::LoadLocal(n) => format!("LOAD_LOCAL {n}"),
            AsmInstr::StoreGlobal(n) => format!("STORE_GLOBAL {n}"),
            AsmInstr::StoreLocal(n) => format!("STORE_LOCAL {n}"),
            AsmInstr::Add => "ADD".to_string(),
            AsmInstr::Sub => "SUB".to_string(),
            AsmInstr::Mul => "MUL".to_string(),
            AsmInstr::Div => "DIV".to_string(),
            AsmInstr::Mod => "MOD".to_string(),
            AsmInstr::PowOp => "POW_OP".to_string(),
            AsmInstr::Neg => "NEG".to_string(),
            AsmInstr::Abs => "ABS".to_string(),
            AsmInstr::Min => "MIN".to_string(),
            AsmInstr::Max => "MAX".to_string(),
            AsmInstr::Sqrt => "SQRT".to_string(),
            AsmInstr::Sin => "SIN".to_string(),
            AsmInstr::Cos => "COS".to_string(),
            AsmInstr::Tan => "TAN".to_string(),
            AsmInstr::Asin => "ASIN".to_string(),
            AsmInstr::Acos => "ACOS".to_string(),
            AsmInstr::Atan => "ATAN".to_string(),
            AsmInstr::Sinh => "SINH".to_string(),
            AsmInstr::Cosh => "COSH".to_string(),
            AsmInstr::Tanh => "TANH".to_string(),
            AsmInstr::Atanh => "ATANH".to_string(),
            AsmInstr::Exp => "EXP".to_string(),
            AsmInstr::Ln => "LN".to_string(),
            AsmInstr::Ceil => "CEIL".to_string(),
            AsmInstr::Round => "ROUND".to_string(),
            AsmInstr::Sign => "SIGN".to_string(),
            AsmInstr::Conj => "CONJ".to_string(),
            AsmInstr::Re => "RE".to_string(),
            AsmInstr::Im => "IM".to_string(),
            AsmInstr::Arg => "ARG".to_string(),
            AsmInstr::NormSq => "NORM_SQ".to_string(),
            AsmInstr::CisTurns => "CIS_TURNS".to_string(),
            AsmInstr::SpinorU => "SPINOR_U".to_string(),
            AsmInstr::Atan2 => "ATAN2".to_string(),
            AsmInstr::Complex => "COMPLEX".to_string(),
            AsmInstr::Polar => "POLAR".to_string(),
            AsmInstr::Gamma => "GAMMA".to_string(),
            AsmInstr::Rapidity => "RAPIDITY".to_string(),
            AsmInstr::LorentzT => "LORENTZ_T".to_string(),
            AsmInstr::LorentzX => "LORENTZ_X".to_string(),
            AsmInstr::GordonTx => "GORDON_TX".to_string(),
            AsmInstr::GordonXX => "GORDON_XX".to_string(),
            AsmInstr::GordonDet => "GORDON_DET".to_string(),
            AsmInstr::MinkowskiDot1 => "MINKOWSKI_DOT1".to_string(),
            AsmInstr::GeodesicInterval => "GEODESIC_INTERVAL".to_string(),
            AsmInstr::NewtonianPhi => "NEWTONIAN_PHI".to_string(),
            AsmInstr::EscapeVelocity => "ESCAPE_VELOCITY".to_string(),
            AsmInstr::OrbitalVelocity => "ORBITAL_VELOCITY".to_string(),
            AsmInstr::SchwarzschildRadius => "SCHWARZSCHILD_RADIUS".to_string(),
            AsmInstr::Norm2 => "NORM2".to_string(),
            AsmInstr::Norm3 => "NORM3".to_string(),
            AsmInstr::Dot2 => "DOT2".to_string(),
            AsmInstr::Dist2 => "DIST2".to_string(),
            AsmInstr::Cross2 => "CROSS2".to_string(),
            AsmInstr::CrossX => "CROSS_X".to_string(),
            AsmInstr::CrossY => "CROSS_Y".to_string(),
            AsmInstr::CrossZ => "CROSS_Z".to_string(),
            AsmInstr::GramDet2 => "GRAM_DET2".to_string(),
            AsmInstr::Dot3 => "DOT3".to_string(),
            AsmInstr::Dist3 => "DIST3".to_string(),
            AsmInstr::Det3 => "DET3".to_string(),
            AsmInstr::Det4 => "DET4".to_string(),
            AsmInstr::DetN => "DET_N".to_string(),
            AsmInstr::DotN => "DOT_N".to_string(),
            AsmInstr::MinkowskiDot4 => "MINKOWSKI_DOT4".to_string(),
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
            AsmInstr::LorentzForce => "LORENTZ_FORCE".to_string(),
            AsmInstr::LorentzPower => "LORENTZ_POWER".to_string(),
            AsmInstr::ChargeFlux => "CHARGE_FLUX".to_string(),
            AsmInstr::WilsonLoop => "WILSON_LOOP".to_string(),
            AsmInstr::Hypercharge => "HYPERCHARGE".to_string(),
            AsmInstr::WeakCharge => "WEAK_CHARGE".to_string(),
            AsmInstr::ColorSinglet => "COLOR_SINGLET".to_string(),
            AsmInstr::ColorTriality => "COLOR_TRIALITY".to_string(),
            AsmInstr::TidalGradient => "TIDAL_GRADIENT".to_string(),
            AsmInstr::PhaseCanon => "PHASE_CANON".to_string(),
            AsmInstr::PhaseWinding => "PHASE_WINDING".to_string(),
            AsmInstr::PhaseOrder => "PHASE_ORDER".to_string(),
            AsmInstr::PhaseConj => "PHASE_CONJ".to_string(),
            AsmInstr::PhaseMajorana => "PHASE_MAJORANA".to_string(),
            AsmInstr::PhaseDiff => "PHASE_DIFF".to_string(),
            AsmInstr::PhaseQuantized => "PHASE_QUANTIZED".to_string(),
            AsmInstr::FlavorOsc => "FLAVOR_OSC".to_string(),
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
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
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

// ───────────────────────────── 编译器 ─────────────────────────────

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
            Stmt::Module { name, line, .. } => {
                return Err(LangError::at(*line, format!("module {name:?} must be flattened before compilation")));
            }
            Stmt::Import { path, line } => {
                return Err(LangError::at(*line, format!("unresolved import {path:?}")));
            }
            Stmt::Use { line, .. } => {
                return Err(LangError::at(*line, "use declaration must be resolved before compilation"));
            }
            Stmt::Export { line, .. } => {
                return Err(LangError::at(*line, "pub declaration must be resolved before compilation"));
            }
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
                self.emit(AsmInstr::Mu(name.clone(), value.clone()));
            }
            Stmt::ParamDecl { name, value, line } => {
                if name != "kappa" {
                    return Err(LangError::at(*line, format!("unknown parameter {name:?}")));
                }
                self.emit(AsmInstr::Kappa(value.clone()));
            }
            Stmt::PhaseDecl { name, expr, direction, .. } => {
                self.compile_expr(expr)?;
                if let Some(dir) = direction {
                    self.compile_expr(dir)?;
                    self.emit(AsmInstr::PhaseAlong);
                }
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
                let slot = self.resolve(name, *line)?;
                if let Some(elem) = append_self_arg(name, expr) {
                    // `x = append(x, e)`：就地 push，避免每次重建整数组。
                    self.compile_expr(elem)?;
                    match &slot {
                        Slot::Global(k) => self.emit(AsmInstr::AppendGlobal(k.clone())),
                        Slot::Local(k) => self.emit(AsmInstr::AppendLocal(k.clone())),
                    }
                } else if let Some(terms) = add_assign_terms(name, expr) {
                    // `x = x + t1 - t2 + ...`（且各 t 不引用 x）：逐项求出后就地累加。
                    for (term, is_sub) in terms {
                        self.compile_expr(term)?;
                        if is_sub {
                            self.emit(AsmInstr::Neg);
                        }
                        match &slot {
                            Slot::Global(k) => self.emit(AsmInstr::AddGlobal(k.clone())),
                            Slot::Local(k) => self.emit(AsmInstr::AddLocal(k.clone())),
                        }
                    }
                } else {
                    self.compile_expr(expr)?;
                    self.emit_store_slot(&slot);
                }
            }
            Stmt::SetField { name, expr, .. } => {
                self.compile_expr(expr)?;
                self.emit(AsmInstr::SetField(name.clone()));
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
                // 0 次重复不执行块体（旧实现是 do-while 计数，repeat 0 会下溢成死循环）。
                if *count == 0 {
                    return Ok(());
                }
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
                self.compile_cond_false(cond, &else_lbl)?;
                self.compile_block(then_body, true)?;
                self.emit(AsmInstr::Jmp(end_lbl.clone()));
                self.emit(AsmInstr::Label(else_lbl));
                self.compile_block(else_body, true)?;
                self.emit(AsmInstr::Label(end_lbl));
            }
            Stmt::While { cond, body, .. } => {
                // 循环旋转：先跳到检查点，body 末尾直接落入检查点（去掉了每次迭代的回边 JMP）。
                let start = self.new_label("while");
                let check = self.new_label("whilecheck");
                let end = self.new_label("endwhile");
                self.emit(AsmInstr::Jmp(check.clone()));
                self.emit(AsmInstr::Label(start.clone()));
                self.loops.push(LoopCtx {
                    break_label: end.clone(),
                    continue_label: check.clone(),
                });
                self.compile_block(body, true)?;
                self.emit(AsmInstr::Label(check.clone()));
                self.compile_cond_true(cond, &start)?;
                self.emit(AsmInstr::Label(end));
                self.loops.pop();
            }
            Stmt::For { var, start, end, inclusive, body, .. } => {
                let start_tmp = format!("__for_start_{}", self.temp_id);
                let end_tmp = format!("__for_end_{}", self.temp_id);
                self.temp_id += 1;
                // 范围端点在外层作用域中从左到右求值一次
                // （因此 `for i in i..n` 可以读取外层 i）。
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
            Stmt::ForEach { var, iterable, body, .. } => {
                let iter_tmp = format!("__iter_{}", self.temp_id);
                let idx_tmp = format!("__idx_{}", self.temp_id);
                let len_tmp = format!("__len_{}", self.temp_id);
                self.temp_id += 1;
                // 可迭代对象只求值一次，随后按索引遍历其长度。
                self.compile_expr(iterable)?;
                self.emit_store(&iter_tmp);
                self.emit_load(&iter_tmp);
                self.emit(AsmInstr::Builtin("len".to_string(), 1));
                self.emit_store(&len_tmp);
                self.emit(AsmInstr::Push(Fraction::zero()));
                self.emit_store(&idx_tmp);

                self.scopes.push(BTreeMap::new());
                let var_slot = self.declare(var);
                let loop_lbl = self.new_label("foreach");
                let step_lbl = self.new_label("foreach_step");
                let end_lbl = self.new_label("foreach_end");
                self.loops.push(LoopCtx {
                    break_label: end_lbl.clone(),
                    continue_label: step_lbl.clone(),
                });
                self.emit(AsmInstr::Label(loop_lbl.clone()));
                self.emit_load(&idx_tmp);
                self.emit_load(&len_tmp);
                self.emit(AsmInstr::Lt);
                self.emit(AsmInstr::Jz(end_lbl.clone()));
                self.emit_load(&iter_tmp);
                self.emit_load(&idx_tmp);
                self.emit(AsmInstr::IndexGet);
                self.emit_store_slot(&var_slot);
                self.compile_block(body, false)?;
                self.emit(AsmInstr::Label(step_lbl));
                self.emit_load(&idx_tmp);
                self.emit(AsmInstr::Push(Fraction::one()));
                self.emit(AsmInstr::Add);
                self.emit_store(&idx_tmp);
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

    /// 分支式条件编译：把 `and`/`or`/`not` 直接编译成条件跳转链（不物化 1/0），
    /// 消除每个连接词的 PUSH 1/0 + JMP + 中间标签。语义与 compile_bool 一致。
    fn compile_cond_false(&mut self, expr: &BoolExpr, false_lbl: &str) -> Result<(), LangError> {
        match expr {
            BoolExpr::Compare { left, op, right, .. } => {
                self.compile_expr(left)?;
                self.compile_expr(right)?;
                self.emit(cmp_instr(*op));
                self.emit(AsmInstr::Jz(false_lbl.to_string()));
            }
            BoolExpr::Truthy { expr, .. } => {
                self.compile_expr(expr)?;
                self.emit(AsmInstr::Push(Fraction::zero()));
                self.emit(AsmInstr::Ne);
                self.emit(AsmInstr::Jz(false_lbl.to_string()));
            }
            BoolExpr::Not(inner, _) => self.compile_cond_true(inner, false_lbl)?,
            BoolExpr::And(left, right, _) => {
                self.compile_cond_false(left, false_lbl)?;
                self.compile_cond_false(right, false_lbl)?;
            }
            BoolExpr::Or(left, right, _) => {
                let true_lbl = self.new_label("or_true");
                self.compile_cond_true(left, &true_lbl)?;
                self.compile_cond_false(right, false_lbl)?;
                self.emit(AsmInstr::Label(true_lbl));
            }
        }
        Ok(())
    }

    fn compile_cond_true(&mut self, expr: &BoolExpr, true_lbl: &str) -> Result<(), LangError> {
        match expr {
            BoolExpr::Compare { left, op, right, .. } => {
                self.compile_expr(left)?;
                self.compile_expr(right)?;
                self.emit(cmp_instr(*op));
                self.emit(AsmInstr::Jnz(true_lbl.to_string()));
            }
            BoolExpr::Truthy { expr, .. } => {
                self.compile_expr(expr)?;
                self.emit(AsmInstr::Push(Fraction::zero()));
                self.emit(AsmInstr::Ne);
                self.emit(AsmInstr::Jnz(true_lbl.to_string()));
            }
            BoolExpr::Not(inner, _) => self.compile_cond_false(inner, true_lbl)?,
            BoolExpr::Or(left, right, _) => {
                self.compile_cond_true(left, true_lbl)?;
                self.compile_cond_true(right, true_lbl)?;
            }
            BoolExpr::And(left, right, _) => {
                let skip = self.new_label("and_false");
                self.compile_cond_false(left, &skip)?;
                self.compile_cond_true(right, true_lbl)?;
                self.emit(AsmInstr::Label(skip));
            }
        }
        Ok(())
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
            Expr::Number(v, _) => self.emit(AsmInstr::Push(v.clone())),
            Expr::String(v, _) => self.emit(AsmInstr::PushString(v.clone())),
            Expr::Array(items, _) => {
                for item in items {
                    self.compile_expr(item)?;
                }
                self.emit(AsmInstr::MakeArray(items.len()));
            }
            Expr::Struct { name, fields, .. } => {
                let keys: Vec<String> = fields.iter().map(|(k, _)| k.clone()).collect();
                for (_, value) in fields {
                    self.compile_expr(value)?;
                }
                self.emit(AsmInstr::MakeStruct(name.clone(), keys));
            }
            Expr::Index { target, index, .. } => {
                self.compile_expr(target)?;
                self.compile_expr(index)?;
                self.emit(AsmInstr::IndexGet);
            }
            Expr::FieldAccess { target, field, .. } => {
                self.compile_expr(target)?;
                self.emit(AsmInstr::PushString(field.clone()));
                self.emit(AsmInstr::IndexGet);
            }
            Expr::Var(name, line) => {
                let slot = self.resolve(name, *line)?;
                self.emit_load_slot(&slot);
            }
            Expr::Kappa(_) => self.emit(AsmInstr::PushKappa),
            Expr::Field(name, _) => self.emit(AsmInstr::LoadField(name.clone())),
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
                    BinOp::Mod => AsmInstr::Mod,
                    BinOp::Pow => AsmInstr::PowOp,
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
                "sqrt" | "sin" | "cos" | "tan" | "asin" | "acos" | "atan"
                | "sinh" | "cosh" | "tanh" | "atanh" | "exp" | "ln"
                | "ceil" | "round" | "sign" | "conj" | "re" | "im" | "arg"
                | "norm_sq" | "cis_turns" | "spinor_u" | "gordon_xx" => {
                    if args.len() != 1 {
                        return Err(LangError::at(*line, format!("{name} expects 1 argument")));
                    }
                    self.compile_expr(&args[0])?;
                    self.emit(match name.as_str() {
                        "sqrt" => AsmInstr::Sqrt,
                        "sin" => AsmInstr::Sin,
                        "cos" => AsmInstr::Cos,
                        "tan" => AsmInstr::Tan,
                        "asin" => AsmInstr::Asin,
                        "acos" => AsmInstr::Acos,
                        "atan" => AsmInstr::Atan,
                        "sinh" => AsmInstr::Sinh,
                        "cosh" => AsmInstr::Cosh,
                        "tanh" => AsmInstr::Tanh,
                        "atanh" => AsmInstr::Atanh,
                        "exp" => AsmInstr::Exp,
                        "ln" => AsmInstr::Ln,
                        "ceil" => AsmInstr::Ceil,
                        "round" => AsmInstr::Round,
                        "sign" => AsmInstr::Sign,
                        "conj" => AsmInstr::Conj,
                        "re" => AsmInstr::Re,
                        "im" => AsmInstr::Im,
                        "arg" => AsmInstr::Arg,
                        "norm_sq" => AsmInstr::NormSq,
                        "cis_turns" => AsmInstr::CisTurns,
                        "spinor_u" => AsmInstr::SpinorU,
                        "gordon_xx" => AsmInstr::GordonXX,
                        _ => unreachable!(),
                    });
                }
                "atan2" | "complex" | "polar" | "gamma" | "rapidity" | "gordon_tx"
                | "gordon_det" | "norm2" => {
                    if args.len() != 2 {
                        return Err(LangError::at(*line, format!("{name} expects 2 arguments")));
                    }
                    self.compile_expr(&args[0])?;
                    self.compile_expr(&args[1])?;
                    self.emit(match name.as_str() {
                        "atan2" => AsmInstr::Atan2,
                        "complex" => AsmInstr::Complex,
                        "polar" => AsmInstr::Polar,
                        "gamma" => AsmInstr::Gamma,
                        "rapidity" => AsmInstr::Rapidity,
                        "gordon_tx" => AsmInstr::GordonTx,
                        "gordon_det" => AsmInstr::GordonDet,
                        "norm2" => AsmInstr::Norm2,
                        _ => unreachable!(),
                    });
                }
                "newtonian_phi" | "escape_velocity" | "orbital_velocity" | "schwarzschild_radius" | "norm3" => {
                    if args.len() != 3 {
                        return Err(LangError::at(*line, format!("{name} expects 3 arguments")));
                    }
                    for arg in args {
                        self.compile_expr(arg)?;
                    }
                    self.emit(match name.as_str() {
                        "newtonian_phi" => AsmInstr::NewtonianPhi,
                        "escape_velocity" => AsmInstr::EscapeVelocity,
                        "orbital_velocity" => AsmInstr::OrbitalVelocity,
                        "schwarzschild_radius" => AsmInstr::SchwarzschildRadius,
                        "norm3" => AsmInstr::Norm3,
                        _ => unreachable!(),
                    });
                }
                "lorentz_t" | "lorentz_x" => {
                    if args.len() != 4 {
                        return Err(LangError::at(*line, format!("{name} expects 4 arguments")));
                    }
                    for arg in args {
                        self.compile_expr(arg)?;
                    }
                    self.emit(if name == "lorentz_t" { AsmInstr::LorentzT } else { AsmInstr::LorentzX });
                }
                "dot2" | "dist2" | "cross2" | "gram_det2" => {
                    if args.len() != 4 {
                        return Err(LangError::at(*line, format!("{name} expects 4 arguments")));
                    }
                    for arg in args {
                        self.compile_expr(arg)?;
                    }
                    self.emit(match name.as_str() {
                        "dot2" => AsmInstr::Dot2,
                        "dist2" => AsmInstr::Dist2,
                        "cross2" => AsmInstr::Cross2,
                        "gram_det2" => AsmInstr::GramDet2,
                        _ => unreachable!(),
                    });
                }
                "minkowski_dot1" | "geodesic_interval" => {
                    if args.len() != 5 {
                        return Err(LangError::at(*line, format!("{name} expects 5 arguments")));
                    }
                    for arg in args {
                        self.compile_expr(arg)?;
                    }
                    self.emit(if name == "minkowski_dot1" { AsmInstr::MinkowskiDot1 } else { AsmInstr::GeodesicInterval });
                }
                "dot3" | "dist3" | "cross_x" | "cross_y" | "cross_z" => {
                    if args.len() != 6 {
                        return Err(LangError::at(*line, format!("{name} expects 6 arguments")));
                    }
                    for arg in args {
                        self.compile_expr(arg)?;
                    }
                    self.emit(match name.as_str() {
                        "dot3" => AsmInstr::Dot3,
                        "dist3" => AsmInstr::Dist3,
                        "cross_x" => AsmInstr::CrossX,
                        "cross_y" => AsmInstr::CrossY,
                        "cross_z" => AsmInstr::CrossZ,
                        _ => unreachable!(),
                    });
                }
                "minkowski_dot4" => {
                    if args.len() != 9 {
                        return Err(LangError::at(*line, format!("{name} expects 9 arguments")));
                    }
                    for arg in args {
                        self.compile_expr(arg)?;
                    }
                    self.emit(AsmInstr::MinkowskiDot4);
                }
                "det_n" | "dot_n" => {
                    if args.len() < 2 {
                        return Err(LangError::at(*line, format!("{name} expects at least 2 arguments")));
                    }
                    // 先压入各元素，再压入维数，使 VM 可以先弹出 n
                    // 再按顺序取出 n^2 或 2n 个元素。
                    for arg in &args[1..] {
                        self.compile_expr(arg)?;
                    }
                    self.compile_expr(&args[0])?;
                    self.emit(if name == "det_n" { AsmInstr::DetN } else { AsmInstr::DotN });
                }
                "det3" => {
                    if args.len() != 9 {
                        return Err(LangError::at(*line, "det3 expects 9 arguments"));
                    }
                    for arg in args {
                        self.compile_expr(arg)?;
                    }
                    self.emit(AsmInstr::Det3);
                }
                "det4" => {
                    if args.len() != 16 {
                        return Err(LangError::at(*line, "det4 expects 16 arguments"));
                    }
                    for arg in args {
                        self.compile_expr(arg)?;
                    }
                    self.emit(AsmInstr::Det4);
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
                "lorentz_force" => {
                    if args.len() != 10 {
                        return Err(LangError::at(*line, "lorentz_force expects 10 arguments".to_string()));
                    }
                    for arg in args {
                        self.compile_expr(arg)?;
                    }
                    self.emit(AsmInstr::LorentzForce);
                }
                "lorentz_power" => {
                    if args.len() != 7 {
                        return Err(LangError::at(*line, "lorentz_power expects 7 arguments".to_string()));
                    }
                    for arg in args {
                        self.compile_expr(arg)?;
                    }
                    self.emit(AsmInstr::LorentzPower);
                }
                "charge_flux" | "wilson_loop" => {
                    if args.len() != 1 {
                        return Err(LangError::at(*line, format!("{name} expects 1 argument")));
                    }
                    self.compile_expr(&args[0])?;
                    self.emit(if name == "charge_flux" { AsmInstr::ChargeFlux } else { AsmInstr::WilsonLoop });
                }
                "hypercharge" | "weak_charge" => {
                    if args.len() != 2 {
                        return Err(LangError::at(*line, format!("{name} expects 2 arguments")));
                    }
                    for arg in args {
                        self.compile_expr(arg)?;
                    }
                    self.emit(if name == "hypercharge" { AsmInstr::Hypercharge } else { AsmInstr::WeakCharge });
                }
                "color_singlet" | "color_triality" | "tidal_gradient" => {
                    if args.len() != 3 {
                        return Err(LangError::at(*line, format!("{name} expects 3 arguments")));
                    }
                    for arg in args {
                        self.compile_expr(arg)?;
                    }
                    self.emit(match name.as_str() {
                        "color_singlet" => AsmInstr::ColorSinglet,
                        "color_triality" => AsmInstr::ColorTriality,
                        "tidal_gradient" => AsmInstr::TidalGradient,
                        _ => unreachable!(),
                    });
                }
                "phase_canon" | "phase_winding" | "phase_order" | "phase_conj"
                | "phase_majorana" => {
                    if args.len() != 1 {
                        return Err(LangError::at(*line, format!("{name} expects 1 argument")));
                    }
                    self.compile_expr(&args[0])?;
                    self.emit(match name.as_str() {
                        "phase_canon" => AsmInstr::PhaseCanon,
                        "phase_winding" => AsmInstr::PhaseWinding,
                        "phase_order" => AsmInstr::PhaseOrder,
                        "phase_conj" => AsmInstr::PhaseConj,
                        "phase_majorana" => AsmInstr::PhaseMajorana,
                        _ => unreachable!(),
                    });
                }
                "phase_diff" | "phase_quantized" | "flavor_osc" => {
                    if args.len() != 2 {
                        return Err(LangError::at(*line, format!("{name} expects 2 arguments")));
                    }
                    for arg in args {
                        self.compile_expr(arg)?;
                    }
                    self.emit(match name.as_str() {
                        "phase_diff" => AsmInstr::PhaseDiff,
                        "phase_quantized" => AsmInstr::PhaseQuantized,
                        "flavor_osc" => AsmInstr::FlavorOsc,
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
                    if crate::analyzer::is_builtin(name) {
                        self.emit(AsmInstr::Builtin(name.clone(), args.len()));
                    } else {
                        self.emit(AsmInstr::Call(name.clone(), args.len()));
                    }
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
        // 主程序有根词法作用域。控制流块内的声明
        // 属于块作用域，不会泄漏到根作用域。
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
            // 全局变量对函数内可见，但函数局部变量/参数会遮蔽它们。
            self.scopes.push(global_scope.clone());
            self.scopes.push(BTreeMap::new());
            for p in &f.params {
                // CALL 以源参数名建立栈帧局部变量。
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

/// 编译并优化已经完成模块展开的程序，不执行最终静态验证。
/// 供需要分别计量模块展开、编译与验证耗时的报告接口使用。
pub(crate) fn compile_program_expanded_unverified(
    expanded: &[Stmt],
    analysis: &Analysis,
) -> Result<Vec<AsmInstr>, LangError> {
    let mut c = Compiler::new(analysis);
    c.compile_program(expanded)?;
    Ok(optimize_asm(&c.instrs))
}

pub fn compile_program(program: &[Stmt], analysis: &Analysis) -> Result<Vec<AsmInstr>, LangError> {
    let expanded = crate::modules::expand_modules(program)?;
    let optimized = compile_program_expanded_unverified(&expanded, analysis)?;
    // 编译产物必须先通过静态验证，确保高层与汇编两条执行路径共享严格的栈/作用域约束。
    verify_asm(&optimized)?;
    Ok(optimized)
}

/// 常量折叠仅限小的精确值，使优化器在严格的
/// `VmConfig::max_value_bits` 预算下仍保持语义：
/// 不得静默计算并抹去一个原本会触发 VM 数值大小检查的
/// 中间结果。
const FOLD_MAX_BITS: usize = 64;

fn cmp_instr(op: CmpOp) -> AsmInstr {
    match op {
        CmpOp::Eq => AsmInstr::Eq,
        CmpOp::Ne => AsmInstr::Ne,
        CmpOp::Lt => AsmInstr::Lt,
        CmpOp::Le => AsmInstr::Le,
        CmpOp::Gt => AsmInstr::Gt,
        CmpOp::Ge => AsmInstr::Ge,
    }
}

fn cmp_kind_of(ins: &AsmInstr) -> Option<CmpKind> {
    match ins {
        AsmInstr::Eq => Some(CmpKind::Eq),
        AsmInstr::Ne => Some(CmpKind::Ne),
        AsmInstr::Lt => Some(CmpKind::Lt),
        AsmInstr::Le => Some(CmpKind::Le),
        AsmInstr::Gt => Some(CmpKind::Gt),
        AsmInstr::Ge => Some(CmpKind::Ge),
        _ => None,
    }
}

fn fold_unary_number(a: &Fraction, op: &AsmInstr) -> Option<Fraction> {
    if a.bit_len() > FOLD_MAX_BITS {
        return None;
    }
    let out = match op {
        AsmInstr::Neg => -a.clone(),
        AsmInstr::Abs => a.abs(),
        AsmInstr::Not => {
            if a.is_zero() {
                Fraction::one()
            } else {
                Fraction::zero()
            }
        }
        _ => return None,
    };
    if out.bit_len() <= FOLD_MAX_BITS {
        Some(out)
    } else {
        None
    }
}

fn fold_binary_number(a: &Fraction, b: &Fraction, op: &AsmInstr) -> Option<Fraction> {
    use std::cmp::Ordering;
    if a.bit_len() > FOLD_MAX_BITS || b.bit_len() > FOLD_MAX_BITS {
        return None;
    }
    // 幂运算先估算结果位长，避免在编译期计算注定超出折叠阈值的大幂。
    if matches!(op, AsmInstr::PowOp) {
        if let Some(exp) = b.to_i128_exact() {
            let width = a.bit_len().max(1);
            let mag = exp.unsigned_abs();
            if mag > 0 && (mag as usize).saturating_mul(width) > FOLD_MAX_BITS {
                return None;
            }
        }
    }
    let av = Value::Number(a.clone());
    let bv = Value::Number(b.clone());
    let result: Value = match op {
        AsmInstr::Add => ops::add_values(av, bv).ok()?,
        AsmInstr::Sub => ops::sub_values(av, bv).ok()?,
        AsmInstr::Mul => ops::mul_values(av, bv).ok()?,
        AsmInstr::Div => ops::div_values(av, bv).ok()?,
        AsmInstr::Mod => ops::mod_values(av, bv).ok()?,
        AsmInstr::PowOp => ops::pow_values(av, bv).ok()?,
        AsmInstr::Eq => Value::bool(av == bv),
        AsmInstr::Ne => Value::bool(av != bv),
        AsmInstr::Lt => {
            let ord = ops::order_values(&av, &bv).ok()?;
            Value::bool(ord == Ordering::Less)
        }
        AsmInstr::Le => {
            let ord = ops::order_values(&av, &bv).ok()?;
            Value::bool(ord != Ordering::Greater)
        }
        AsmInstr::Gt => {
            let ord = ops::order_values(&av, &bv).ok()?;
            Value::bool(ord == Ordering::Greater)
        }
        AsmInstr::Ge => {
            let ord = ops::order_values(&av, &bv).ok()?;
            Value::bool(ord != Ordering::Less)
        }
        AsmInstr::Min => {
            let ord = ops::order_values(&av, &bv).ok()?;
            if ord != Ordering::Greater { av } else { bv }
        }
        AsmInstr::Max => {
            let ord = ops::order_values(&av, &bv).ok()?;
            if ord != Ordering::Less { av } else { bv }
        }
        AsmInstr::And => {
            Value::bool(!a.is_zero() && !b.is_zero())
        }
        AsmInstr::Or => {
            Value::bool(!a.is_zero() || !b.is_zero())
        }
        _ => return None,
    };
    match result {
        Value::Number(n) if n.bit_len() <= FOLD_MAX_BITS => Some(n),
        _ => None,
    }
}

/// 保持语义的 Luck-ASM 窥孔优化器。
///
/// 折叠无副作用的数值常量（一元/二元算术、
/// 比较、逻辑非/与/或），并删除目标为紧邻下一条
/// 标签的跳转。它绝不重排、合并或删除场控制、
/// 相位操作、调用或 I/O。会在运行时出错的运算
/// （例如除零或巨大幂）保持原样，
/// 以便 VM 给出完全相同的错误。
pub fn optimize_asm(instrs: &[AsmInstr]) -> Vec<AsmInstr> {
    let mut current = instrs.to_vec();
    loop {
        let mut out: Vec<AsmInstr> = Vec::with_capacity(current.len());
        let mut changed = false;
        let mut i = 0usize;
        while i < current.len() {
            // 局部边界表拆包配对：LOAD_LOCAL2+BUILTIN2 / INDEX_GET_IMM+STORE_LOCAL /
            // INDEX_GET_IMM+APPEND_LOCAL / LOAD_LOCAL+APPEND_LOCAL
            if i + 1 < current.len() {
                let pair = match (&current[i], &current[i + 1]) {
                    (AsmInstr::LoadLocalPair(a, b), AsmInstr::Builtin(bn, 2)) => {
                        Some(AsmInstr::Builtin2Local {
                            builtin: bn.clone(),
                            a: a.clone(),
                            b: b.clone(),
                        })
                    }
                    (AsmInstr::IndexLocalImm(src, imm), AsmInstr::StoreLocal(dst)) => {
                        Some(AsmInstr::IndexLocalImmStore {
                            src: src.clone(),
                            imm: imm.clone(),
                            dst: dst.clone(),
                        })
                    }
                    (AsmInstr::IndexLocalImm(src, imm), AsmInstr::AppendLocal(dst)) => {
                        Some(AsmInstr::AppendLocalIndexImm {
                            dst: dst.clone(),
                            src: src.clone(),
                            imm: imm.clone(),
                        })
                    }
                    (AsmInstr::LoadLocal(src), AsmInstr::AppendLocal(dst)) => {
                        Some(AsmInstr::AppendLocalLocal {
                            dst: dst.clone(),
                            src: src.clone(),
                        })
                    }
                    _ => None,
                };
                if let Some(fused) = pair {
                    out.push(fused);
                    i += 2;
                    changed = true;
                    continue;
                }
            }
            // 比较+条件跳转融合：CMP_* 后紧跟 JZ/JNZ → 单个条件跳转超级指令
            if i + 1 < current.len() {
                let jump_info = match &current[i + 1] {
                    AsmInstr::Jz(t) => Some((false, t.clone())),
                    AsmInstr::Jnz(t) => Some((true, t.clone())),
                    _ => None,
                };
                if let Some((jt, target)) = jump_info {
                    let fused = match &current[i] {
                        AsmInstr::CmpLocal(n, k, imm) => Some(AsmInstr::CmpLocalJump {
                            name: n.clone(),
                            kind: *k,
                            imm: imm.clone(),
                            jump_if_true: jt,
                            target,
                        }),
                        AsmInstr::CmpGlobal(n, k, imm) => Some(AsmInstr::CmpGlobalJump {
                            name: n.clone(),
                            kind: *k,
                            imm: imm.clone(),
                            jump_if_true: jt,
                            target,
                        }),
                        AsmInstr::CmpLocalLocal(a, k, b) => Some(AsmInstr::CmpLocalLocalJump {
                            a: a.clone(),
                            kind: *k,
                            b: b.clone(),
                            jump_if_true: jt,
                            target,
                        }),
                        AsmInstr::CmpLocalLen(a, k, b) => Some(AsmInstr::CmpLocalLenJump {
                            a: a.clone(),
                            kind: *k,
                            b: b.clone(),
                            jump_if_true: jt,
                            target,
                        }),
                        AsmInstr::CmpGlobalLen { a, kind: k, b } => Some(AsmInstr::CmpGlobalLenJump {
                            a: a.clone(),
                            kind: *k,
                            b: b.clone(),
                            jump_if_true: jt,
                            target,
                        }),
                        AsmInstr::CmpLocalGlobalLen { a, kind: k, b } => Some(AsmInstr::CmpLocalGlobalLenJump {
                            a: a.clone(),
                            kind: *k,
                            b: b.clone(),
                            jump_if_true: jt,
                            target,
                        }),
                        AsmInstr::LocalEqStr(n, lit) => Some(AsmInstr::LocalEqStrJump {
                            name: n.clone(),
                            lit: lit.clone(),
                            jump_if_true: jt,
                            target,
                        }),
                        AsmInstr::EqStr(lit) => Some(AsmInstr::EqStrJump {
                            lit: lit.clone(),
                            jump_if_true: jt,
                            target,
                        }),
                        _ => None,
                    };
                    if let Some(ins) = fused {
                        out.push(ins);
                        i += 2;
                        changed = true;
                        continue;
                    }
                }
                // len(local)>0; JZ/JNZ -> LOCAL_LEN_NONZERO_J
                if i + 3 < current.len() {
                    let jinfo = match &current[i + 3] {
                        AsmInstr::Jz(t) => Some((false, t.clone())),
                        AsmInstr::Jnz(t) => Some((true, t.clone())),
                        _ => None,
                    };
                    if let Some((jnz, target)) = jinfo {
                        if let (AsmInstr::LocalLen(name), AsmInstr::Push(imm), cop) =
                            (&current[i], &current[i + 1], &current[i + 2])
                        {
                            if imm.is_zero() && cmp_kind_of(cop) == Some(CmpKind::Gt) {
                                out.push(AsmInstr::LocalLenNonzeroJump {
                                    name: name.clone(),
                                    jump_if_nonzero: jnz,
                                    target,
                                });
                                i += 4;
                                changed = true;
                                continue;
                            }
                        }
                    }
                }
                // STORE_LOCAL x; LOCAL_J*_EQ x ... -> STORE_LOCAL_J* x ...
                if let (AsmInstr::StoreLocal(x), AsmInstr::CmpLocalJump { name, kind, imm, jump_if_true, target }) =
                    (&current[i], &current[i + 1])
                {
                    if x == name {
                        out.push(AsmInstr::StoreLocalCmpJump {
                            name: x.clone(),
                            kind: *kind,
                            imm: imm.clone(),
                            jump_if_true: *jump_if_true,
                            target: target.clone(),
                        });
                        i += 2;
                        changed = true;
                        continue;
                    }
                }
                if let (AsmInstr::StoreLocal(x), AsmInstr::LocalEqStrJump { name, lit, jump_if_true, target }) =
                    (&current[i], &current[i + 1])
                {
                    if x == name {
                        out.push(AsmInstr::StoreLocalEqStrJump {
                            name: x.clone(),
                            lit: lit.clone(),
                            jump_if_true: *jump_if_true,
                            target: target.clone(),
                        });
                        i += 2;
                        changed = true;
                        continue;
                    }
                }
                // INDEX_GG tbl idx; STORE_LOCAL_EQ_STR_J name ... -> 单条
                if let (
                    AsmInstr::IndexGlobalGlobal(t, ix),
                    AsmInstr::StoreLocalEqStrJump { name, lit, jump_if_true, target },
                ) = (&current[i], &current[i + 1])
                {
                    out.push(AsmInstr::IndexGlobalStoreEqStrJump {
                        table: t.clone(),
                        index: ix.clone(),
                        name: name.clone(),
                        lit: lit.clone(),
                        jump_if_true: *jump_if_true,
                        target: target.clone(),
                    });
                    i += 2;
                    changed = true;
                    continue;
                }
                // CHAR_CLASS_AT s i; STORE_LOCAL_J name ... -> 单条
                if let (
                    AsmInstr::CharClassAt(a, b),
                    AsmInstr::StoreLocalCmpJump { name, kind, imm, jump_if_true, target },
                ) = (&current[i], &current[i + 1])
                {
                    out.push(AsmInstr::CharClassStoreCmpJump {
                        s: a.clone(),
                        i: b.clone(),
                        name: name.clone(),
                        kind: *kind,
                        imm: imm.clone(),
                        jump_if_true: *jump_if_true,
                        target: target.clone(),
                    });
                    i += 2;
                    changed = true;
                    continue;
                }
                // JMP 到紧接的 LABEL：删除多余跳转
                if let (AsmInstr::Jmp(l1), AsmInstr::Label(l2)) = (&current[i], &current[i + 1]) {
                    if l1 == l2 {
                        i += 1;
                        changed = true;
                        continue;
                    }
                }
                // 索引 + 字符串比较跳转：INDEX_GG tbl idx; EQ_STR_J* lit target
                if let (
                    AsmInstr::IndexGlobalGlobal(t, ix),
                    AsmInstr::EqStrJump { lit, jump_if_true, target },
                ) = (&current[i], &current[i + 1])
                {
                    out.push(AsmInstr::IndexGlobalEqStrJump {
                        table: t.clone(),
                        index: ix.clone(),
                        lit: lit.clone(),
                        jump_if_true: *jump_if_true,
                        target: target.clone(),
                    });
                    i += 2;
                    changed = true;
                    continue;
                }
                // 常量增量：PUSH k; ADD_GLOBAL/LOCAL x → ADD_*_IMM x k
                if let (AsmInstr::Push(imm), AsmInstr::AddGlobal(name)) =
                    (&current[i], &current[i + 1])
                {
                    out.push(AsmInstr::AddGlobalImm(name.clone(), (*imm).clone()));
                    i += 2;
                    changed = true;
                    continue;
                }
                if let (AsmInstr::Push(imm), AsmInstr::AddLocal(name)) =
                    (&current[i], &current[i + 1])
                {
                    out.push(AsmInstr::AddLocalImm(name.clone(), (*imm).clone()));
                    i += 2;
                    changed = true;
                    continue;
                }
            }
            // 超级指令合并：语义等价的 2~4 条指令 → 1 条，减少动态指令数与 dispatch。
            if i + 3 < current.len() {
                if let (
                    AsmInstr::LoadLocal(a),
                    AsmInstr::LoadLocal(b),
                    AsmInstr::Builtin(bname, 1),
                    cop,
                ) = (&current[i], &current[i + 1], &current[i + 2], &current[i + 3])
                {
                    if bname == "len" {
                        if let Some(kind) = cmp_kind_of(cop) {
                            out.push(AsmInstr::CmpLocalLen(a.clone(), kind, b.clone()));
                            i += 4;
                            changed = true;
                            continue;
                        }
                    }
                }
            }
            if i + 2 < current.len() {
                if let (AsmInstr::LoadLocal(a), AsmInstr::LoadLocal(b), AsmInstr::Builtin(bn, 2)) =
                    (&current[i], &current[i + 1], &current[i + 2])
                {
                    if bn == "char_class_at" {
                        out.push(AsmInstr::CharClassAt(a.clone(), b.clone()));
                        i += 3;
                        changed = true;
                        continue;
                    }
                }
                if i + 3 < current.len() {
                    if let (
                        AsmInstr::LoadGlobal(a),
                        AsmInstr::LoadGlobal(b),
                        AsmInstr::Builtin(bn, 1),
                        cop,
                    ) = (&current[i], &current[i + 1], &current[i + 2], &current[i + 3])
                    {
                        if bn == "len" {
                            if let Some(kind) = cmp_kind_of(cop) {
                                out.push(AsmInstr::CmpGlobalLen {
                                    a: a.clone(),
                                    kind,
                                    b: b.clone(),
                                });
                                i += 4;
                                changed = true;
                                continue;
                            }
                        }
                    }
                    if let (
                        AsmInstr::LoadLocal(a),
                        AsmInstr::LoadGlobal(b),
                        AsmInstr::Builtin(bn, 1),
                        cop,
                    ) = (&current[i], &current[i + 1], &current[i + 2], &current[i + 3])
                    {
                        if bn == "len" {
                            if let Some(kind) = cmp_kind_of(cop) {
                                out.push(AsmInstr::CmpLocalGlobalLen {
                                    a: a.clone(),
                                    kind,
                                    b: b.clone(),
                                });
                                i += 4;
                                changed = true;
                                continue;
                            }
                        }
                    }
                    if let (
                        AsmInstr::LoadLocal(a),
                        AsmInstr::LoadLocal(b),
                        AsmInstr::PushString(lit),
                        AsmInstr::Builtin(bn, 3),
                    ) = (&current[i], &current[i + 1], &current[i + 2], &current[i + 3])
                    {
                        if bn == "scan_span" || bn == "scan_until" {
                            out.push(AsmInstr::ScanLocalLit {
                                until: bn == "scan_until",
                                s: a.clone(),
                                i: b.clone(),
                                charset: lit.clone(),
                            });
                            i += 4;
                            changed = true;
                            continue;
                        }
                    }
                }
                if let (
                    AsmInstr::LoadLocalPair(a, b),
                    AsmInstr::PushString(lit),
                    AsmInstr::Builtin(bn, 3),
                ) = (&current[i], &current[i + 1], &current[i + 2])
                {
                    if bn == "scan_span" || bn == "scan_until" {
                        out.push(AsmInstr::ScanLocalLit {
                            until: bn == "scan_until",
                            s: a.clone(),
                            i: b.clone(),
                            charset: lit.clone(),
                        });
                        i += 3;
                        changed = true;
                        continue;
                    }
                }
                let (a, b, c) = (&current[i], &current[i + 1], &current[i + 2]);
                if matches!(c, AsmInstr::IndexGet) {
                    let fused = match (a, b) {
                        (AsmInstr::LoadLocal(x), AsmInstr::Push(imm)) => {
                            Some(AsmInstr::IndexLocalImm(x.clone(), imm.clone()))
                        }
                        (AsmInstr::LoadLocal(x), AsmInstr::LoadLocal(y)) => {
                            Some(AsmInstr::IndexLocalLocal(x.clone(), y.clone()))
                        }
                        (AsmInstr::LoadGlobal(x), AsmInstr::LoadGlobal(y)) => {
                            Some(AsmInstr::IndexGlobalGlobal(x.clone(), y.clone()))
                        }
                        (AsmInstr::LoadLocal(x), AsmInstr::LoadGlobal(y)) => {
                            Some(AsmInstr::IndexLocalGlobal(x.clone(), y.clone()))
                        }
                        (AsmInstr::LoadGlobal(x), AsmInstr::LoadLocal(y)) => {
                            Some(AsmInstr::IndexGlobalLocal(x.clone(), y.clone()))
                        }
                        _ => None,
                    };
                    if let Some(ins) = fused {
                        out.push(ins);
                        i += 3;
                        changed = true;
                        continue;
                    }
                }
            }
            if i + 1 < current.len() {
                if let (AsmInstr::LoadLocal(a), AsmInstr::Builtin(bname, 1)) =
                    (&current[i], &current[i + 1])
                {
                    if bname == "len" {
                        out.push(AsmInstr::LocalLen(a.clone()));
                        i += 2;
                        changed = true;
                        continue;
                    }
                }
            }
            if i + 2 < current.len() {
                if let (AsmInstr::LoadLocal(a), AsmInstr::LoadLocal(b), cop) =
                    (&current[i], &current[i + 1], &current[i + 2])
                {
                    if let Some(kind) = cmp_kind_of(cop) {
                        out.push(AsmInstr::CmpLocalLocal(a.clone(), kind, b.clone()));
                        i += 3;
                        changed = true;
                        continue;
                    }
                }
                let triple = (&current[i], &current[i + 1], &current[i + 2]);
                if let (AsmInstr::LoadLocal(n), AsmInstr::Push(k), op) = triple {
                    if let Some(kind) = cmp_kind_of(op) {
                        out.push(AsmInstr::CmpLocal(n.clone(), kind, k.clone()));
                        i += 3;
                        changed = true;
                        continue;
                    }
                }
                if let (AsmInstr::LoadGlobal(n), AsmInstr::Push(k), op) = triple {
                    if let Some(kind) = cmp_kind_of(op) {
                        out.push(AsmInstr::CmpGlobal(n.clone(), kind, k.clone()));
                        i += 3;
                        changed = true;
                        continue;
                    }
                }
                if let (AsmInstr::LoadLocal(n), AsmInstr::PushString(t), AsmInstr::Eq) = triple {
                    out.push(AsmInstr::LocalEqStr(n.clone(), t.clone()));
                    i += 3;
                    changed = true;
                    continue;
                }
                if let (AsmInstr::LoadGlobal(n), AsmInstr::PushString(t), AsmInstr::Eq) = triple {
                    out.push(AsmInstr::GlobalEqStr(n.clone(), t.clone()));
                    i += 3;
                    changed = true;
                    continue;
                }
            }
            if i + 1 < current.len() {
                if let (AsmInstr::PushString(t), AsmInstr::Eq) = (&current[i], &current[i + 1]) {
                    out.push(AsmInstr::EqStr(t.clone()));
                    i += 2;
                    changed = true;
                    continue;
                }
            }
            if i + 2 < current.len() {
                if let (AsmInstr::Push(a), AsmInstr::Push(b), op) =
                    (&current[i], &current[i + 1], &current[i + 2])
                {
                    if let Some(result) = fold_binary_number(a, b, op) {
                        out.push(AsmInstr::Push(result));
                        i += 3;
                        changed = true;
                        continue;
                    }
                }
            }
            if i + 1 < current.len() {
                if let (AsmInstr::Push(a), op) = (&current[i], &current[i + 1]) {
                    if let Some(result) = fold_unary_number(a, op) {
                        out.push(AsmInstr::Push(result));
                        i += 2;
                        changed = true;
                        continue;
                    }
                }
                if let (AsmInstr::Jmp(target), AsmInstr::Label(label)) =
                    (&current[i], &current[i + 1])
                {
                    if target == label {
                        i += 1;
                        changed = true;
                        continue;
                    }
                }
                // 小常量的真假可静态确定；限制位长以保留大常数触发的运行时
                // `max_value_bits` 检查，避免优化掩盖资源限制错误。
                if let (AsmInstr::Push(a), AsmInstr::Jz(target)) =
                    (&current[i], &current[i + 1])
                {
                    if a.bit_len() <= FOLD_MAX_BITS {
                        if a.is_zero() {
                            out.push(AsmInstr::Jmp(target.clone()));
                        }
                        i += 2;
                        changed = true;
                        continue;
                    }
                }
                if let (AsmInstr::Push(a), AsmInstr::Jnz(target)) =
                    (&current[i], &current[i + 1])
                {
                    if a.bit_len() <= FOLD_MAX_BITS {
                        if !a.is_zero() {
                            out.push(AsmInstr::Jmp(target.clone()));
                        }
                        i += 2;
                        changed = true;
                        continue;
                    }
                }
            }
            if i + 1 < current.len() {
                if let (AsmInstr::LoadLocal(a), AsmInstr::LoadLocal(b)) =
                    (&current[i], &current[i + 1])
                {
                    out.push(AsmInstr::LoadLocalPair(a.clone(), b.clone()));
                    i += 2;
                    changed = true;
                    continue;
                }
            }
            out.push(current[i].clone());
            i += 1;
        }
        if !changed {
            return crate::holo::holographic_tail_merge(&out);
        }
        current = out;
    }
}

// ───────────────────────────── 汇编器 ─────────────────────────────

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
                        'r' => s.push('\r'),
                        '0' => s.push('\0'),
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


fn is_asm_ident(s: &str) -> bool {
    !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '$'))
}

/// 将栈深度状态加入控制流工作表，并检查合流点深度是否一致。
fn enqueue_stack_state(
    pc: usize,
    depth: Option<usize>,
    states: &mut BTreeMap<usize, Option<usize>>,
    queue: &mut std::collections::VecDeque<(usize, Option<usize>)>,
) -> Result<(), LangError> {
    match states.get(&pc) {
        None => {
            states.insert(pc, depth);
            queue.push_back((pc, depth));
            Ok(())
        }
        Some(existing) => {
            let old = *existing;
            if old == depth {
                return Ok(());
            }
            match (old, depth) {
                (Some(a), Some(b)) => Err(LangError::new(format!(
                    "assembly verification: instruction {pc}: inconsistent stack depth across control-flow paths ({a} vs {b})"
                ))),
                (None, _) => Ok(()),
                (Some(_), None) => {
                    states.insert(pc, None);
                    queue.push_back((pc, None));
                    Ok(())
                }
            }
        }
    }
}

/// 检查栈中至少有 `need` 个值，并在已知深度时返回弹出后的深度。
fn stack_need(
    depth: Option<usize>,
    need: usize,
    pc: usize,
    what: &str,
) -> Result<Option<usize>, LangError> {
    match depth {
        Some(d) if d < need => Err(LangError::new(format!(
            "assembly verification: instruction {pc}: stack underflow: {what} requires {need} value(s), stack depth is {d}"
        ))),
        Some(d) => Ok(Some(d - need)),
        None => Ok(None),
    }
}

/// 在可能未知的栈深度上压入若干结果。
fn stack_push(depth: Option<usize>, pushes: usize) -> Option<usize> {
    depth.map(|d| d.saturating_add(pushes))
}

/// 检查控制流目标未离开当前函数定义区间。
fn check_stack_target(
    pc: usize,
    target: usize,
    function: Option<(&str, usize, usize)>,
) -> Result<(), LangError> {
    if let Some((name, lo, hi)) = function {
        if target < lo || target >= hi {
            return Err(LangError::new(format!(
                "assembly verification: instruction {pc}: control flow leaves function {name:?}"
            )));
        }
    }
    Ok(())
}

/// 返回非控制流、非动态维数指令的固定栈效果 `(弹出数, 压入数)`。
pub(crate) fn fixed_stack_effect(ins: &AsmInstr) -> Option<(usize, usize)> {
    use AsmInstr::*;
    Some(match ins {
        Field(..) | Region(..) | Snapshot(..) | Mu(..) | Kappa(..) | Flatten(..)
        | Update(..) | Func(..) | Label(..) | PrintField(..) | AssertField(..)
        | AddGlobalImm(..) | AddLocalImm(..) => (0, 0),
        LoadLocalPair(..) => (0, 2),
        Push(..) | PushString(..) | LoadField(..) | LoadGlobal(..) | LoadLocal(..)
        | PushMu(..) | PushMassFactor(..) | PushRci(..) | PushEnergy(..)
        | PushProgress(..) | PushCost | PushSteps | PushKappa => (0, 1),
        MakeArray(n) => (*n, 1),
        MakeStruct(_, keys) => (keys.len(), 1),
        IndexGet | PhaseAlong => (2, 1),
        SetField(..) | StoreGlobal(..) | StoreLocal(..) | Print | PrintNamed(..)
        | AssertTrue | AddGlobal(..) | AddLocal(..) | AppendGlobal(..) | AppendLocal(..) => (1, 0),
        CmpLocal(..) | CmpGlobal(..) | LocalEqStr(..) | GlobalEqStr(..) => (0, 1),
        CmpLocalLocal(..) | CmpLocalLen(..) | CmpGlobalLen { .. } | CmpLocalGlobalLen { .. } | LocalLen(..) | IndexLocalImm(..) | Builtin2Local { .. } | CharClassAt(..) | ScanLocalLit { .. } => (0, 1),
        CmpLocalJump { .. } | CmpGlobalJump { .. } | CmpLocalLocalJump { .. }
        | CmpLocalLenJump { .. } | CmpGlobalLenJump { .. } | CmpLocalGlobalLenJump { .. } | LocalEqStrJump { .. } => (0, 0),
        StoreLocalCmpJump { .. } | StoreLocalEqStrJump { .. } => (1, 0),
        IndexGlobalStoreEqStrJump { .. } | CharClassStoreCmpJump { .. } | LocalLenNonzeroJump { .. } | IndexLocalImmStore { .. } | AppendLocalLocal { .. } | AppendLocalIndexImm { .. } => (0, 0),
        EqStrJump { .. } => (1, 0),
        IndexGlobalEqStrJump { .. } => (0, 0),
        IndexLocalLocal(..) | IndexGlobalGlobal(..) | IndexLocalGlobal(..)
        | IndexGlobalLocal(..) => (0, 1),
        EqStr(..) => (1, 1),
        Builtin(_, argc) => (*argc, 1),
        Neg | Abs | Sqrt | Sin | Cos | Tan | Asin | Acos | Atan | Sinh | Cosh | Tanh
        | Atanh | Exp | Ln | Ceil | Round | Sign | Conj | Re | Im | Arg | NormSq
        | CisTurns | SpinorU | GordonXX | Closure | SpinorSign | Threshold | Floor
        | ChargeFlux | WilsonLoop | PhaseCanon | PhaseWinding | PhaseOrder | PhaseConj
        | PhaseMajorana | Not => (1, 1),
        Add | Sub | Mul | Div | Mod | PowOp | Min | Max | Atan2 | Complex | Polar
        | Gamma | Rapidity | GordonTx | GordonDet | Norm2 | Pass3 | Capacity | GordonTT
        | MinDepth | Pow | Hypercharge | WeakCharge | PhaseDiff | PhaseQuantized | FlavorOsc
        | And | Or | Eq | Ne | Lt | Le | Gt | Ge => (2, 1),
        NewtonianPhi | EscapeVelocity | OrbitalVelocity | SchwarzschildRadius | Norm3
        | ProperTime | FlowDeviation | DefectMu | FreqDepth | ColorSinglet | ColorTriality
        | TidalGradient => (3, 1),
        Dot2 | Dist2 | Cross2 | GramDet2 | LorentzT | LorentzX | Det2 | HoloOk
        | EnergyMin | GordonProperTime | Rank2MassSq => (4, 1),
        MinkowskiDot1 | GeodesicInterval | MinEnergyBudget => (5, 1),
        Dot3 | Dist3 | CrossX | CrossY | CrossZ => (6, 1),
        LorentzPower => (7, 1),
        Det3 | MinkowskiDot4 => (9, 1),
        LorentzForce => (10, 1),
        Det4 => (16, 1),
        Jmp(..) | Jz(..) | Jnz(..) | Call(..) | Ret | Halt | DetN | DotN => return None,
    })
}

/// 对入口可达控制流进行栈深度和函数边界检查。
///
/// `function` 为 `None` 时分析主程序入口；为 `Some((名称, 起, 止))`
/// 时分析函数体，要求所有路径以单个返回值 `RET` 结束，且不离开函数区间。
/// `DET_N`/`DOT_N` 的额外弹出数量依赖运行时维数，遇到后保守标记为未知深度，
/// 其精确栈检查仍由 VM 执行。
fn analyze_stack(
    instrs: &[AsmInstr],
    labels: &BTreeMap<String, usize>,
    entry: usize,
    function: Option<(&str, usize, usize)>,
) -> Result<(), LangError> {
    if entry >= instrs.len() {
        if function.is_some() {
            return Err(LangError::new(
                "assembly verification: function entry lies outside program".to_string(),
            ));
        }
        return Ok(());
    }
    if let Some((_, lo, hi)) = function {
        if entry < lo || entry >= hi {
            return Err(LangError::new(
                "assembly verification: function entry lies outside its FUNC definition".to_string(),
            ));
        }
    }
    let mut states: BTreeMap<usize, Option<usize>> = BTreeMap::new();
    let mut queue = std::collections::VecDeque::new();
    states.insert(entry, Some(0));
    queue.push_back((entry, Some(0)));

    while let Some((pc, depth)) = queue.pop_front() {
        if pc >= instrs.len() {
            if function.is_some() {
                return Err(LangError::new(format!(
                    "assembly verification: instruction {pc}: function falls off end without RET"
                )));
            }
            continue;
        }
        let ins = &instrs[pc];
        if function.is_none() {
            if let AsmInstr::Func(name, _) = ins {
                return Err(LangError::new(format!(
                    "assembly verification: instruction {pc}: main control flow enters function definition {name:?} (expected HALT before functions)"
                )));
            }
        }
        let mut fallthrough: Option<Option<usize>> = None;
        match ins {
            AsmInstr::Jmp(label) => {
                let target = *labels.get(label).ok_or_else(|| {
                    LangError::new(format!(
                        "assembly verification: instruction {pc}: jump to unknown label {label:?}"
                    ))
                })?;
                check_stack_target(pc, target, function)?;
                enqueue_stack_state(target, depth, &mut states, &mut queue)?;
            }
            AsmInstr::Jz(label) | AsmInstr::Jnz(label) => {
                let after = stack_need(depth, 1, pc, "conditional jump")?;
                let target = *labels.get(label).ok_or_else(|| {
                    LangError::new(format!(
                        "assembly verification: instruction {pc}: jump to unknown label {label:?}"
                    ))
                })?;
                check_stack_target(pc, target, function)?;
                enqueue_stack_state(target, after, &mut states, &mut queue)?;
                fallthrough = Some(after);
            }
            AsmInstr::CmpLocalJump { target, .. }
            | AsmInstr::CmpGlobalJump { target, .. }
            | AsmInstr::CmpLocalLocalJump { target, .. }
            | AsmInstr::CmpLocalLenJump { target, .. }
            | AsmInstr::CmpGlobalLenJump { target, .. }
            | AsmInstr::CmpLocalGlobalLenJump { target, .. }
            | AsmInstr::LocalEqStrJump { target, .. }
            | AsmInstr::IndexGlobalEqStrJump { target, .. }
            | AsmInstr::IndexGlobalStoreEqStrJump { target, .. }
            | AsmInstr::CharClassStoreCmpJump { target, .. }
            | AsmInstr::LocalLenNonzeroJump { target, .. } => {
                let target = *labels.get(target).ok_or_else(|| {
                    LangError::new(format!(
                        "assembly verification: instruction {pc}: jump to unknown label {target:?}"
                    ))
                })?;
                check_stack_target(pc, target, function)?;
                enqueue_stack_state(target, depth, &mut states, &mut queue)?;
                fallthrough = Some(depth);
            }
            AsmInstr::StoreLocalCmpJump { target, .. }
            | AsmInstr::StoreLocalEqStrJump { target, .. } => {
                let after = stack_need(depth, 1, pc, "STORE_LOCAL_J")?;
                let target = *labels.get(target).ok_or_else(|| {
                    LangError::new(format!(
                        "assembly verification: instruction {pc}: jump to unknown label {target:?}"
                    ))
                })?;
                check_stack_target(pc, target, function)?;
                enqueue_stack_state(target, after, &mut states, &mut queue)?;
                fallthrough = Some(after);
            }
            AsmInstr::EqStrJump { target, .. } => {
                let after = stack_need(depth, 1, pc, "EQ_STR_J")?;
                let target = *labels.get(target).ok_or_else(|| {
                    LangError::new(format!(
                        "assembly verification: instruction {pc}: jump to unknown label {target:?}"
                    ))
                })?;
                check_stack_target(pc, target, function)?;
                enqueue_stack_state(target, after, &mut states, &mut queue)?;
                fallthrough = Some(after);
            }
            AsmInstr::Call(_, argc) => {
                let after = stack_need(depth, *argc, pc, "CALL")?;
                fallthrough = Some(stack_push(after, 1));
            }
            AsmInstr::Ret => {
                if function.is_none() {
                    return Err(LangError::new(format!(
                        "assembly verification: instruction {pc}: RET outside function"
                    )));
                }
                match depth {
                    Some(1) => {}
                    Some(d) => {
                        return Err(LangError::new(format!(
                            "assembly verification: instruction {pc}: RET requires exactly one return value on the stack (depth {d})"
                        )));
                    }
                    None => {}
                }
            }
            AsmInstr::Halt => {
                if let Some((name, _, _)) = function {
                    return Err(LangError::new(format!(
                        "assembly verification: instruction {pc}: HALT inside function {name:?}; use RET"
                    )));
                }
                match depth {
                    Some(0) => {}
                    Some(d) => {
                        return Err(LangError::new(format!(
                            "assembly verification: instruction {pc}: HALT requires empty stack (depth {d})"
                        )));
                    }
                    None => {}
                }
            }
            AsmInstr::DetN | AsmInstr::DotN => {
                let _ = stack_need(depth, 1, pc, "DET_N/DOT_N dimension")?;
                // 维数决定额外弹出数量；静态分析保守降级为未知深度。
                fallthrough = Some(None);
            }
            other => match fixed_stack_effect(other) {
                Some((pops, pushes)) => {
                    let after_pop = stack_need(depth, pops, pc, "instruction")?;
                    fallthrough = Some(stack_push(after_pop, pushes));
                }
                None => {
                    return Err(LangError::new(format!(
                        "assembly verification: instruction {pc}: unclassified stack effect"
                    )));
                }
            },
        }
        if let Some(next_depth) = fallthrough {
            let target = pc + 1;
            check_stack_target(pc, target, function)?;
            if target < instrs.len() {
                enqueue_stack_state(target, next_depth, &mut states, &mut queue)?;
            } else if function.is_some() {
                return Err(LangError::new(format!(
                    "assembly verification: instruction {pc}: function falls off end without RET"
                )));
            }
        }
    }
    Ok(())
}

/// 在执行前静态验证 Luck-ASM 程序。
///
/// 检查标签/函数唯一性与目标、函数参数个数、调用参数个数、内建
/// 名称与固定参数个数、字段/区域/快照/μ 引用、字段长度
/// 一致性、区域边界、全局/局部变量作用域，以及控制流上的
/// 栈深度与函数返回纪律。诸如 `DET_N`/`DOT_N` 等动态尺寸
/// 指令的精确额外弹出数量仍由 VM 在运行时检查。
#[derive(Clone, Debug, Default)]
pub struct AsmReport {
    pub instructions: usize,
    pub labels: usize,
    pub functions: usize,
    pub builtins: Vec<String>,
}

pub fn verify_asm(instrs: &[AsmInstr]) -> Result<AsmReport, LangError> {
    let verr = |pc: usize, msg: String| LangError::new(format!("assembly verification: instruction {pc}: {msg}"));
    let mut labels: BTreeMap<String, usize> = BTreeMap::new();
    let mut funcs: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut fields: BTreeMap<String, usize> = BTreeMap::new();
    let mut regions: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    let mut snapshots: BTreeSet<String> = BTreeSet::new();
    let mut mus: BTreeSet<String> = BTreeSet::new();
    let mut builtins: BTreeSet<String> = BTreeSet::new();
    let mut seen_kappa = false;

    for (pc, ins) in instrs.iter().enumerate() {
        match ins {
            AsmInstr::Label(name) => {
                if !is_asm_ident(name) {
                    return Err(verr(pc, format!("invalid label name {name:?}")));
                }
                if labels.insert(name.clone(), pc).is_some() {
                    return Err(verr(pc, format!("duplicate label {name:?}")));
                }
            }
            AsmInstr::Func(name, params) => {
                if !is_asm_ident(name) {
                    return Err(verr(pc, format!("invalid function name {name:?}")));
                }
                let mut seen = BTreeSet::new();
                for p in params {
                    if !seen.insert(p.clone()) {
                        return Err(verr(pc, format!("duplicate parameter {p:?} in function {name:?}")));
                    }
                }
                if funcs.insert(name.clone(), params.clone()).is_some() {
                    return Err(verr(pc, format!("duplicate function {name:?}")));
                }
            }
            AsmInstr::Field(name, values) => {
                if values.is_empty() {
                    return Err(verr(pc, format!("field {name:?} must be non-empty")));
                }
                if let Some((other, len)) = fields.iter().next() {
                    if *len != values.len() {
                        return Err(verr(pc, format!(
                            "field {name:?} has length {}, expected {} (same as field {other:?})",
                            values.len(), len
                        )));
                    }
                }
                if fields.insert(name.clone(), values.len()).is_some() {
                    return Err(verr(pc, format!("duplicate field {name:?}")));
                }
            }
            AsmInstr::Region(name, indices) => {
                if indices.is_empty() {
                    return Err(verr(pc, format!("region {name:?} must be non-empty")));
                }
                if regions.insert(name.clone(), indices.clone()).is_some() {
                    return Err(verr(pc, format!("duplicate region {name:?}")));
                }
            }
            AsmInstr::Snapshot(name, source) => {
                if snapshots.contains(name) {
                    return Err(verr(pc, format!("duplicate snapshot {name:?}")));
                }
                snapshots.insert(name.clone());
                if !fields.contains_key(source) {
                    return Err(verr(pc, format!("snapshot {name:?} references unknown field {source:?}")));
                }
            }
            AsmInstr::Mu(name, _) => {
                if !mus.insert(name.clone()) {
                    return Err(verr(pc, format!("duplicate mu state {name:?}")));
                }
            }
            AsmInstr::Kappa(v) => {
                if *v <= Fraction::zero() {
                    return Err(verr(pc, "kappa must be > 0".to_string()));
                }
                if seen_kappa {
                    return Err(verr(pc, "duplicate kappa declaration".to_string()));
                }
                seen_kappa = true;
            }
            _ => {}
        }
    }

    if let Some((_, &field_len)) = fields.iter().next() {
        for (name, indices) in &regions {
            if let Some(bad) = indices.iter().copied().find(|i| *i >= field_len) {
                return Err(LangError::new(format!(
                    "assembly verification: region {name:?} index {bad} outside 0..{}",
                    field_len - 1
                )));
            }
        }
    }

    let check_field = |pc: usize, name: &Option<String>, context: &str| -> Result<(), LangError> {
        let fname = name.as_deref().unwrap_or("flow");
        if !fields.contains_key(fname) {
            return Err(verr(pc, format!("{context} references unknown field {fname:?}")));
        }
        Ok(())
    };

    for (pc, ins) in instrs.iter().enumerate() {
        match ins {
            AsmInstr::Jmp(label) | AsmInstr::Jz(label) | AsmInstr::Jnz(label) => {
                if !labels.contains_key(label) {
                    return Err(verr(pc, format!("jump to unknown label {label:?}")));
                }
            }
            AsmInstr::CmpLocalJump { target, .. }
            | AsmInstr::CmpGlobalJump { target, .. }
            | AsmInstr::CmpLocalLocalJump { target, .. }
            | AsmInstr::CmpLocalLenJump { target, .. }
            | AsmInstr::CmpGlobalLenJump { target, .. }
            | AsmInstr::CmpLocalGlobalLenJump { target, .. }
            | AsmInstr::LocalEqStrJump { target, .. }
            | AsmInstr::EqStrJump { target, .. }
            | AsmInstr::IndexGlobalEqStrJump { target, .. }
            | AsmInstr::IndexGlobalStoreEqStrJump { target, .. }
            | AsmInstr::CharClassStoreCmpJump { target, .. }
            | AsmInstr::LocalLenNonzeroJump { target, .. }
            | AsmInstr::StoreLocalCmpJump { target, .. }
            | AsmInstr::StoreLocalEqStrJump { target, .. } => {
                if !labels.contains_key(target) {
                    return Err(verr(pc, format!("jump to unknown label {target:?}")));
                }
            }
            AsmInstr::Call(name, argc) => match funcs.get(name) {
                None => return Err(verr(pc, format!("call to unknown function {name:?}"))),
                Some(params) if params.len() != *argc => {
                    return Err(verr(pc, format!(
                        "call to {name:?} expects {} argument(s), got {argc}",
                        params.len()
                    )));
                }
                _ => {}
            },
            AsmInstr::Builtin(name, argc) => {
                if !crate::analyzer::is_builtin(name) {
                    return Err(verr(pc, format!("unknown builtin {name:?}")));
                }
                if let Some(expected) = crate::analyzer::builtin_arity(name) {
                    if *argc != expected {
                        return Err(verr(pc, format!(
                            "builtin {name:?} expects {expected} argument(s), got {argc}"
                        )));
                    }
                } else {
                    match name.as_str() {
                        "phase_along" => {
                            if *argc != 2 && *argc != 3 {
                                return Err(verr(pc, format!(
                                    "builtin \"phase_along\" expects 2 or 3 arguments, got {argc}"
                                )));
                            }
                        }
                        "det_n" | "dot_n" => {
                            if *argc < 1 {
                                return Err(verr(pc, format!("builtin {name:?} expects at least 1 argument")));
                            }
                        }
                        _ => {}
                    }
                }
                builtins.insert(name.clone());
            }
            AsmInstr::LoadField(name) | AsmInstr::SetField(name) | AsmInstr::PrintField(name) => {
                if !fields.contains_key(name) {
                    return Err(verr(pc, format!("reference to unknown field {name:?}")));
                }
            }
            AsmInstr::Flatten(region, f) => {
                if !regions.contains_key(region) {
                    return Err(verr(pc, format!("flatten references unknown region {region:?}")));
                }
                check_field(pc, f, "flatten")?;
            }
            AsmInstr::Update(mu, region, snap, f) => {
                if !mus.contains(mu) {
                    return Err(verr(pc, format!("update references unknown mu {mu:?}")));
                }
                if !regions.contains_key(region) {
                    return Err(verr(pc, format!("update references unknown region {region:?}")));
                }
                if !snapshots.contains(snap) {
                    return Err(verr(pc, format!("update references unknown snapshot {snap:?}")));
                }
                check_field(pc, f, "update")?;
            }
            AsmInstr::PushMu(m) | AsmInstr::PushMassFactor(m) | AsmInstr::PushRci(m) => {
                if !mus.contains(m) {
                    return Err(verr(pc, format!("instruction references unknown mu {m:?}")));
                }
            }
            AsmInstr::PushEnergy(region, f) => {
                if !regions.contains_key(region) {
                    return Err(verr(pc, format!("push_energy references unknown region {region:?}")));
                }
                check_field(pc, f, "push_energy")?;
            }
            AsmInstr::PushProgress(region, snap, f) => {
                if !regions.contains_key(region) {
                    return Err(verr(pc, format!("push_progress references unknown region {region:?}")));
                }
                if !snapshots.contains(snap) {
                    return Err(verr(pc, format!("push_progress references unknown snapshot {snap:?}")));
                }
                check_field(pc, f, "push_progress")?;
            }
            AsmInstr::AssertField(name, _, expected) => {
                match fields.get(name) {
                    None => {
                        return Err(verr(pc, format!("assert_field references unknown field {name:?}")));
                    }
                    Some(&field_len) if expected.len() != field_len => {
                        return Err(verr(pc, format!(
                            "assert_field {name:?} expects {field_len} value(s), got {}",
                            expected.len()
                        )));
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }

    // 检查全局变量读取：必须存在同名的 STORE_GLOBAL 赋值。
    let mut global_stores: BTreeSet<String> = BTreeSet::new();
    for ins in instrs {
        if let AsmInstr::StoreGlobal(name) = ins {
            global_stores.insert(name.clone());
        }
    }
    for (pc, ins) in instrs.iter().enumerate() {
        match ins {
            AsmInstr::LoadGlobal(name) => {
                if !global_stores.contains(name) {
                    return Err(verr(pc, format!(
                        "LOAD_GLOBAL references variable {name:?} that is never assigned by STORE_GLOBAL"
                    )));
                }
            }
            AsmInstr::AddGlobal(name)
            | AsmInstr::AddGlobalImm(name, _)
            | AsmInstr::AppendGlobal(name)
            | AsmInstr::CmpGlobal(name, ..)
            | AsmInstr::CmpGlobalJump { name, .. }
            | AsmInstr::GlobalEqStr(name, _)
            | AsmInstr::IndexGlobalGlobal(name, _)
            | AsmInstr::IndexLocalGlobal(_, name) => {
                if !global_stores.contains(name) {
                    return Err(verr(pc, format!(
                        "ADD_GLOBAL/CMP_GLOBAL references variable {name:?} that is never assigned by STORE_GLOBAL"
                    )));
                }
                if let AsmInstr::IndexGlobalGlobal(_, b) = ins {
                    if !global_stores.contains(b) {
                        return Err(verr(pc, format!(
                            "INDEX_GG references variable {b:?} that is never assigned by STORE_GLOBAL"
                        )));
                    }
                }
            }
            _ => {}
        }
    }

    // 每个 FUNC 定义从其指令开始到下一条 FUNC（或程序末尾）为止。
    let func_starts: Vec<usize> = instrs
        .iter()
        .enumerate()
        .filter_map(|(pc, ins)| matches!(ins, AsmInstr::Func(..)).then_some(pc))
        .collect();
    let mut pc_to_func: Vec<Option<usize>> = vec![None; instrs.len()];
    let mut func_ranges: Vec<(usize, usize)> = Vec::with_capacity(func_starts.len());
    for (i, &start) in func_starts.iter().enumerate() {
        let end = func_starts.get(i + 1).copied().unwrap_or(instrs.len());
        func_ranges.push((start, end));
        for slot in &mut pc_to_func[start..end] {
            *slot = Some(i);
        }
    }
    let mut func_locals: Vec<BTreeSet<String>> = Vec::with_capacity(func_ranges.len());
    for &(start, end) in &func_ranges {
        let mut allowed: BTreeSet<String> = BTreeSet::new();
        for ins in &instrs[start..end] {
            match ins {
                AsmInstr::Func(_, params) => {
                    for p in params {
                        allowed.insert(p.clone());
                    }
                }
                AsmInstr::StoreLocal(name)
                | AsmInstr::StoreLocalCmpJump { name, .. }
                | AsmInstr::StoreLocalEqStrJump { name, .. }
                | AsmInstr::IndexGlobalStoreEqStrJump { name, .. }
                | AsmInstr::CharClassStoreCmpJump { name, .. }
                | AsmInstr::IndexLocalImmStore { dst: name, .. } => {
                    allowed.insert(name.clone());
                }
                _ => {}
            }
        }
        func_locals.push(allowed);
    }
    for (pc, ins) in instrs.iter().enumerate() {
        match ins {
            AsmInstr::StoreLocal(_)
            | AsmInstr::StoreLocalCmpJump { .. }
            | AsmInstr::StoreLocalEqStrJump { .. }
            | AsmInstr::IndexGlobalStoreEqStrJump { .. }
            | AsmInstr::CharClassStoreCmpJump { .. }
            | AsmInstr::IndexLocalImmStore { .. } => {
                if pc_to_func[pc].is_none() {
                    return Err(verr(pc, "STORE_LOCAL outside function".to_string()));
                }
            }
            AsmInstr::LoadLocal(name)
            | AsmInstr::IndexLocalImm(name, _)
            | AsmInstr::AddLocal(name)
            | AsmInstr::AddLocalImm(name, _)
            | AsmInstr::AppendLocal(name)
            | AsmInstr::CmpLocal(name, ..)
            | AsmInstr::CmpLocalJump { name, .. }
            | AsmInstr::LocalEqStr(name, _)
            | AsmInstr::LocalEqStrJump { name, .. }
            | AsmInstr::StoreLocalCmpJump { name, .. }
            | AsmInstr::StoreLocalEqStrJump { name, .. }
            | AsmInstr::LocalLenNonzeroJump { name, .. }
            | AsmInstr::LocalLen(name) => {
                let Some(idx) = pc_to_func[pc] else {
                    return Err(verr(pc, match ins {
                        AsmInstr::AddLocal(_) => "ADD_LOCAL outside function".to_string(),
                        _ => "LOAD_LOCAL outside function".to_string(),
                    }));
                };
                if !func_locals[idx].contains(name) {
                    return Err(verr(pc, format!(
                        "LOAD_LOCAL/ADD_LOCAL references local variable {name:?} not declared by a parameter or STORE_LOCAL"
                    )));
                }
            }
            AsmInstr::Builtin2Local { a, b, .. } => {
                let Some(idx) = pc_to_func[pc] else {
                    return Err(verr(pc, "BUILTIN2_LOCALS outside function".to_string()));
                };
                for l in [a, b] {
                    if !func_locals[idx].contains(l.as_str()) {
                        return Err(verr(pc, format!(
                            "BUILTIN2_LOCALS references local variable {l:?} not declared"
                        )));
                    }
                }
            }
            AsmInstr::IndexLocalImmStore { src, dst, .. } => {
                let Some(idx) = pc_to_func[pc] else {
                    return Err(verr(pc, "INDEX_GET_IMM_STORE outside function".to_string()));
                };
                for l in [src, dst] {
                    if !func_locals[idx].contains(l.as_str()) {
                        return Err(verr(pc, format!(
                            "INDEX_GET_IMM_STORE references local variable {l:?} not declared"
                        )));
                    }
                }
            }
            AsmInstr::AppendLocalLocal { dst, src } | AsmInstr::AppendLocalIndexImm { dst, src, .. } => {
                let Some(idx) = pc_to_func[pc] else {
                    return Err(verr(pc, "APPEND_LOCAL_* outside function".to_string()));
                };
                for l in [dst, src] {
                    if !func_locals[idx].contains(l.as_str()) {
                        return Err(verr(pc, format!(
                            "APPEND_LOCAL_* references local variable {l:?} not declared"
                        )));
                    }
                }
            }
            AsmInstr::ScanLocalLit { s, i, .. } => {
                for l in [s, i] {
                    let Some(idx) = pc_to_func[pc] else {
                        return Err(verr(pc, "SCAN_LIT outside function".to_string()));
                    };
                    if !func_locals[idx].contains(l) {
                        return Err(verr(pc, format!(
                            "SCAN_LIT references local variable {l:?} not declared by a parameter or STORE_LOCAL"
                        )));
                    }
                }
            }
            AsmInstr::IndexGlobalStoreEqStrJump { table, index, name, .. } => {
                for g in [table, index] {
                    if !global_stores.contains(g.as_str()) {
                        return Err(verr(pc, format!(
                            "INDEX_GG_STORE_EQ_STR_J references global {g:?} that is never assigned by STORE_GLOBAL"
                        )));
                    }
                }
                let Some(idx) = pc_to_func[pc] else {
                    return Err(verr(pc, "INDEX_GG_STORE_EQ_STR_J outside function".to_string()));
                };
                if !func_locals[idx].contains(name.as_str()) {
                    return Err(verr(pc, format!(
                        "INDEX_GG_STORE_EQ_STR_J references local variable {name:?} not declared"
                    )));
                }
            }
            AsmInstr::CharClassStoreCmpJump { s, i, name, .. } => {
                let Some(idx) = pc_to_func[pc] else {
                    return Err(verr(pc, "CHAR_CLASS_STORE_J outside function".to_string()));
                };
                for l in [s, i, name] {
                    if !func_locals[idx].contains(l.as_str()) {
                        return Err(verr(pc, format!(
                            "CHAR_CLASS_STORE_J references local variable {l:?} not declared"
                        )));
                    }
                }
            }
            AsmInstr::CmpLocalGlobalLen { a, b, .. } | AsmInstr::CmpLocalGlobalLenJump { a, b, .. } => {
                let Some(idx) = pc_to_func[pc] else {
                    return Err(verr(pc, "LOCAL_GLOBAL_LEN_CMP outside function".to_string()));
                };
                if !func_locals[idx].contains(a.as_str()) {
                    return Err(verr(pc, format!(
                        "LOCAL_GLOBAL_LEN_CMP references local variable {a:?} not declared"
                    )));
                }
                if !global_stores.contains(b.as_str()) {
                    return Err(verr(pc, format!(
                        "LOCAL_GLOBAL_LEN_CMP references global {b:?} that is never assigned by STORE_GLOBAL"
                    )));
                }
            }
            AsmInstr::IndexGlobalEqStrJump { table, index, .. } => {
                for g in [table, index] {
                    if !global_stores.contains(g.as_str()) {
                        return Err(verr(pc, format!(
                            "INDEX_GG_EQ_STR_J references variable {g:?} that is never assigned by STORE_GLOBAL"
                        )));
                    }
                }
            }
            AsmInstr::CmpGlobalLen { a, b, .. } | AsmInstr::CmpGlobalLenJump { a, b, .. } => {
                for g in [a, b] {
                    if !global_stores.contains(g.as_str()) {
                        return Err(verr(pc, format!(
                            "GLOBAL_LEN_CMP references variable {g:?} that is never assigned by STORE_GLOBAL"
                        )));
                    }
                }
            }
            AsmInstr::CmpLocalLocal(a, _, b)
            | AsmInstr::LoadLocalPair(a, b)
            | AsmInstr::CharClassAt(a, b)
            | AsmInstr::CmpLocalLocalJump { a, b, .. }
            | AsmInstr::CmpLocalLenJump { a, b, .. }
            | AsmInstr::CmpLocalLen(a, _, b) => {
                let Some(idx) = pc_to_func[pc] else {
                    return Err(verr(pc, "local comparison outside function".to_string()));
                };
                if !func_locals[idx].contains(a) || !func_locals[idx].contains(b) {
                    return Err(verr(pc, format!(
                        "LOCAL_CMP references local variable not declared by a parameter or STORE_LOCAL ({a:?}, {b:?})"
                    )));
                }
            }
            AsmInstr::IndexLocalLocal(a, b) | AsmInstr::IndexLocalGlobal(a, b) => {
                let Some(idx) = pc_to_func[pc] else {
                    return Err(verr(pc, "INDEX_L* outside function".to_string()));
                };
                if !func_locals[idx].contains(a) {
                    return Err(verr(pc, format!(
                        "INDEX_L* references local variable {a:?} not declared by a parameter or STORE_LOCAL"
                    )));
                }
                if matches!(ins, AsmInstr::IndexLocalLocal(..)) && !func_locals[idx].contains(b) {
                    return Err(verr(pc, format!(
                        "INDEX_LL references local variable {b:?} not declared by a parameter or STORE_LOCAL"
                    )));
                }
            }
            AsmInstr::IndexGlobalLocal(a, b) => {
                let Some(idx) = pc_to_func[pc] else {
                    return Err(verr(pc, "INDEX_GL outside function".to_string()));
                };
                if !func_locals[idx].contains(b) {
                    return Err(verr(pc, format!(
                        "INDEX_GL references local variable {b:?} not declared by a parameter or STORE_LOCAL"
                    )));
                }
                if !global_stores.contains(a) {
                    return Err(verr(pc, format!(
                        "INDEX_GL references global variable {a:?} that is never assigned by STORE_GLOBAL"
                    )));
                }
            }
            _ => {}
        }
    }

    let mut func_ranges_by_name: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    for (i, &start) in func_starts.iter().enumerate() {
        if let AsmInstr::Func(name, _) = &instrs[start] {
            func_ranges_by_name.insert(name.clone(), func_ranges[i]);
        }
    }
    let mut func_entries: Vec<String> = Vec::new();
    for name in funcs.keys() {
        let fn_label = format!("fn_{name}");
        let entry = labels
            .get(&fn_label)
            .or_else(|| labels.get(name))
            .copied()
            .ok_or_else(|| {
                LangError::new(format!(
                    "assembly verification: function {name:?} has no entry label {fn_label:?}"
                ))
            })?;
        let (lo, hi) = *func_ranges_by_name.get(name).ok_or_else(|| {
            LangError::new(format!(
                "assembly verification: function {name:?} has no FUNC declaration range"
            ))
        })?;
        if entry < lo || entry >= hi {
            return Err(LangError::new(format!(
                "assembly verification: function {name:?} entry label {fn_label:?} is outside its FUNC definition"
            )));
        }
        func_entries.push(name.clone());
    }

    analyze_stack(instrs, &labels, 0, None)?;
    for name in func_entries {
        let fn_label = format!("fn_{name}");
        let entry = labels
            .get(&fn_label)
            .or_else(|| labels.get(&name))
            .copied()
            .unwrap_or(0);
        let (lo, hi) = func_ranges_by_name[&name];
        analyze_stack(instrs, &labels, entry, Some((&name, lo, hi)))?;
    }

    Ok(AsmReport {
        instructions: instrs.len(),
        labels: labels.len(),
        functions: funcs.len(),
        builtins: builtins.into_iter().collect(),
    })
}

/// 检查每条汇编指令的记号个数，拒绝多余或缺失的操作数。
fn check_asm_token_count(op: &str, len: usize) -> Result<(), String> {
    let exact = |n: usize| {
        if len == n {
            Ok(())
        } else {
            Err(format!("instruction {op} expects {} token(s), got {len}", n))
        }
    };
    let range = |lo: usize, hi: usize| {
        if len >= lo && len <= hi {
            Ok(())
        } else {
            Err(format!(
                "instruction {op} expects {lo} to {hi} tokens, got {len}"
            ))
        }
    };
    let at_least = |lo: usize| {
        if len >= lo {
            Ok(())
        } else {
            Err(format!(
                "instruction {op} expects at least {lo} token(s), got {len}"
            ))
        }
    };
    match op {
        "FIELD" | "REGION" | "FUNC" | "MAKE_STRUCT" => at_least(2),
        "SNAPSHOT" | "MU" | "BUILTIN" | "CALL" | "LOCAL_EQ" | "LOCAL_NE" | "LOCAL_LT"
        | "LOCAL_LE" | "LOCAL_GT" | "LOCAL_GE" | "GLOBAL_EQ" | "GLOBAL_NE" | "GLOBAL_LT"
        | "GLOBAL_LE" | "GLOBAL_GT" | "GLOBAL_GE" | "LOCAL_EQ_STR" | "GLOBAL_EQ_STR"
        | "LOCAL_CMP_EQ" | "LOCAL_CMP_NE" | "LOCAL_CMP_LT" | "LOCAL_CMP_LE" | "LOCAL_CMP_GT"
        | "LOCAL_CMP_GE" | "LOCAL_LEN_CMP_EQ" | "LOCAL_LEN_CMP_NE" | "LOCAL_LEN_CMP_LT"
        | "LOCAL_LEN_CMP_LE" | "LOCAL_LEN_CMP_GT" | "LOCAL_LEN_CMP_GE" | "INDEX_LL"
        | "INDEX_GG" | "INDEX_LG" | "INDEX_GL" | "CHAR_CLASS_AT"
        | "LOAD_LOCAL2" | "INDEX_GET_IMM" | "ADD_GLOBAL_IMM" | "ADD_LOCAL_IMM"
        | "GLOBAL_LEN_CMP_EQ" | "GLOBAL_LEN_CMP_NE" | "GLOBAL_LEN_CMP_LT"
        | "GLOBAL_LEN_CMP_LE" | "GLOBAL_LEN_CMP_GT" | "GLOBAL_LEN_CMP_GE"
        | "LOCAL_GLOBAL_LEN_CMP_EQ" | "LOCAL_GLOBAL_LEN_CMP_NE" | "LOCAL_GLOBAL_LEN_CMP_LT"
        | "LOCAL_GLOBAL_LEN_CMP_LE" | "LOCAL_GLOBAL_LEN_CMP_GT" | "LOCAL_GLOBAL_LEN_CMP_GE" => exact(3),
        "SCAN_SPAN_LIT" | "SCAN_UNTIL_LIT" | "BUILTIN2_LOCALS" | "INDEX_GET_IMM_STORE"
        | "APPEND_LOCAL_IMM" => exact(4),
        "APPEND_LOCAL_LOCAL" => exact(3),
        "KAPPA" | "PUSH" | "PUSH_STRING" | "LOAD_FIELD" | "MAKE_ARRAY"
        | "SET_FIELD" | "LOAD_GLOBAL" | "LOAD_LOCAL" | "STORE_GLOBAL"
        | "ADD_GLOBAL" | "ADD_LOCAL" | "APPEND_GLOBAL" | "APPEND_LOCAL"
        | "STORE_LOCAL" | "JMP" | "JZ" | "JNZ" | "LABEL" | "PRINT_NAMED"
        | "PRINT_FIELD" | "PUSH_MU" | "PUSH_MASSFACTOR" | "PUSH_RCI" | "EQ_STR" | "LOCAL_LEN" => {
            exact(2)
        }
        "PARAM" => exact(3),
        "FLATTEN" | "PUSH_ENERGY" => range(2, 3),
        "UPDATE" => range(4, 5),
        "PUSH_PROGRESS" => range(3, 4),
        "ASSERT_FIELD" => at_least(4),
        "FLATTEN_ZERO" => exact(1),
        "INDEX_GET" | "PHASE_ALONG" | "ADD" | "SUB" | "MUL" | "DIV" | "MOD"
        | "POW_OP" | "NEG" | "ABS" | "MIN" | "MAX" | "SQRT" | "SIN" | "COS"
        | "TAN" | "ASIN" | "ACOS" | "ATAN" | "SINH" | "COSH" | "TANH"
        | "ATANH" | "EXP" | "LN" | "CEIL" | "ROUND" | "SIGN" | "CONJ" | "RE"
        | "IM" | "ARG" | "NORM_SQ" | "CIS_TURNS" | "SPINOR_U" | "ATAN2"
        | "COMPLEX" | "POLAR" | "GAMMA" | "RAPIDITY" | "LORENTZ_T"
        | "LORENTZ_X" | "GORDON_TX" | "GORDON_XX" | "GORDON_DET"
        | "MINKOWSKI_DOT1" | "GEODESIC_INTERVAL" | "NEWTONIAN_PHI"
        | "ESCAPE_VELOCITY" | "ORBITAL_VELOCITY" | "SCHWARZSCHILD_RADIUS"
        | "NORM2" | "NORM3" | "DOT2" | "DIST2" | "CROSS2" | "CROSS_X"
        | "CROSS_Y" | "CROSS_Z" | "GRAM_DET2" | "DOT3" | "DIST3" | "DET3"
        | "DET4" | "DET_N" | "DOT_N" | "MINKOWSKI_DOT4" | "CLOSURE"
        | "SPINOR_SIGN" | "THRESHOLD" | "FLOOR" | "PASS3" | "POW" | "DET2"
        | "PROPER_TIME" | "FLOW_DEVIATION" | "GORDON_TT" | "GORDON_PROPER_TIME"
        | "DEFECT_MU" | "CAPACITY" | "HOLO_OK" | "MIN_DEPTH" | "FREQ_DEPTH"
        | "ENERGY_MIN" | "MIN_ENERGY_BUDGET" | "RANK2_MASS_SQ" | "LORENTZ_FORCE"
        | "LORENTZ_POWER" | "CHARGE_FLUX" | "WILSON_LOOP" | "HYPERCHARGE"
        | "WEAK_CHARGE" | "COLOR_SINGLET" | "COLOR_TRIALITY" | "TIDAL_GRADIENT"
        | "PHASE_CANON" | "PHASE_WINDING" | "PHASE_ORDER" | "PHASE_CONJ"
        | "PHASE_MAJORANA" | "PHASE_DIFF" | "PHASE_QUANTIZED" | "FLAVOR_OSC"
        | "EQ" | "NE"
        | "LT" | "LE" | "GT" | "GE" | "NOT" | "AND" | "OR" | "RET" | "HALT"
        | "PRINT" | "ASSERT_TRUE" | "PUSH_COST" | "PUSH_STEPS" | "PUSH_KAPPA" => {
            exact(1)
        }
        _ => {
            if let Some(n) = cmp_jump_token_count(op) {
                exact(n)
            } else {
                Err(format!("unknown assembly instruction {op:?}"))
            }
        }
    }
}

/// 比较跳转超级指令的操作数个数（含操作码本身）。
fn cmp_jump_token_count(op: &str) -> Option<usize> {
    if let Some(rest) = op.strip_prefix("LOCAL_J") {
        if (rest.starts_with("T_") || rest.starts_with("F_")) && CmpKind::parse(&rest[2..]).is_some() {
            return Some(4);
        }
    }
    if let Some(rest) = op.strip_prefix("GLOBAL_J") {
        if (rest.starts_with("T_") || rest.starts_with("F_")) && CmpKind::parse(&rest[2..]).is_some() {
            return Some(4);
        }
    }
    if let Some(rest) = op.strip_prefix("LOCAL_CMP_J") {
        if (rest.starts_with("T_") || rest.starts_with("F_")) && CmpKind::parse(&rest[2..]).is_some() {
            return Some(4);
        }
    }
    if let Some(rest) = op.strip_prefix("LOCAL_LEN_CMP_J") {
        if (rest.starts_with("T_") || rest.starts_with("F_")) && CmpKind::parse(&rest[2..]).is_some() {
            return Some(4);
        }
    }
    if let Some(rest) = op.strip_prefix("GLOBAL_LEN_CMP_J") {
        if (rest.starts_with("T_") || rest.starts_with("F_")) && CmpKind::parse(&rest[2..]).is_some() {
            return Some(4);
        }
    }
    if let Some(rest) = op.strip_prefix("STORE_LOCAL_J") {
        if (rest.starts_with("T_") || rest.starts_with("F_")) && CmpKind::parse(&rest[2..]).is_some() {
            return Some(4);
        }
    }
    if let Some(rest) = op.strip_prefix("STORE_LOCAL_EQ_STR_J") {
        if rest == "T" || rest == "F" {
            return Some(4);
        }
    }
    if let Some(rest) = op.strip_prefix("LOCAL_EQ_STR_J") {
        if rest == "T" || rest == "F" {
            return Some(4);
        }
    }
    if let Some(rest) = op.strip_prefix("EQ_STR_J") {
        if rest == "T" || rest == "F" {
            return Some(3);
        }
    }
    if let Some(rest) = op.strip_prefix("GLOBAL_LEN_CMP_J") {
        if (rest.starts_with("T_") || rest.starts_with("F_")) && CmpKind::parse(&rest[2..]).is_some() {
            return Some(4);
        }
    }
    if let Some(rest) = op.strip_prefix("STORE_LOCAL_J") {
        if (rest.starts_with("T_") || rest.starts_with("F_")) && CmpKind::parse(&rest[2..]).is_some() {
            return Some(4);
        }
    }
    if let Some(rest) = op.strip_prefix("STORE_LOCAL_EQ_STR_J") {
        if rest == "T" || rest == "F" {
            return Some(4);
        }
    }
    if let Some(rest) = op.strip_prefix("INDEX_GG_EQ_STR_J") {
        if rest == "T" || rest == "F" {
            return Some(5);
        }
    }
    if let Some(rest) = op.strip_prefix("INDEX_GG_STORE_EQ_STR_J") {
        if rest == "T" || rest == "F" {
            return Some(6);
        }
    }
    if let Some(rest) = op.strip_prefix("CHAR_CLASS_STORE_J") {
        if (rest.starts_with("T_") || rest.starts_with("F_")) && CmpKind::parse(&rest[2..]).is_some() {
            return Some(6);
        }
    }
    if let Some(rest) = op.strip_prefix("LOCAL_GLOBAL_LEN_CMP_J") {
        if (rest.starts_with("T_") || rest.starts_with("F_")) && CmpKind::parse(&rest[2..]).is_some() {
            return Some(4);
        }
    }
    if let Some(rest) = op.strip_prefix("LOCAL_LEN_NONZERO_J") {
        if rest == "T" || rest == "F" {
            return Some(3);
        }
    }
    None
}

fn parse_cmp_jump_op(op: &str, toks: &[String]) -> Result<Option<AsmInstr>, LangError> {
    let flag_and_kind = |rest: &str| -> Option<(bool, CmpKind)> {
        let jt = match rest.get(0..2) {
            Some("T_") => true,
            Some("F_") => false,
            _ => return None,
        };
        CmpKind::parse(&rest[2..]).map(|k| (jt, k))
    };
    if let Some(rest) = op.strip_prefix("LOCAL_J") {
        if let Some((jt, kind)) = flag_and_kind(rest) {
            let name = need(toks, 1, "name")?.to_string();
            let imm = parse_frac(need(toks, 2, "immediate")?)?;
            let target = need(toks, 3, "target")?.to_string();
            return Ok(Some(AsmInstr::CmpLocalJump { name, kind, imm, jump_if_true: jt, target }));
        }
    }
    if let Some(rest) = op.strip_prefix("GLOBAL_J") {
        if let Some((jt, kind)) = flag_and_kind(rest) {
            let name = need(toks, 1, "name")?.to_string();
            let imm = parse_frac(need(toks, 2, "immediate")?)?;
            let target = need(toks, 3, "target")?.to_string();
            return Ok(Some(AsmInstr::CmpGlobalJump { name, kind, imm, jump_if_true: jt, target }));
        }
    }
    if let Some(rest) = op.strip_prefix("LOCAL_CMP_J") {
        if let Some((jt, kind)) = flag_and_kind(rest) {
            let a = need(toks, 1, "local a")?.to_string();
            let b = need(toks, 2, "local b")?.to_string();
            let target = need(toks, 3, "target")?.to_string();
            return Ok(Some(AsmInstr::CmpLocalLocalJump { a, kind, b, jump_if_true: jt, target }));
        }
    }
    if let Some(rest) = op.strip_prefix("LOCAL_LEN_CMP_J") {
        if let Some((jt, kind)) = flag_and_kind(rest) {
            let a = need(toks, 1, "local a")?.to_string();
            let b = need(toks, 2, "local b")?.to_string();
            let target = need(toks, 3, "target")?.to_string();
            return Ok(Some(AsmInstr::CmpLocalLenJump { a, kind, b, jump_if_true: jt, target }));
        }
    }
    if let Some(rest) = op.strip_prefix("LOCAL_EQ_STR_J") {
        if rest == "T" || rest == "F" {
            let name = need(toks, 1, "name")?.to_string();
            let lit = need(toks, 2, "string")?.to_string();
            let target = need(toks, 3, "target")?.to_string();
            return Ok(Some(AsmInstr::LocalEqStrJump { name, lit, jump_if_true: rest == "T", target }));
        }
    }
    if let Some(rest) = op.strip_prefix("EQ_STR_J") {
        if rest == "T" || rest == "F" {
            let lit = need(toks, 1, "string")?.to_string();
            let target = need(toks, 2, "target")?.to_string();
            return Ok(Some(AsmInstr::EqStrJump { lit, jump_if_true: rest == "T", target }));
        }
    }
    if let Some(rest) = op.strip_prefix("GLOBAL_LEN_CMP_J") {
        if let Some((jt, kind)) = flag_and_kind(rest) {
            let a = need(toks, 1, "global a")?.to_string();
            let b = need(toks, 2, "global b")?.to_string();
            let target = need(toks, 3, "target")?.to_string();
            return Ok(Some(AsmInstr::CmpGlobalLenJump { a, kind, b, jump_if_true: jt, target }));
        }
    }
    if let Some(rest) = op.strip_prefix("STORE_LOCAL_J") {
        if let Some((jt, kind)) = flag_and_kind(rest) {
            let name = need(toks, 1, "name")?.to_string();
            let imm = parse_frac(need(toks, 2, "immediate")?)?;
            let target = need(toks, 3, "target")?.to_string();
            return Ok(Some(AsmInstr::StoreLocalCmpJump { name, kind, imm, jump_if_true: jt, target }));
        }
    }
    if let Some(rest) = op.strip_prefix("STORE_LOCAL_EQ_STR_J") {
        if rest == "T" || rest == "F" {
            let name = need(toks, 1, "name")?.to_string();
            let lit = need(toks, 2, "string")?.to_string();
            let target = need(toks, 3, "target")?.to_string();
            return Ok(Some(AsmInstr::StoreLocalEqStrJump { name, lit, jump_if_true: rest == "T", target }));
        }
    }
    if let Some(rest) = op.strip_prefix("INDEX_GG_EQ_STR_J") {
        if rest == "T" || rest == "F" {
            let table = need(toks, 1, "table")?.to_string();
            let index = need(toks, 2, "index")?.to_string();
            let lit = need(toks, 3, "string")?.to_string();
            let target = need(toks, 4, "target")?.to_string();
            return Ok(Some(AsmInstr::IndexGlobalEqStrJump {
                table,
                index,
                lit,
                jump_if_true: rest == "T",
                target,
            }));
        }
    }
    if let Some(rest) = op.strip_prefix("LOCAL_LEN_NONZERO_J") {
        if rest == "T" || rest == "F" {
            let name = need(toks, 1, "name")?.to_string();
            let target = need(toks, 2, "target")?.to_string();
            return Ok(Some(AsmInstr::LocalLenNonzeroJump {
                name,
                jump_if_nonzero: rest == "T",
                target,
            }));
        }
    }
    if let Some(rest) = op.strip_prefix("INDEX_GG_STORE_EQ_STR_J") {
        if rest == "T" || rest == "F" {
            let table = need(toks, 1, "table")?.to_string();
            let index = need(toks, 2, "index")?.to_string();
            let name = need(toks, 3, "local name")?.to_string();
            let lit = need(toks, 4, "string")?.to_string();
            let target = need(toks, 5, "target")?.to_string();
            return Ok(Some(AsmInstr::IndexGlobalStoreEqStrJump {
                table,
                index,
                name,
                lit,
                jump_if_true: rest == "T",
                target,
            }));
        }
    }
    if let Some(rest) = op.strip_prefix("CHAR_CLASS_STORE_J") {
        if let Some((jt, kind)) = flag_and_kind(rest) {
            let s = need(toks, 1, "string local")?.to_string();
            let i = need(toks, 2, "index local")?.to_string();
            let name = need(toks, 3, "local name")?.to_string();
            let imm = parse_frac(need(toks, 4, "immediate")?)?;
            let target = need(toks, 5, "target")?.to_string();
            return Ok(Some(AsmInstr::CharClassStoreCmpJump {
                s,
                i,
                name,
                kind,
                imm,
                jump_if_true: jt,
                target,
            }));
        }
    }
    if let Some(rest) = op.strip_prefix("LOCAL_GLOBAL_LEN_CMP_J") {
        if let Some((jt, kind)) = flag_and_kind(rest) {
            let a = need(toks, 1, "local a")?.to_string();
            let b = need(toks, 2, "global b")?.to_string();
            let target = need(toks, 3, "target")?.to_string();
            return Ok(Some(AsmInstr::CmpLocalGlobalLenJump {
                a,
                kind,
                b,
                jump_if_true: jt,
                target,
            }));
        }
    }
    Ok(None)
}

pub fn parse_asm(source: &str) -> Result<Vec<AsmInstr>, LangError> {
    let mut instrs = Vec::new();
    for (lineno, raw) in source.lines().enumerate() {
        let mut toks = split_asm_line(raw).map_err(|e| LangError::at(lineno + 1, e.message))?;
        if toks.is_empty() {
            continue;
        }
        // 支持 `label:` 简写，包括 `label: INSTR ...`
        while let Some(first) = toks.first() {
            if first.ends_with(':') && first.len() > 1 {
                let label = first[..first.len() - 1].to_string();
                if !is_asm_ident(&label) {
                    return Err(LangError::at(lineno + 1, format!("invalid label {label:?}")));
                }
                instrs.push(AsmInstr::Label(label));
                toks.remove(0);
            } else {
                break;
            }
        }
        if toks.is_empty() {
            continue;
        }
        let op = toks[0].to_ascii_uppercase();
        let line_err = |msg: String| LangError::at(lineno + 1, msg);
        check_asm_token_count(&op, toks.len()).map_err(|e| line_err(e))?;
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
            "PUSH_STRING" => AsmInstr::PushString(need(&toks, 1, "string")?.to_string()),
            "LOCAL_EQ" | "LOCAL_NE" | "LOCAL_LT" | "LOCAL_LE" | "LOCAL_GT" | "LOCAL_GE" => {
                let kind = CmpKind::parse(&op["LOCAL_".len()..]).ok_or_else(|| line_err(format!("bad op {op}")))?;
                let name = need(&toks, 1, "name")?.to_string();
                let imm = parse_frac(need(&toks, 2, "immediate")?).map_err(|e| line_err(e.message))?;
                AsmInstr::CmpLocal(name, kind, imm)
            }
            "GLOBAL_EQ" | "GLOBAL_NE" | "GLOBAL_LT" | "GLOBAL_LE" | "GLOBAL_GT" | "GLOBAL_GE" => {
                let kind = CmpKind::parse(&op["GLOBAL_".len()..]).ok_or_else(|| line_err(format!("bad op {op}")))?;
                let name = need(&toks, 1, "name")?.to_string();
                let imm = parse_frac(need(&toks, 2, "immediate")?).map_err(|e| line_err(e.message))?;
                AsmInstr::CmpGlobal(name, kind, imm)
            }
            "LOCAL_EQ_STR" => {
                let name = need(&toks, 1, "name")?.to_string();
                let v = need(&toks, 2, "string")?.to_string();
                AsmInstr::LocalEqStr(name, v)
            }
            "GLOBAL_EQ_STR" => {
                let name = need(&toks, 1, "name")?.to_string();
                let v = need(&toks, 2, "string")?.to_string();
                AsmInstr::GlobalEqStr(name, v)
            }
            "EQ_STR" => AsmInstr::EqStr(need(&toks, 1, "string")?.to_string()),
            "LOCAL_CMP_EQ" | "LOCAL_CMP_NE" | "LOCAL_CMP_LT" | "LOCAL_CMP_LE" | "LOCAL_CMP_GT"
            | "LOCAL_CMP_GE" => {
                let kind = CmpKind::parse(&op["LOCAL_CMP_".len()..]).ok_or_else(|| line_err(format!("bad op {op}")))?;
                let a = need(&toks, 1, "local a")?.to_string();
                let b = need(&toks, 2, "local b")?.to_string();
                AsmInstr::CmpLocalLocal(a, kind, b)
            }
            "LOCAL_LEN_CMP_EQ" | "LOCAL_LEN_CMP_NE" | "LOCAL_LEN_CMP_LT" | "LOCAL_LEN_CMP_LE"
            | "LOCAL_LEN_CMP_GT" | "LOCAL_LEN_CMP_GE" => {
                let kind = CmpKind::parse(&op["LOCAL_LEN_CMP_".len()..]).ok_or_else(|| line_err(format!("bad op {op}")))?;
                let a = need(&toks, 1, "local a")?.to_string();
                let b = need(&toks, 2, "local b")?.to_string();
                AsmInstr::CmpLocalLen(a, kind, b)
            }
            "LOCAL_LEN" => AsmInstr::LocalLen(need(&toks, 1, "local")?.to_string()),
            "INDEX_GET_IMM" => AsmInstr::IndexLocalImm(
                need(&toks, 1, "name")?.to_string(),
                parse_frac(need(&toks, 2, "immediate")?)?,
            ),
            "BUILTIN2_LOCALS" => AsmInstr::Builtin2Local {
                builtin: need(&toks, 1, "builtin")?.to_string(),
                a: need(&toks, 2, "local a")?.to_string(),
                b: need(&toks, 3, "local b")?.to_string(),
            },
            "INDEX_GET_IMM_STORE" => AsmInstr::IndexLocalImmStore {
                src: need(&toks, 1, "local src")?.to_string(),
                imm: parse_frac(need(&toks, 2, "immediate")?)?,
                dst: need(&toks, 3, "local dst")?.to_string(),
            },
            "APPEND_LOCAL_LOCAL" => AsmInstr::AppendLocalLocal {
                dst: need(&toks, 1, "local dst")?.to_string(),
                src: need(&toks, 2, "local src")?.to_string(),
            },
            "APPEND_LOCAL_IMM" => AsmInstr::AppendLocalIndexImm {
                dst: need(&toks, 1, "local dst")?.to_string(),
                src: need(&toks, 2, "local src")?.to_string(),
                imm: parse_frac(need(&toks, 3, "immediate")?)?,
            },
            "INDEX_LL" => AsmInstr::IndexLocalLocal(
                need(&toks, 1, "table local")?.to_string(),
                need(&toks, 2, "index local")?.to_string(),
            ),
            "INDEX_GG" => AsmInstr::IndexGlobalGlobal(
                need(&toks, 1, "table global")?.to_string(),
                need(&toks, 2, "index global")?.to_string(),
            ),
            "INDEX_LG" => AsmInstr::IndexLocalGlobal(
                need(&toks, 1, "table local")?.to_string(),
                need(&toks, 2, "index global")?.to_string(),
            ),
            "GLOBAL_LEN_CMP_EQ" | "GLOBAL_LEN_CMP_NE" | "GLOBAL_LEN_CMP_LT"
            | "GLOBAL_LEN_CMP_LE" | "GLOBAL_LEN_CMP_GT" | "GLOBAL_LEN_CMP_GE" => {
                let kind = match op.as_str() {
                    "GLOBAL_LEN_CMP_EQ" => CmpKind::Eq,
                    "GLOBAL_LEN_CMP_NE" => CmpKind::Ne,
                    "GLOBAL_LEN_CMP_LT" => CmpKind::Lt,
                    "GLOBAL_LEN_CMP_LE" => CmpKind::Le,
                    "GLOBAL_LEN_CMP_GT" => CmpKind::Gt,
                    _ => CmpKind::Ge,
                };
                AsmInstr::CmpGlobalLen {
                    a: need(&toks, 1, "global a")?.to_string(),
                    kind,
                    b: need(&toks, 2, "global b")?.to_string(),
                }
            }
            "LOAD_LOCAL2" => AsmInstr::LoadLocalPair(
                need(&toks, 1, "local a")?.to_string(),
                need(&toks, 2, "local b")?.to_string(),
            ),
            "LOCAL_GLOBAL_LEN_CMP_EQ" | "LOCAL_GLOBAL_LEN_CMP_NE" | "LOCAL_GLOBAL_LEN_CMP_LT"
            | "LOCAL_GLOBAL_LEN_CMP_LE" | "LOCAL_GLOBAL_LEN_CMP_GT" | "LOCAL_GLOBAL_LEN_CMP_GE" => {
                let kind = match op.as_str() {
                    "LOCAL_GLOBAL_LEN_CMP_EQ" => CmpKind::Eq,
                    "LOCAL_GLOBAL_LEN_CMP_NE" => CmpKind::Ne,
                    "LOCAL_GLOBAL_LEN_CMP_LT" => CmpKind::Lt,
                    "LOCAL_GLOBAL_LEN_CMP_LE" => CmpKind::Le,
                    "LOCAL_GLOBAL_LEN_CMP_GT" => CmpKind::Gt,
                    _ => CmpKind::Ge,
                };
                AsmInstr::CmpLocalGlobalLen {
                    a: need(&toks, 1, "local a")?.to_string(),
                    kind,
                    b: need(&toks, 2, "global b")?.to_string(),
                }
            }
            "SCAN_SPAN_LIT" | "SCAN_UNTIL_LIT" => AsmInstr::ScanLocalLit {
                until: op.as_str() == "SCAN_UNTIL_LIT",
                s: need(&toks, 1, "string local")?.to_string(),
                i: need(&toks, 2, "index local")?.to_string(),
                charset: need(&toks, 3, "charset")?.to_string(),
            },
            "CHAR_CLASS_AT" => AsmInstr::CharClassAt(
                need(&toks, 1, "string local")?.to_string(),
                need(&toks, 2, "index local")?.to_string(),
            ),
            "INDEX_GL" => AsmInstr::IndexGlobalLocal(
                need(&toks, 1, "table global")?.to_string(),
                need(&toks, 2, "index local")?.to_string(),
            ),
            "LOAD_FIELD" => AsmInstr::LoadField(need(&toks, 1, "field")?.to_string()),
            "MAKE_ARRAY" => {
                let n = need(&toks, 1, "array length")?
                    .parse::<usize>()
                    .map_err(|_| line_err("bad array length".to_string()))?;
                AsmInstr::MakeArray(n)
            }
            "MAKE_STRUCT" => {
                let name = need(&toks, 1, "struct name")?.to_string();
                AsmInstr::MakeStruct(name, toks[2..].to_vec())
            }
            "INDEX_GET" => AsmInstr::IndexGet,
            "PHASE_ALONG" => AsmInstr::PhaseAlong,
            "SET_FIELD" => AsmInstr::SetField(need(&toks, 1, "field")?.to_string()),
            "BUILTIN" => {
                let name = need(&toks, 1, "builtin name")?.to_string();
                let argc = need(&toks, 2, "builtin arg count")?
                    .parse::<usize>()
                    .map_err(|_| line_err("bad builtin arg count".to_string()))?;
                AsmInstr::Builtin(name, argc)
            }
            "LOAD_GLOBAL" => AsmInstr::LoadGlobal(need(&toks, 1, "name")?.to_string()),
            "ADD_GLOBAL" => AsmInstr::AddGlobal(need(&toks, 1, "name")?.to_string()),
            "ADD_LOCAL" => AsmInstr::AddLocal(need(&toks, 1, "name")?.to_string()),
            "ADD_GLOBAL_IMM" => AsmInstr::AddGlobalImm(
                need(&toks, 1, "name")?.to_string(),
                parse_frac(need(&toks, 2, "immediate")?)?,
            ),
            "ADD_LOCAL_IMM" => AsmInstr::AddLocalImm(
                need(&toks, 1, "name")?.to_string(),
                parse_frac(need(&toks, 2, "immediate")?)?,
            ),
            "APPEND_GLOBAL" => AsmInstr::AppendGlobal(need(&toks, 1, "name")?.to_string()),
            "APPEND_LOCAL" => AsmInstr::AppendLocal(need(&toks, 1, "name")?.to_string()),
            "LOAD_LOCAL" => AsmInstr::LoadLocal(need(&toks, 1, "name")?.to_string()),
            "STORE_GLOBAL" => AsmInstr::StoreGlobal(need(&toks, 1, "name")?.to_string()),
            "STORE_LOCAL" => AsmInstr::StoreLocal(need(&toks, 1, "name")?.to_string()),
            "ADD" => AsmInstr::Add,
            "SUB" => AsmInstr::Sub,
            "MUL" => AsmInstr::Mul,
            "DIV" => AsmInstr::Div,
            "MOD" => AsmInstr::Mod,
            "POW_OP" => AsmInstr::PowOp,
            "NEG" => AsmInstr::Neg,
            "ABS" => AsmInstr::Abs,
            "MIN" => AsmInstr::Min,
            "MAX" => AsmInstr::Max,
            "SQRT" => AsmInstr::Sqrt,
            "SIN" => AsmInstr::Sin,
            "COS" => AsmInstr::Cos,
            "TAN" => AsmInstr::Tan,
            "ASIN" => AsmInstr::Asin,
            "ACOS" => AsmInstr::Acos,
            "ATAN" => AsmInstr::Atan,
            "SINH" => AsmInstr::Sinh,
            "COSH" => AsmInstr::Cosh,
            "TANH" => AsmInstr::Tanh,
            "ATANH" => AsmInstr::Atanh,
            "EXP" => AsmInstr::Exp,
            "LN" => AsmInstr::Ln,
            "CEIL" => AsmInstr::Ceil,
            "ROUND" => AsmInstr::Round,
            "SIGN" => AsmInstr::Sign,
            "CONJ" => AsmInstr::Conj,
            "RE" => AsmInstr::Re,
            "IM" => AsmInstr::Im,
            "ARG" => AsmInstr::Arg,
            "NORM_SQ" => AsmInstr::NormSq,
            "CIS_TURNS" => AsmInstr::CisTurns,
            "SPINOR_U" => AsmInstr::SpinorU,
            "ATAN2" => AsmInstr::Atan2,
            "COMPLEX" => AsmInstr::Complex,
            "POLAR" => AsmInstr::Polar,
            "GAMMA" => AsmInstr::Gamma,
            "RAPIDITY" => AsmInstr::Rapidity,
            "LORENTZ_T" => AsmInstr::LorentzT,
            "LORENTZ_X" => AsmInstr::LorentzX,
            "GORDON_TX" => AsmInstr::GordonTx,
            "GORDON_XX" => AsmInstr::GordonXX,
            "GORDON_DET" => AsmInstr::GordonDet,
            "MINKOWSKI_DOT1" => AsmInstr::MinkowskiDot1,
            "GEODESIC_INTERVAL" => AsmInstr::GeodesicInterval,
            "NEWTONIAN_PHI" => AsmInstr::NewtonianPhi,
            "ESCAPE_VELOCITY" => AsmInstr::EscapeVelocity,
            "ORBITAL_VELOCITY" => AsmInstr::OrbitalVelocity,
            "SCHWARZSCHILD_RADIUS" => AsmInstr::SchwarzschildRadius,
            "NORM2" => AsmInstr::Norm2,
            "NORM3" => AsmInstr::Norm3,
            "DOT2" => AsmInstr::Dot2,
            "DIST2" => AsmInstr::Dist2,
            "CROSS2" => AsmInstr::Cross2,
            "CROSS_X" => AsmInstr::CrossX,
            "CROSS_Y" => AsmInstr::CrossY,
            "CROSS_Z" => AsmInstr::CrossZ,
            "GRAM_DET2" => AsmInstr::GramDet2,
            "DOT3" => AsmInstr::Dot3,
            "DIST3" => AsmInstr::Dist3,
            "DET3" => AsmInstr::Det3,
            "DET4" => AsmInstr::Det4,
            "DET_N" => AsmInstr::DetN,
            "DOT_N" => AsmInstr::DotN,
            "MINKOWSKI_DOT4" => AsmInstr::MinkowskiDot4,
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
            "LORENTZ_FORCE" => AsmInstr::LorentzForce,
            "LORENTZ_POWER" => AsmInstr::LorentzPower,
            "CHARGE_FLUX" => AsmInstr::ChargeFlux,
            "WILSON_LOOP" => AsmInstr::WilsonLoop,
            "HYPERCHARGE" => AsmInstr::Hypercharge,
            "WEAK_CHARGE" => AsmInstr::WeakCharge,
            "COLOR_SINGLET" => AsmInstr::ColorSinglet,
            "COLOR_TRIALITY" => AsmInstr::ColorTriality,
            "TIDAL_GRADIENT" => AsmInstr::TidalGradient,
            "PHASE_CANON" => AsmInstr::PhaseCanon,
            "PHASE_WINDING" => AsmInstr::PhaseWinding,
            "PHASE_ORDER" => AsmInstr::PhaseOrder,
            "PHASE_CONJ" => AsmInstr::PhaseConj,
            "PHASE_MAJORANA" => AsmInstr::PhaseMajorana,
            "PHASE_DIFF" => AsmInstr::PhaseDiff,
            "PHASE_QUANTIZED" => AsmInstr::PhaseQuantized,
            "FLAVOR_OSC" => AsmInstr::FlavorOsc,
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
            _ => match parse_cmp_jump_op(&op, &toks).map_err(|e| line_err(e.message))? {
                Some(ins) => ins,
                None => return Err(line_err(format!("unknown assembly instruction {op:?}"))),
            },
        };
        instrs.push(ins);
    }
    Ok(instrs)
}

// ───────────────────────────── 相位振动数学辅助函数 ─────────────────────────────

fn closure_sign(t: Fraction) -> Fraction {
    // 相位以圈数计（theta / 2pi）。闭环相位的 2*t
    // 为整数：整数圈为玻色型（+1），半整数圈为
    // 费米型（-1），其他相位为开相位（0）。
    if t.is_integer() {
        Fraction::one()
    } else if t.is_half_integer() {
        -Fraction::one()
    } else {
        Fraction::zero()
    }
}

fn threshold_value(sigma: Fraction) -> Result<Fraction, LangError> {
    let three_sigma = Fraction::from_i128(3) * sigma;
    let denom = Fraction::one() + three_sigma.clone();
    if denom.is_zero() {
        return Err(LangError::new("threshold is undefined when 1 + 3*sigma = 0"));
    }
    Ok(three_sigma / denom)
}

fn floor_fraction(x: Fraction) -> Result<Fraction, LangError> {
    x.to_floor().map_err(LangError::new)
}

fn pow_fraction(base: Fraction, exp: Fraction) -> Result<Fraction, LangError> {
    let n = exp.to_nonneg_integer(10000).map_err(|_| {
        LangError::new(format!(
            "pow exponent must be a non-negative integer <= 10000, got {}",
            exp.display_exact()
        ))
    })?;
    if n > 0 && base.bit_len().saturating_mul(n) > MAX_RATIONAL_BITS {
        return Err(LangError::new(format!(
            "power result would exceed {MAX_RATIONAL_BITS} bits"
        )));
    }
    Ok(base.pow_int(n))
}

fn min_sign_depth(l: Fraction, d: Fraction) -> Result<Fraction, LangError> {
    let lv = l
        .to_nonneg_integer(usize::MAX)
        .map_err(|_| LangError::new("min_depth requires non-negative integer L"))?;
    let dv = d
        .to_nonneg_integer(usize::MAX)
        .map_err(|_| LangError::new("min_depth requires non-negative integer d"))?;
    if dv > 10000 {
        return Err(LangError::new("min_depth requires d <= 10000"));
    }
    let target = Fraction::from_i128(lv as i128).pow_int(dv);
    let mut n = 0i128;
    let mut cap = Fraction::one();
    while cap < target {
        if n >= 10000 {
            return Err(LangError::new("min_depth exceeds limit 10000"));
        }
        cap = cap.clone() + cap;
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
    let modes = n.clone() * (n - Fraction::one()) / Fraction::from_i128(2);
    Ok(factor * modes)
}

fn pop_value(stack: &mut Vec<Value>) -> Result<Value, LangError> {
    stack
        .pop()
        .ok_or_else(|| LangError::new("stack underflow".to_string()))
}

fn pop_num(stack: &mut Vec<Value>) -> Result<Fraction, LangError> {
    pop_value(stack)?
        .into_number()
        .map_err(LangError::new)
}


fn pop_n_values(stack: &mut Vec<Value>, n: usize) -> Result<Vec<Value>, LangError> {
    if stack.len() < n {
        return Err(LangError::new("stack underflow"));
    }
    let start = stack.len() - n;
    Ok(stack.drain(start..).collect())
}

fn pop_n(stack: &mut Vec<Value>, n: usize) -> Result<Vec<Fraction>, LangError> {
    let vals = pop_n_values(stack, n)?;
    vals.into_iter()
        .map(|v| v.into_number().map_err(LangError::new))
        .collect()
}


fn require_real(x: &Fraction, what: &str) -> Result<f64, LangError> {
    if x.is_real() {
        Ok(x.to_f64())
    } else {
        Err(LangError::new(format!("{what} requires a real number, got {}", x.display_exact())))
    }
}

fn cis_turns_value(turns: Fraction, scale: f64, what: &str) -> Result<Fraction, LangError> {
    let t = require_real(&turns, what)?;
    let angle = t * scale;
    let snap = |x: f64| -> f64 {
        if x.abs() < 1e-15 {
            0.0
        } else if (x - 1.0).abs() < 1e-15 {
            1.0
        } else if (x + 1.0).abs() < 1e-15 {
            -1.0
        } else {
            x
        }
    };
    Ok(Fraction::complex(snap(angle.cos()), snap(angle.sin())))
}

fn det3_slice(m: &[Fraction]) -> Fraction {
    // 行优先 3x3 矩阵
    let a = m[0].clone(); let b = m[1].clone(); let c = m[2].clone();
    let d = m[3].clone(); let e = m[4].clone(); let f = m[5].clone();
    let g = m[6].clone(); let h = m[7].clone(); let i = m[8].clone();
    a * (e.clone() * i.clone() - f.clone() * h.clone())
        - b * (d.clone() * i - f * g.clone())
        + c * (d * h - e.clone() * g)
}

fn det4_slice(m: &[Fraction]) -> Fraction {
    // 按第一行展开并使用 3x3 子式
    let mut total = Fraction::zero();
    for col in 0..4 {
        let mut minor = Vec::with_capacity(9);
        for r in 1..4 {
            for c in 0..4 {
                if c != col {
                    minor.push(m[r * 4 + c].clone());
                }
            }
        }
        let term = m[col].clone() * det3_slice(&minor);
        if col % 2 == 0 {
            total = total + term;
        } else {
            total = total - term;
        }
    }
    total
}

fn det_matrix(m: &[Fraction], n: usize) -> Fraction {
    if n == 0 {
        return Fraction::one();
    }
    let mut a: Vec<Vec<Fraction>> = (0..n)
        .map(|r| m[r * n..(r + 1) * n].to_vec())
        .collect();
    let mut sign = 1i32;
    for col in 0..n {
        let mut pivot = None;
        for r in col..n {
            if !a[r][col].is_zero() {
                pivot = Some(r);
                break;
            }
        }
        let Some(p) = pivot else {
            return Fraction::zero();
        };
        if p != col {
            a.swap(p, col);
            sign = -sign;
        }
        let pivot_val = a[col][col].clone();
        for r in (col + 1)..n {
            if a[r][col].is_zero() {
                continue;
            }
            let factor = match a[r][col].clone().checked_div(&pivot_val) {
                Ok(v) => v,
                Err(_) => return Fraction::zero(),
            };
            for c in col..n {
                let term = factor.clone() * a[col][c].clone();
                a[r][c] = a[r][c].clone() - term;
            }
        }
    }
    let mut det = Fraction::one();
    for i in 0..n {
        det = det * a[i][i].clone();
    }
    if sign < 0 {
        -det
    } else {
        det
    }
}

fn gamma_value(v: &Fraction, c: &Fraction) -> Result<Fraction, LangError> {
    let vf = require_real(v, "gamma")?;
    let cf = require_real(c, "gamma")?;
    if cf == 0.0 {
        return Err(LangError::new("gamma requires c != 0"));
    }
    let beta = vf / cf;
    let rad = 1.0 - beta * beta;
    if rad == 0.0 {
        return Err(LangError::new("gamma is undefined at v = +-c"));
    }
    if rad > 0.0 {
        Ok(Fraction::from_float(1.0 / rad.sqrt()))
    } else {
        // 对质量模式而言 v > c 不物理，但仍保留精确复数分支。
        let root = Fraction::from_float(rad).sqrt().map_err(LangError::new)?;
        Ok(Fraction::from_float(1.0) / root)
    }
}

fn lorentz_transform(t: &Fraction, x: &Fraction, v: &Fraction, c: &Fraction, time_out: bool) -> Result<Fraction, LangError> {
    let tf = require_real(t, "lorentz transform")?;
    let xf = require_real(x, "lorentz transform")?;
    let vf = require_real(v, "lorentz transform")?;
    let cf = require_real(c, "lorentz transform")?;
    if cf == 0.0 {
        return Err(LangError::new("lorentz transform requires c != 0"));
    }
    let beta = vf / cf;
    let gamma = 1.0 / (1.0 - beta * beta).sqrt();
    let out = if time_out {
        gamma * (tf - vf * xf / (cf * cf))
    } else {
        gamma * (xf - vf * tf)
    };
    if out.is_finite() {
        Ok(Fraction::from_float(out))
    } else {
        Err(LangError::new("lorentz transform is non-finite (requires |v| < c)"))
    }
}

// ───────────────────────────── 虚拟机 ─────────────────────────────

#[derive(Clone, Debug, Default)]
pub struct VmResult {
    pub fields: BTreeMap<String, Vec<Fraction>>,
    pub snapshots: BTreeMap<String, Vec<Fraction>>,
    pub mus: BTreeMap<String, Fraction>,
    pub cost: Fraction,
    pub steps: usize,
    /// 实际执行的 VM 指令条数（用于性能分析与基准报告）。
    pub instructions: usize,
    pub outputs: Vec<String>,
    pub warnings: Vec<String>,
    pub ledger: Vec<BTreeMap<String, String>>,
}

#[derive(Default)]
struct FnvHasher(u64);

impl Hasher for FnvHasher {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        let mut h = if self.0 == 0 {
            0xcbf29ce484222325
        } else {
            self.0
        };
        for b in bytes {
            h ^= *b as u64;
            h = h.wrapping_mul(0x100000001b3);
        }
        self.0 = h;
    }
}

type FastMap<V> = HashMap<String, V, BuildHasherDefault<FnvHasher>>;

struct Frame {
    return_pc: usize,
    locals: FastMap<Value>,
}

#[derive(Clone, Debug)]
pub struct VmConfig {
    pub max_steps: usize,
    pub max_stack: usize,
    pub max_call_depth: usize,
    pub max_outputs: usize,
    pub max_value_bits: usize,
}

impl Default for VmConfig {
    fn default() -> Self {
        Self {
            max_steps: 1_000_000,
            max_stack: 65_536,
            max_call_depth: 512,
            max_outputs: 100_000,
            max_value_bits: MAX_RATIONAL_BITS,
        }
    }
}

impl VmConfig {
    pub fn from_env() -> Self {
        let mut cfg = Self::default();
        if let Ok(v) = std::env::var("LUCK_MAX_STEPS") {
            if let Ok(n) = v.parse::<usize>() {
                cfg.max_steps = n.max(1);
            }
        }
        if let Ok(v) = std::env::var("LUCK_MAX_STACK") {
            if let Ok(n) = v.parse::<usize>() {
                cfg.max_stack = n.max(16);
            }
        }
        if let Ok(v) = std::env::var("LUCK_MAX_CALL_DEPTH") {
            if let Ok(n) = v.parse::<usize>() {
                cfg.max_call_depth = n.max(1);
            }
        }
        if let Ok(v) = std::env::var("LUCK_MAX_OUTPUTS") {
            if let Ok(n) = v.parse::<usize>() {
                cfg.max_outputs = n.max(1);
            }
        }
        if let Ok(v) = std::env::var("LUCK_MAX_VALUE_BITS") {
            if let Ok(n) = v.parse::<usize>() {
                cfg.max_value_bits = n.max(64);
            }
        }
        cfg
    }
}

pub fn run_asm(instrs: &[AsmInstr]) -> Result<VmResult, LangError> {
    run_asm_with_config(instrs, &VmConfig::from_env())
}

/// 与内建 `len` 相同的长度语义（供 LOCAL_LEN 超级指令复用）。
fn value_len(v: &Value) -> Result<usize, String> {
    match v {
        Value::String(s) => Ok(s.char_len()),
        Value::Array(a) => Ok(a.len()),
        Value::Struct(_, f) => Ok(f.len()),
        Value::Tensor(t) => Ok(t.data.len()),
        Value::Phase(p) => Ok(p.direction.len()),
        Value::Section { normal, .. } => Ok(normal.len()),
        Value::Number(_) => Err("len is not defined for a scalar number".to_string()),
    }
}

fn compare_values(a: &Value, b: &Value, kind: CmpKind) -> Result<Value, LangError> {
    use std::cmp::Ordering;
    let out = match kind {
        CmpKind::Eq => *a == *b,
        CmpKind::Ne => *a != *b,
        CmpKind::Lt => ops::order_values(a, b).map_err(LangError::new)? == Ordering::Less,
        CmpKind::Le => ops::order_values(a, b).map_err(LangError::new)? != Ordering::Greater,
        CmpKind::Gt => ops::order_values(a, b).map_err(LangError::new)? == Ordering::Greater,
        CmpKind::Ge => ops::order_values(a, b).map_err(LangError::new)? != Ordering::Less,
    };
    Ok(Value::bool(out))
}

/// 链接后的 Luck-ASM 内部执行镜像：保留 Luck-ASM 文本为权威格式，
/// 同时把标签、跳转目标、函数入口与表结构预解析为只读元数据。
/// 缓存/反序列化仍走 `parse_asm` + `verify_asm`，执行时不再重复扫描。
#[derive(Clone, Debug)]
pub struct LinkedAsm {
    instrs: Vec<AsmInstr>,
    jump_targets: Vec<Option<usize>>,
    funcs: BTreeMap<String, Vec<String>>,
    func_entries: BTreeMap<String, Option<usize>>,
    labels: BTreeMap<String, usize>,
}

impl LinkedAsm {
    /// 链接镜像中的指令条数（只读查询，不能在验证后篡改指令）。
    pub fn instruction_count(&self) -> usize {
        self.instrs.len()
    }

    /// 链接镜像中的标签数量。
    pub fn label_count(&self) -> usize {
        self.labels.len()
    }
}

fn compute_link_maps(
    instrs: &[AsmInstr],
) -> (
    BTreeMap<String, usize>,
    BTreeMap<String, Vec<String>>,
    Vec<Option<usize>>,
    BTreeMap<String, Option<usize>>,
) {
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
    // 预解析跳转目标与函数入口，避免热循环中每次跳转都做字符串查找/拼接。
    let mut jump_targets: Vec<Option<usize>> = vec![None; instrs.len()];
    for (idx, ins) in instrs.iter().enumerate() {
        let label = match ins {
            AsmInstr::Jmp(label) | AsmInstr::Jz(label) | AsmInstr::Jnz(label) => label,
            AsmInstr::CmpLocalJump { target, .. }
            | AsmInstr::CmpGlobalJump { target, .. }
            | AsmInstr::CmpLocalLocalJump { target, .. }
            | AsmInstr::CmpLocalLenJump { target, .. }
            | AsmInstr::CmpGlobalLenJump { target, .. }
            | AsmInstr::CmpLocalGlobalLenJump { target, .. }
            | AsmInstr::LocalEqStrJump { target, .. }
            | AsmInstr::EqStrJump { target, .. }
            | AsmInstr::IndexGlobalEqStrJump { target, .. }
            | AsmInstr::IndexGlobalStoreEqStrJump { target, .. }
            | AsmInstr::CharClassStoreCmpJump { target, .. }
            | AsmInstr::LocalLenNonzeroJump { target, .. }
            | AsmInstr::StoreLocalCmpJump { target, .. }
            | AsmInstr::StoreLocalEqStrJump { target, .. } => target,
            _ => continue,
        };
        jump_targets[idx] = labels.get(label).copied();
    }
    let mut func_entries: BTreeMap<String, Option<usize>> = BTreeMap::new();
    for name in funcs.keys() {
        let fn_label = format!("fn_{name}");
        let target = labels
            .get(&fn_label)
            .or_else(|| labels.get(name))
            .copied();
        func_entries.insert(name.clone(), target);
    }
    (labels, funcs, jump_targets, func_entries)
}

/// 静态验证并链接 Luck-ASM 为可复用的内部执行镜像。
pub fn link_asm(instrs: &[AsmInstr]) -> Result<LinkedAsm, LangError> {
    verify_asm(instrs)?;
    Ok(link_verified(instrs))
}

/// 对已经通过 `verify_asm` 的指令构建链接镜像；供编译/执行管线内部复用。
pub(crate) fn link_verified(instrs: &[AsmInstr]) -> LinkedAsm {
    let (labels, funcs, jump_targets, func_entries) = compute_link_maps(instrs);
    LinkedAsm {
        instrs: instrs.to_vec(),
        jump_targets,
        funcs,
        func_entries,
        labels,
    }
}

/// 直接在已链接镜像上执行（保留相同资源限制与虚拟表语义）。
pub fn run_linked(link: &LinkedAsm) -> Result<VmResult, LangError> {
    run_linked_with_config(link, &VmConfig::from_env())
}

/// 在已链接镜像上按显式配置执行（供资源限制与差分测试复用）。
pub fn run_linked_with_config(link: &LinkedAsm, config: &VmConfig) -> Result<VmResult, LangError> {
    run_vm_with_link(
        &link.instrs,
        config,
        &link.jump_targets,
        &link.funcs,
        &link.func_entries,
    )
}

pub fn run_asm_with_config(instrs: &[AsmInstr], config: &VmConfig) -> Result<VmResult, LangError> {
    let (_, funcs, jump_targets, func_entries) = compute_link_maps(instrs);
    run_vm_with_link(instrs, config, &jump_targets, &funcs, &func_entries)
}

fn run_vm_with_link(
    instrs: &[AsmInstr],
    config: &VmConfig,
    jump_targets: &[Option<usize>],
    funcs: &BTreeMap<String, Vec<String>>,
    func_entries: &BTreeMap<String, Option<usize>>,
) -> Result<VmResult, LangError> {
    let mut fields: FastMap<Rc<Vec<Fraction>>> = FastMap::default();
    let mut regions: FastMap<Vec<usize>> = FastMap::default();
    let mut snapshots: FastMap<Rc<Vec<Fraction>>> = FastMap::default();
    let mut mus: FastMap<Fraction> = FastMap::default();
    let mut globals: FastMap<Value> = FastMap::default();
    let mut kappa = Fraction::one();
    let mut cost = Fraction::zero();
    let mut steps = 0usize;
    let mut outputs: Vec<String> = Vec::new();
    let mut warnings: Vec<String> = Vec::new();
    let mut ledger: Vec<BTreeMap<String, String>> = Vec::new();
    let mut stack: Vec<Value> = Vec::new();
    let mut frames: Vec<Frame> = Vec::new();
    let mut pc = 0usize;
    let mut executed = 0usize;
    // 可选执行剖面：LUCK_PROFILE=1 时按 pc 统计执行次数，结束时输出热指令到 stderr。
    let profile = std::env::var("LUCK_PROFILE").is_ok();
    let mut pc_counts: Vec<u64> = if profile { vec![0; instrs.len()] } else { Vec::new() };
    // 可选时间采样（LUCK_SAMPLE=1）：粗粒度归因到上次执行的 pc，定位"指令少但慢"的热点。
    let sample = std::env::var("LUCK_SAMPLE").is_ok();
    let mut time_by_pc: BTreeMap<usize, u128> = BTreeMap::new();
    let mut last_sample = std::time::Instant::now();
    let mut prev_sample_pc: usize = usize::MAX;
    let default_field = "flow".to_string();

    let err = |msg: String| LangError::new(msg);

    while pc < instrs.len() {
        // LABEL 在运行时只是空操作：直接跳过，不占指令计数也不走 dispatch。
        while matches!(instrs[pc], AsmInstr::Label(_)) {
            pc += 1;
            if pc >= instrs.len() {
                break;
            }
        }
        if pc >= instrs.len() {
            break;
        }
        executed += 1;
        if profile {
            pc_counts[pc] += 1;
        }
        if sample {
            let now = std::time::Instant::now();
            if prev_sample_pc != usize::MAX {
                let dt = now.duration_since(last_sample).as_nanos();
                if dt > 2000 {
                    *time_by_pc.entry(prev_sample_pc).or_insert(0) += dt;
                }
            }
            last_sample = now;
            prev_sample_pc = pc;
        }
        if executed > config.max_steps {
            return Err(err(format!(
                "execution step limit exceeded ({} instructions); set LUCK_MAX_STEPS to raise",
                config.max_steps
            )));
        }
        if stack.len() > config.max_stack {
            return Err(err(format!(
                "stack limit exceeded ({} values); set LUCK_MAX_STACK to raise",
                config.max_stack
            )));
        }
        // 数值位长上限只对精确数值检查（文档语义即 max_value_bits 约束有理数）；
        // 原实现每步对栈顶做 value_bit_len，栈顶是大数组/字符串时是 O(元素数) 扫描，
        // 让每条指令都变慢。只检查 Number，检查成本 O(1)。
        if let Some(Value::Number(top)) = stack.last() {
            if top.bit_len() > config.max_value_bits {
                return Err(err(format!(
                    "value size limit exceeded ({} bits > {}); set LUCK_MAX_VALUE_BITS to raise",
                    top.bit_len(),
                    config.max_value_bits
                )));
            }
        }
        let pc_here = pc;
        let ins = &instrs[pc];
        pc += 1;
        match ins {
            AsmInstr::Field(name, values) => {
                if fields.contains_key(name) {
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
                fields.insert(name.clone(), Rc::new(values.clone()));
            }
            AsmInstr::Region(name, indices) => {
                if regions.contains_key(name) {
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
                regions.insert(name.clone(), indices.clone());
            }
            AsmInstr::Snapshot(name, source) => {
                if snapshots.contains_key(name) {
                    return Err(err(format!("duplicate snapshot {name:?}")));
                }
                let src = fields
                    .get(source)
                    .ok_or_else(|| err(format!("unknown field {source:?}")))?;
                snapshots.insert(name.clone(), src.clone());
            }
            AsmInstr::Mu(name, value) => {
                if mus.contains_key(name) {
                    return Err(err(format!("duplicate mu state {name:?}")));
                }
                mus.insert(name.clone(), value.clone());
            }
            AsmInstr::Kappa(v) => {
                if v <= &Fraction::zero() {
                    return Err(err("kappa must be > 0".to_string()));
                }
                kappa = v.clone();
            }
            AsmInstr::Flatten(region, field_name) => {
                let reg = regions
                    .get(region)
                    .cloned()
                    .ok_or_else(|| err(format!("unknown region {region:?}")))?;
                if reg.is_empty() {
                    return Err(err(format!("region {region:?} is empty")));
                }
                let fname = field_name.as_deref().unwrap_or(default_field.as_str());
                let values = fields
                    .get(fname)
                    .cloned()
                    .ok_or_else(|| err(format!("unknown field {fname:?}")))?;
                if let Some(bad) = reg.iter().copied().find(|i| *i >= values.len()) {
                    return Err(err(format!("region {region:?} index {bad} out of bounds")));
                }
                let q_before = fluctuation_energy(&reg, &values);
                let cost_added = kappa.clone() * q_before.clone() / Fraction::from_i128(2);
                cost = cost + cost_added.clone();
                let mean = region_mean(&reg, &values);
                drop(values);
                // 写时复制：没有 snapshot 共享时原地修改；有 snapshot 时只克隆一次。
                let slot = fields
                    .get_mut(fname)
                    .ok_or_else(|| err(format!("unknown field {fname:?}")))?;
                let new_values: &mut Vec<Fraction> = Rc::make_mut(slot);
                for &i in &reg {
                    new_values[i] = mean.clone();
                }
                steps += 1;
                let mut entry = BTreeMap::new();
                entry.insert("step".to_string(), steps.to_string());
                entry.insert("op".to_string(), "flatten".to_string());
                entry.insert("region".to_string(), region.clone());
                entry.insert("field".to_string(), fname.to_string());
                entry.insert("Q_before".to_string(), q_before.display_exact());
                entry.insert("cost".to_string(), cost_added.display_exact());
                entry.insert("field_after".to_string(), fmt_field(&new_values));
                ledger.push(entry);
            }
            AsmInstr::Update(mu_name, region, snapshot, field_name) => {
                let mu_before = mus
                    .get(mu_name)
                    .cloned()
                    .ok_or_else(|| err(format!("unknown mu state {mu_name:?}")))?;
                let ref_vals = snapshots
                    .get(snapshot)
                    .cloned()
                    .ok_or_else(|| err(format!("unknown snapshot {snapshot:?}")))?;
                let reg = regions
                    .get(region)
                    .cloned()
                    .ok_or_else(|| err(format!("unknown region {region:?}")))?;
                let fname = field_name.as_deref().unwrap_or(default_field.as_str());
                let values = fields
                    .get(fname)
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
                let eta = Fraction::one() - q.clone() / q0.clone();
                let mu_after = mu_before.clone() + eta.clone() * (Fraction::one() - mu_before.clone());
                if eta < Fraction::zero() || eta > Fraction::one() {
                    warnings.push(format!(
                        "η={} outside [0,1] for update {mu_name}; the μ update formula is still evaluated, but check the control order/model",
                        eta.display_exact()
                    ));
                }
                if mu_after < Fraction::zero() || mu_after > Fraction::one() {
                    warnings.push(format!("μ={} leaves the [0,1] window", mu_after.display_exact()));
                }
                mus.insert(mu_name.clone(), mu_after.clone());
                steps += 1;
                let mut entry = BTreeMap::new();
                entry.insert("step".to_string(), steps.to_string());
                entry.insert("op".to_string(), "update".to_string());
                entry.insert("mu".to_string(), mu_name.clone());
                entry.insert("region".to_string(), region.clone());
                entry.insert("snapshot".to_string(), snapshot.clone());
                entry.insert("Q".to_string(), q.display_exact());
                entry.insert("Q_ref".to_string(), q0.display_exact());
                entry.insert("eta".to_string(), eta.display_exact());
                entry.insert("mu_before".to_string(), mu_before.display_exact());
                entry.insert("mu_after".to_string(), mu_after.display_exact());
                ledger.push(entry);
            }
            AsmInstr::Push(v) => stack.push(Value::Number(v.clone())),
            AsmInstr::PushString(v) => stack.push(Value::string(v.clone())),
            AsmInstr::LoadField(name) => {
                let values = fields
                    .get(name)
                    .cloned()
                    .ok_or_else(|| err(format!("unknown field {name:?}")))?;
                stack.push(Value::array(values.iter().cloned().map(Value::Number).collect()));
            }
            AsmInstr::MakeArray(n) => {
                let items = pop_n_values(&mut stack, *n)?;
                stack.push(Value::array(items));
            }
            AsmInstr::MakeStruct(name, keys) => {
                let values = pop_n_values(&mut stack, keys.len())?;
                let mut map = BTreeMap::new();
                for (k, v) in keys.iter().cloned().zip(values.into_iter()) {
                    map.insert(k, v);
                }
                stack.push(Value::Struct(name.clone(), map));
            }
            AsmInstr::IndexGet => {
                let index = pop_value(&mut stack)?;
                let target = pop_value(&mut stack)?;
                stack.push(ops::index_value(target, index).map_err(LangError::new)?);
            }
            AsmInstr::PhaseAlong => {
                let direction = pop_value(&mut stack)?;
                let turns = pop_value(&mut stack)?;
                stack.push(
                    ops::call_builtin("phase_along", vec![turns, direction])
                        .map_err(LangError::new)?,
                );
            }
            AsmInstr::SetField(name) => {
                let v = pop_value(&mut stack)?;
                let values = ops::value_to_field_values(v).map_err(LangError::new)?;
                let existing_len = fields
                    .get(name)
                    .map(|x| x.len())
                    .ok_or_else(|| err(format!("unknown field {name:?}")))?;
                if values.len() != existing_len {
                    return Err(err(format!(
                        "set field {name}: got {} values, expected {existing_len}",
                        values.len()
                    )));
                }
                fields.insert(name.clone(), Rc::new(values.clone()));
                steps += 1;
                let mut entry = BTreeMap::new();
                entry.insert("step".to_string(), steps.to_string());
                entry.insert("op".to_string(), "set_field".to_string());
                entry.insert("field".to_string(), name.clone());
                entry.insert("field_after".to_string(), fmt_field(&values));
                ledger.push(entry);
            }
            AsmInstr::Builtin(name, argc) => {
                let args = pop_n_values(&mut stack, *argc)?;
                let out = ops::call_builtin(name, args).map_err(LangError::new)?;
                stack.push(out);
            }
            AsmInstr::LoadGlobal(name) => {
                let v = globals
                    .get(name)
                    .cloned()
                    .ok_or_else(|| err(format!("unknown variable {name:?}")))?;
                stack.push(v);
            }
            AsmInstr::LoadLocalPair(a, b) => {
                let frame = frames.last().ok_or_else(|| err("LOAD_LOCAL outside function".to_string()))?;
                let va = frame
                    .locals
                    .get(a)
                    .cloned()
                    .ok_or_else(|| err(format!("unknown local variable {a:?}")))?;
                let vb = frame
                    .locals
                    .get(b)
                    .cloned()
                    .ok_or_else(|| err(format!("unknown local variable {b:?}")))?;
                stack.push(va);
                stack.push(vb);
            }
            AsmInstr::LoadLocal(name) => {
                let frame = frames.last().ok_or_else(|| err("LOAD_LOCAL outside function".to_string()))?;
                let v = frame
                    .locals
                    .get(name)
                    .cloned()
                    .ok_or_else(|| err(format!("unknown local variable {name:?}")))?;
                stack.push(v);
            }
            AsmInstr::AppendGlobal(name) | AsmInstr::AppendLocal(name) => {
                let v = pop_value(&mut stack)?;
                let slot: &mut Value = match ins {
                    AsmInstr::AppendGlobal(_) => globals
                        .get_mut(name)
                        .ok_or_else(|| err(format!("unknown variable {name:?}")))?,
                    _ => {
                        let frame = frames
                            .last_mut()
                            .ok_or_else(|| err("APPEND_LOCAL outside function".to_string()))?;
                        frame
                            .locals
                            .get_mut(name)
                            .ok_or_else(|| err(format!("unknown local variable {name:?}")))? 
                    }
                };
                match &mut *slot {
                    Value::Array(cur) => Rc::make_mut(cur).push(v),
                    other => {
                        return Err(err(format!(
                            "append requires an array, got {}",
                            other.type_name()
                        )))
                    }
                }
            }
            AsmInstr::AddGlobal(name) | AsmInstr::AddLocal(name) => {
                let rhs = pop_value(&mut stack)?;
                let slot: &mut Value = match ins {
                    AsmInstr::AddGlobal(_) => globals
                        .get_mut(name)
                        .ok_or_else(|| err(format!("unknown variable {name:?}")))?,
                    _ => {
                        let frame = frames
                            .last_mut()
                            .ok_or_else(|| err("ADD_LOCAL outside function".to_string()))?;
                        frame
                            .locals
                            .get_mut(name)
                            .ok_or_else(|| err(format!("unknown local variable {name:?}")))? 
                    }
                };
                if let (Value::String(cur), Value::String(rhs_s)) = (&mut *slot, &rhs) {
                    // 就地追加：X = X + Y 的字符串累加从 O(n^2) 拷贝降到 O(n) 摊还。
                    std::rc::Rc::make_mut(cur).push_str(rhs_s.as_str());
                } else {
                    let old = slot.clone();
                    *slot = ops::add_values(old, rhs).map_err(LangError::new)?;
                }
            }
            AsmInstr::AddGlobalImm(name, imm) | AsmInstr::AddLocalImm(name, imm) => {
                let rhs = Value::Number(imm.clone());
                let slot: &mut Value = match ins {
                    AsmInstr::AddGlobalImm(..) => globals
                        .get_mut(name)
                        .ok_or_else(|| err(format!("unknown variable {name:?}")))?,
                    _ => {
                        let frame = frames
                            .last_mut()
                            .ok_or_else(|| err("ADD_LOCAL_IMM outside function".to_string()))?;
                        frame
                            .locals
                            .get_mut(name)
                            .ok_or_else(|| err(format!("unknown local variable {name:?}")))? 
                    }
                };
                let old = slot.clone();
                *slot = ops::add_values(old, rhs).map_err(LangError::new)?;
            }
            AsmInstr::IndexGlobalEqStrJump { table, index, lit, jump_if_true, target } => {
                let tv = globals
                    .get(table)
                    .cloned()
                    .ok_or_else(|| err(format!("unknown variable {table:?}")))?;
                let iv = globals
                    .get(index)
                    .cloned()
                    .ok_or_else(|| err(format!("unknown variable {index:?}")))?;
                let v = ops::index_value(tv, iv).map_err(LangError::new)?;
                let eq = v == Value::string(lit.clone());
                if eq == *jump_if_true {
                    pc = jump_targets[pc_here]
                        .ok_or_else(|| err(format!("unknown label {target:?}")))?;
                }
            }
            AsmInstr::CmpLocal(name, kind, imm) => {
                let frame = frames.last().ok_or_else(|| err("LOCAL_CMP outside function".to_string()))?;
                let v = frame
                    .locals
                    .get(name)
                    .ok_or_else(|| err(format!("unknown local variable {name:?}")))?;
                stack.push(compare_values(v, &Value::Number(imm.clone()), *kind)?);
            }
            AsmInstr::CmpGlobal(name, kind, imm) => {
                let v = globals
                    .get(name)
                    .ok_or_else(|| err(format!("unknown variable {name:?}")))?;
                stack.push(compare_values(v, &Value::Number(imm.clone()), *kind)?);
            }
            AsmInstr::LocalEqStr(name, lit) => {
                let frame = frames.last().ok_or_else(|| err("LOAD_LOCAL outside function".to_string()))?;
                let v = frame
                    .locals
                    .get(name)
                    .ok_or_else(|| err(format!("unknown local variable {name:?}")))?;
                stack.push(Value::bool(*v == Value::string(lit.clone())));
            }
            AsmInstr::GlobalEqStr(name, lit) => {
                let v = globals
                    .get(name)
                    .ok_or_else(|| err(format!("unknown variable {name:?}")))?;
                stack.push(Value::bool(*v == Value::string(lit.clone())));
            }
            AsmInstr::EqStr(lit) => {
                let v = pop_value(&mut stack)?;
                stack.push(Value::bool(v == Value::string(lit.clone())));
            }
            AsmInstr::CmpLocalJump { name, kind, imm, jump_if_true, target } => {
                let frame = frames.last().ok_or_else(|| err("LOCAL_JUMP outside function".to_string()))?;
                let v = frame
                    .locals
                    .get(name)
                    .ok_or_else(|| err(format!("unknown local variable {name:?}")))?;
                let c = compare_values(v, &Value::Number(imm.clone()), *kind)?;
                if c.truthy() == *jump_if_true {
                    pc = jump_targets[pc_here]
                        .ok_or_else(|| err(format!("unknown label {target:?}")))?;
                }
            }
            AsmInstr::CmpGlobalJump { name, kind, imm, jump_if_true, target } => {
                let v = globals
                    .get(name)
                    .ok_or_else(|| err(format!("unknown variable {name:?}")))?;
                let c = compare_values(v, &Value::Number(imm.clone()), *kind)?;
                if c.truthy() == *jump_if_true {
                    pc = jump_targets[pc_here]
                        .ok_or_else(|| err(format!("unknown label {target:?}")))?;
                }
            }
            AsmInstr::CmpLocalLocalJump { a, kind, b, jump_if_true, target } => {
                let frame = frames.last().ok_or_else(|| err("LOCAL_CMP_J outside function".to_string()))?;
                let va = frame
                    .locals
                    .get(a)
                    .ok_or_else(|| err(format!("unknown local variable {a:?}")))?;
                let vb = frame
                    .locals
                    .get(b)
                    .ok_or_else(|| err(format!("unknown local variable {b:?}")))?;
                let c = compare_values(va, vb, *kind)?;
                if c.truthy() == *jump_if_true {
                    pc = jump_targets[pc_here]
                        .ok_or_else(|| err(format!("unknown label {target:?}")))?;
                }
            }
            AsmInstr::CmpLocalLenJump { a, kind, b, jump_if_true, target } => {
                let frame = frames.last().ok_or_else(|| err("LOCAL_LEN_CMP_J outside function".to_string()))?;
                let va = frame
                    .locals
                    .get(a)
                    .ok_or_else(|| err(format!("unknown local variable {a:?}")))?;
                let vb = frame
                    .locals
                    .get(b)
                    .ok_or_else(|| err(format!("unknown local variable {b:?}")))?;
                let n = value_len(vb).map_err(LangError::new)?;
                let c = compare_values(va, &Value::Number(Fraction::from_i128(n as i128)), *kind)?;
                if c.truthy() == *jump_if_true {
                    pc = jump_targets[pc_here]
                        .ok_or_else(|| err(format!("unknown label {target:?}")))?;
                }
            }
            AsmInstr::CmpGlobalLen { a, kind, b } | AsmInstr::CmpGlobalLenJump { a, kind, b, .. } => {
                let va = globals
                    .get(a)
                    .ok_or_else(|| err(format!("unknown variable {a:?}")))?;
                let vb = globals
                    .get(b)
                    .ok_or_else(|| err(format!("unknown variable {b:?}")))?;
                let n = value_len(vb).map_err(LangError::new)?;
                let c = compare_values(va, &Value::Number(Fraction::from_i128(n as i128)), *kind)?;
                if let AsmInstr::CmpGlobalLenJump { jump_if_true, target, .. } = ins {
                    if c.truthy() == *jump_if_true {
                        pc = jump_targets[pc_here]
                            .ok_or_else(|| err(format!("unknown label {target:?}")))?;
                    }
                } else {
                    stack.push(c);
                }
            }
            AsmInstr::StoreLocalCmpJump { name, kind, imm, jump_if_true, target } => {
                let v = pop_value(&mut stack)?;
                {
                    let frame = frames.last_mut().ok_or_else(|| err("STORE_LOCAL outside function".to_string()))?;
                    frame.locals.insert(name.clone(), v.clone());
                }
                let c = compare_values(&v, &Value::Number(imm.clone()), *kind)?;
                if c.truthy() == *jump_if_true {
                    pc = jump_targets[pc_here]
                        .ok_or_else(|| err(format!("unknown label {target:?}")))?;
                }
            }
            AsmInstr::StoreLocalEqStrJump { name, lit, jump_if_true, target } => {
                let v = pop_value(&mut stack)?;
                {
                    let frame = frames.last_mut().ok_or_else(|| err("STORE_LOCAL outside function".to_string()))?;
                    frame.locals.insert(name.clone(), v.clone());
                }
                let eq = v == Value::string(lit.clone());
                if eq == *jump_if_true {
                    pc = jump_targets[pc_here]
                        .ok_or_else(|| err(format!("unknown label {target:?}")))?;
                }
            }
            AsmInstr::LocalEqStrJump { name, lit, jump_if_true, target } => {
                let frame = frames.last().ok_or_else(|| err("LOAD_LOCAL outside function".to_string()))?;
                let v = frame
                    .locals
                    .get(name)
                    .ok_or_else(|| err(format!("unknown local variable {name:?}")))?;
                let eq = *v == Value::string(lit.clone());
                if eq == *jump_if_true {
                    pc = jump_targets[pc_here]
                        .ok_or_else(|| err(format!("unknown label {target:?}")))?;
                }
            }
            AsmInstr::EqStrJump { lit, jump_if_true, target } => {
                let v = pop_value(&mut stack)?;
                let eq = v == Value::string(lit.clone());
                if eq == *jump_if_true {
                    pc = jump_targets[pc_here]
                        .ok_or_else(|| err(format!("unknown label {target:?}")))?;
                }
            }
            AsmInstr::CmpLocalLocal(a, kind, b) => {
                let frame = frames.last().ok_or_else(|| err("LOCAL_CMP outside function".to_string()))?;
                let va = frame
                    .locals
                    .get(a)
                    .ok_or_else(|| err(format!("unknown local variable {a:?}")))?;
                let vb = frame
                    .locals
                    .get(b)
                    .ok_or_else(|| err(format!("unknown local variable {b:?}")))?;
                stack.push(compare_values(va, vb, *kind)?);
            }
            AsmInstr::CmpLocalLen(a, kind, b) => {
                let frame = frames.last().ok_or_else(|| err("LOCAL_LEN_CMP outside function".to_string()))?;
                let va = frame
                    .locals
                    .get(a)
                    .ok_or_else(|| err(format!("unknown local variable {a:?}")))?;
                let vb = frame
                    .locals
                    .get(b)
                    .ok_or_else(|| err(format!("unknown local variable {b:?}")))?;
                let n = value_len(vb).map_err(LangError::new)?;
                stack.push(compare_values(va, &Value::Number(Fraction::from_i128(n as i128)), *kind)?);
            }
            AsmInstr::IndexLocalLocal(a, b)
            | AsmInstr::IndexGlobalGlobal(a, b)
            | AsmInstr::IndexLocalGlobal(a, b)
            | AsmInstr::IndexGlobalLocal(a, b) => {
                let lookup = |name: &str, local: bool| -> Result<Value, LangError> {
                    if local {
                        let frame = frames.last().ok_or_else(|| err(format!("unknown local variable {name:?}")))?;
                        frame
                            .locals
                            .get(name)
                            .cloned()
                            .ok_or_else(|| err(format!("unknown local variable {name:?}")))
                    } else {
                        globals
                            .get(name)
                            .cloned()
                            .ok_or_else(|| err(format!("unknown variable {name:?}")))
                    }
                };
                let (ta, tb) = match ins {
                    AsmInstr::IndexLocalLocal(..) => (true, true),
                    AsmInstr::IndexGlobalGlobal(..) => (false, false),
                    AsmInstr::IndexLocalGlobal(..) => (true, false),
                    _ => (false, true),
                };
                let table = lookup(a, ta)?;
                let index = lookup(b, tb)?;
                let out = ops::index_value(table, index).map_err(LangError::new)?;
                stack.push(out);
            }
            AsmInstr::CharClassAt(a, b) => {
                let frame = frames.last().ok_or_else(|| err("CHAR_CLASS_AT outside function".to_string()))?;
                let va = frame
                    .locals
                    .get(a)
                    .ok_or_else(|| err(format!("unknown local variable {a:?}")))?;
                let vb = frame
                    .locals
                    .get(b)
                    .ok_or_else(|| err(format!("unknown local variable {b:?}")))?;
                let text = match va {
                    Value::String(t) => t.clone(),
                    other => {
                        return Err(err(format!(
                            "char_class_at requires a string, got {}",
                            other.type_name()
                        )))
                    }
                };
                let idx = match vb {
                    Value::Number(n) => n.to_nonneg_integer(usize::MAX).map_err(LangError::new)?,
                    other => {
                        return Err(err(format!(
                            "char_class_at index must be a number, got {}",
                            other.type_name()
                        )))
                    }
                };
                let ch = if text.is_ascii() {
                    text.as_str().as_bytes().get(idx).map(|bb| *bb as char)
                } else {
                    text.nth_char(idx)
                };
                let cls = ch.map(ops::char_class_of).unwrap_or(0);
                stack.push(Value::Number(Fraction::from_i128(cls)));
            }
            AsmInstr::Builtin2Local { builtin, a, b } => {
                let frame = frames.last().ok_or_else(|| err("BUILTIN2_LOCALS outside function".to_string()))?;
                let va = frame
                    .locals
                    .get(a)
                    .cloned()
                    .ok_or_else(|| err(format!("unknown local variable {a:?}")))?;
                let vb = frame
                    .locals
                    .get(b)
                    .cloned()
                    .ok_or_else(|| err(format!("unknown local variable {b:?}")))?;
                let out = ops::call_builtin(builtin, vec![va, vb]).map_err(LangError::new)?;
                stack.push(out);
            }
            AsmInstr::IndexLocalImmStore { src, imm, dst } => {
                let val = {
                    let frame = frames.last().ok_or_else(|| err("INDEX_GET_IMM_STORE outside function".to_string()))?;
                    let sv = frame
                        .locals
                        .get(src)
                        .cloned()
                        .ok_or_else(|| err(format!("unknown local variable {src:?}")))?;
                    ops::index_value(sv, Value::Number(imm.clone())).map_err(LangError::new)?
                };
                let frame = frames.last_mut().ok_or_else(|| err("INDEX_GET_IMM_STORE outside function".to_string()))?;
                frame.locals.insert(dst.clone(), val);
            }
            AsmInstr::AppendLocalLocal { dst, src } => {
                let v = {
                    let frame = frames.last().ok_or_else(|| err("APPEND_LOCAL_LOCAL outside function".to_string()))?;
                    frame
                        .locals
                        .get(src)
                        .cloned()
                        .ok_or_else(|| err(format!("unknown local variable {src:?}")))?
                };
                let frame = frames.last_mut().ok_or_else(|| err("APPEND_LOCAL_LOCAL outside function".to_string()))?;
                let slot = frame
                    .locals
                    .get_mut(dst)
                    .ok_or_else(|| err(format!("unknown local variable {dst:?}")))?;
                match &mut *slot {
                    Value::Array(cur) => Rc::make_mut(cur).push(v),
                    other => {
                        return Err(err(format!(
                            "append requires an array, got {}",
                            other.type_name()
                        )))
                    }
                }
            }
            AsmInstr::AppendLocalIndexImm { dst, src, imm } => {
                let v = {
                    let frame = frames.last().ok_or_else(|| err("APPEND_LOCAL_IMM outside function".to_string()))?;
                    let sv = frame
                        .locals
                        .get(src)
                        .cloned()
                        .ok_or_else(|| err(format!("unknown local variable {src:?}")))?;
                    ops::index_value(sv, Value::Number(imm.clone())).map_err(LangError::new)?
                };
                let frame = frames.last_mut().ok_or_else(|| err("APPEND_LOCAL_IMM outside function".to_string()))?;
                let slot = frame
                    .locals
                    .get_mut(dst)
                    .ok_or_else(|| err(format!("unknown local variable {dst:?}")))?;
                match &mut *slot {
                    Value::Array(cur) => Rc::make_mut(cur).push(v),
                    other => {
                        return Err(err(format!(
                            "append requires an array, got {}",
                            other.type_name()
                        )))
                    }
                }
            }
            AsmInstr::IndexLocalImm(name, imm) => {
                let frame = frames.last().ok_or_else(|| err("INDEX_GET_IMM outside function".to_string()))?;
                let target = frame
                    .locals
                    .get(name)
                    .cloned()
                    .ok_or_else(|| err(format!("unknown local variable {name:?}")))?;
                let out = ops::index_value(target, Value::Number(imm.clone())).map_err(LangError::new)?;
                stack.push(out);
            }
            AsmInstr::LocalLenNonzeroJump { name, jump_if_nonzero, target } => {
                let frame = frames.last().ok_or_else(|| err("LOCAL_LEN_NONZERO_J outside function".to_string()))?;
                let v = frame
                    .locals
                    .get(name)
                    .ok_or_else(|| err(format!("unknown local variable {name:?}")))?;
                let n = value_len(v).map_err(LangError::new)?;
                let nonzero = n > 0;
                if nonzero == *jump_if_nonzero {
                    pc = jump_targets[pc_here]
                        .ok_or_else(|| err(format!("unknown label {target:?}")))?;
                }
            }
            AsmInstr::ScanLocalLit { until, s, i, charset } => {
                let frame = frames.last().ok_or_else(|| err("SCAN_LIT outside function".to_string()))?;
                let sv = frame
                    .locals
                    .get(s)
                    .cloned()
                    .ok_or_else(|| err(format!("unknown local variable {s:?}")))?;
                let iv = frame
                    .locals
                    .get(i)
                    .cloned()
                    .ok_or_else(|| err(format!("unknown local variable {i:?}")))?;
                let bname = if *until { "scan_until" } else { "scan_span" };
                let res = ops::call_builtin(
                    bname,
                    vec![sv, iv, Value::string(charset.clone())],
                )
                .map_err(LangError::new)?;
                stack.push(res);
            }
            AsmInstr::CmpLocalGlobalLen { a, kind, b }
            | AsmInstr::CmpLocalGlobalLenJump { a, kind, b, .. } => {
                let va = {
                    let frame = frames.last().ok_or_else(|| err("LOCAL_GLOBAL_LEN_CMP outside function".to_string()))?;
                    frame
                        .locals
                        .get(a)
                        .cloned()
                        .ok_or_else(|| err(format!("unknown local variable {a:?}")))?
                };
                let vb = globals
                    .get(b)
                    .ok_or_else(|| err(format!("unknown variable {b:?}")))?;
                let n = value_len(vb).map_err(LangError::new)?;
                let c = compare_values(&va, &Value::Number(Fraction::from_i128(n as i128)), *kind)?;
                if let AsmInstr::CmpLocalGlobalLenJump { jump_if_true, target, .. } = ins {
                    if c.truthy() == *jump_if_true {
                        pc = jump_targets[pc_here]
                            .ok_or_else(|| err(format!("unknown label {target:?}")))?;
                    }
                } else {
                    stack.push(c);
                }
            }
            AsmInstr::IndexGlobalStoreEqStrJump { table, index, name, lit, jump_if_true, target } => {
                let tv = globals
                    .get(table)
                    .cloned()
                    .ok_or_else(|| err(format!("unknown variable {table:?}")))?;
                let iv = globals
                    .get(index)
                    .cloned()
                    .ok_or_else(|| err(format!("unknown variable {index:?}")))?;
                let val = ops::index_value(tv, iv).map_err(LangError::new)?;
                {
                    let frame = frames.last_mut().ok_or_else(|| err("INDEX_GG_STORE_EQ_STR_J outside function".to_string()))?;
                    frame.locals.insert(name.clone(), val.clone());
                }
                let eq = val == Value::string(lit.clone());
                if eq == *jump_if_true {
                    pc = jump_targets[pc_here]
                        .ok_or_else(|| err(format!("unknown label {target:?}")))?;
                }
            }
            AsmInstr::CharClassStoreCmpJump { s, i, name, kind, imm, jump_if_true, target } => {
                let (va, vb) = {
                    let frame = frames.last().ok_or_else(|| err("CHAR_CLASS_STORE_J outside function".to_string()))?;
                    let va = frame
                        .locals
                        .get(s)
                        .cloned()
                        .ok_or_else(|| err(format!("unknown local variable {s:?}")))?;
                    let vb = frame
                        .locals
                        .get(i)
                        .cloned()
                        .ok_or_else(|| err(format!("unknown local variable {i:?}")))?;
                    (va, vb)
                };
                let text = match &va {
                    Value::String(t) => t.clone(),
                    other => {
                        return Err(err(format!(
                            "char_class_at requires a string, got {}",
                            other.type_name()
                        )))
                    }
                };
                let idx = match &vb {
                    Value::Number(n) => n.to_nonneg_integer(usize::MAX).map_err(LangError::new)?,
                    other => {
                        return Err(err(format!(
                            "char_class_at index must be a number, got {}",
                            other.type_name()
                        )))
                    }
                };
                let ch = if text.is_ascii() {
                    text.as_str().as_bytes().get(idx).map(|bb| *bb as char)
                } else {
                    text.nth_char(idx)
                };
                let cls = ch.map(ops::char_class_of).unwrap_or(0);
                let val = Value::Number(Fraction::from_i128(cls));
                {
                    let frame = frames.last_mut().ok_or_else(|| err("CHAR_CLASS_STORE_J outside function".to_string()))?;
                    frame.locals.insert(name.clone(), val.clone());
                }
                let c = compare_values(&val, &Value::Number(imm.clone()), *kind)?;
                if c.truthy() == *jump_if_true {
                    pc = jump_targets[pc_here]
                        .ok_or_else(|| err(format!("unknown label {target:?}")))?;
                }
            }
            AsmInstr::LocalLen(name) => {
                let frame = frames.last().ok_or_else(|| err("LOCAL_LEN outside function".to_string()))?;
                let v = frame
                    .locals
                    .get(name)
                    .ok_or_else(|| err(format!("unknown local variable {name:?}")))?;
                let n = value_len(v).map_err(LangError::new)?;
                stack.push(Value::Number(Fraction::from_i128(n as i128)));
            }
            AsmInstr::StoreGlobal(name) => {
                let v = pop_value(&mut stack)?;
                globals.insert(name.clone(), v);
            }
            AsmInstr::StoreLocal(name) => {
                let v = pop_value(&mut stack)?;
                let frame = frames
                    .last_mut()
                    .ok_or_else(|| err("STORE_LOCAL outside function".to_string()))?;
                frame.locals.insert(name.clone(), v);
            }
            AsmInstr::Add | AsmInstr::Sub | AsmInstr::Mul | AsmInstr::Div
            | AsmInstr::Mod | AsmInstr::PowOp
            | AsmInstr::Eq | AsmInstr::Ne | AsmInstr::Lt | AsmInstr::Le | AsmInstr::Gt | AsmInstr::Ge => {
                let b = pop_value(&mut stack)?;
                let a = pop_value(&mut stack)?;
                let out = match ins {
                    AsmInstr::Add => ops::add_values(a, b).map_err(LangError::new)?,
                    AsmInstr::Sub => ops::sub_values(a, b).map_err(LangError::new)?,
                    AsmInstr::Mul => ops::mul_values(a, b).map_err(LangError::new)?,
                    AsmInstr::Div => ops::div_values(a, b).map_err(LangError::new)?,
                    AsmInstr::Mod => ops::mod_values(a, b).map_err(LangError::new)?,
                    AsmInstr::PowOp => ops::pow_values(a, b).map_err(LangError::new)?,
                    AsmInstr::Eq => Value::bool(a == b),
                    AsmInstr::Ne => Value::bool(a != b),
                    AsmInstr::Lt | AsmInstr::Le | AsmInstr::Gt | AsmInstr::Ge => {
                        use std::cmp::Ordering;
                        let ord = ops::order_values(&a, &b).map_err(LangError::new)?;
                        let ok = match ins {
                            AsmInstr::Lt => ord == Ordering::Less,
                            AsmInstr::Le => ord != Ordering::Greater,
                            AsmInstr::Gt => ord == Ordering::Greater,
                            AsmInstr::Ge => ord != Ordering::Less,
                            _ => unreachable!(),
                        };
                        Value::bool(ok)
                    }
                    _ => unreachable!(),
                };
                stack.push(out);
            }
            AsmInstr::Neg => {
                let a = pop_value(&mut stack)?;
                stack.push(ops::neg_value(a).map_err(LangError::new)?);
            }
            AsmInstr::Abs => {
                let a = pop_value(&mut stack)?;
                stack.push(ops::abs_value(a).map_err(LangError::new)?);
            }
            AsmInstr::Min | AsmInstr::Max => {
                let b = pop_value(&mut stack)?;
                let a = pop_value(&mut stack)?;
                let ord = ops::order_values(&a, &b).map_err(LangError::new)?;
                let out = match ins {
                    AsmInstr::Min => if ord != std::cmp::Ordering::Greater { a } else { b },
                    AsmInstr::Max => if ord != std::cmp::Ordering::Less { a } else { b },
                    _ => unreachable!(),
                };
                stack.push(out);
            }
            AsmInstr::Sqrt => {
                let a = pop_num(&mut stack)?;
                stack.push(Value::Number(a.sqrt().map_err(LangError::new)?));
            }
            AsmInstr::Sin => {
                let a = pop_num(&mut stack)?;
                stack.push(Value::Number(a.sin()));
            }
            AsmInstr::Cos => {
                let a = pop_num(&mut stack)?;
                stack.push(Value::Number(a.cos()));
            }
            AsmInstr::Tan => {
                let a = pop_num(&mut stack)?;
                stack.push(Value::Number(a.tan()));
            }
            AsmInstr::Asin => {
                let a = pop_num(&mut stack)?;
                stack.push(Value::Number(a.asin()));
            }
            AsmInstr::Acos => {
                let a = pop_num(&mut stack)?;
                stack.push(Value::Number(a.acos()));
            }
            AsmInstr::Atan => {
                let a = pop_num(&mut stack)?;
                stack.push(Value::Number(a.atan()));
            }
            AsmInstr::Sinh => {
                let a = pop_num(&mut stack)?;
                stack.push(Value::Number(a.sinh()));
            }
            AsmInstr::Cosh => {
                let a = pop_num(&mut stack)?;
                stack.push(Value::Number(a.cosh()));
            }
            AsmInstr::Tanh => {
                let a = pop_num(&mut stack)?;
                stack.push(Value::Number(a.tanh()));
            }
            AsmInstr::Atanh => {
                let a = pop_num(&mut stack)?;
                stack.push(Value::Number(a.atanh().map_err(LangError::new)?));
            }
            AsmInstr::Exp => {
                let a = pop_num(&mut stack)?;
                stack.push(Value::Number(a.exp()));
            }
            AsmInstr::Ln => {
                let a = pop_num(&mut stack)?;
                stack.push(Value::Number(a.ln().map_err(LangError::new)?));
            }
            AsmInstr::Ceil => {
                let a = pop_num(&mut stack)?;
                stack.push(Value::Number(a.to_ceil().map_err(LangError::new)?));
            }
            AsmInstr::Round => {
                let a = pop_num(&mut stack)?;
                stack.push(Value::Number(a.to_round().map_err(LangError::new)?));
            }
            AsmInstr::Sign => {
                let a = pop_num(&mut stack)?;
                stack.push(Value::Number(a.signum().map_err(LangError::new)?));
            }
            AsmInstr::Conj => {
                let a = pop_num(&mut stack)?;
                stack.push(Value::Number(a.conj()));
            }
            AsmInstr::Re => {
                let a = pop_num(&mut stack)?;
                stack.push(Value::Number(a.re()));
            }
            AsmInstr::Im => {
                let a = pop_num(&mut stack)?;
                stack.push(Value::Number(a.im()));
            }
            AsmInstr::Arg => {
                let a = pop_num(&mut stack)?;
                stack.push(Value::Number(a.arg()));
            }
            AsmInstr::NormSq => {
                let a = pop_num(&mut stack)?;
                stack.push(Value::Number(a.norm_sq()));
            }
            AsmInstr::CisTurns => {
                let a = pop_num(&mut stack)?;
                stack.push(Value::Number(cis_turns_value(a, std::f64::consts::TAU, "cis_turns")?));
            }
            AsmInstr::SpinorU => {
                let a = pop_num(&mut stack)?;
                stack.push(Value::Number(cis_turns_value(a, std::f64::consts::PI, "spinor_u")?));
            }
            AsmInstr::Atan2 => {
                let args = pop_n(&mut stack, 2)?;
                let y = require_real(&args[0], "atan2")?;
                let x = require_real(&args[1], "atan2")?;
                stack.push(Value::Number(Fraction::from_float(y.atan2(x))));
            }
            AsmInstr::Complex => {
                let args = pop_n(&mut stack, 2)?;
                let re = require_real(&args[0], "complex")?;
                let im = require_real(&args[1], "complex")?;
                stack.push(Value::Number(Fraction::complex(re, im)));
            }
            AsmInstr::Polar => {
                let args = pop_n(&mut stack, 2)?;
                let r = require_real(&args[0], "polar")?;
                let z = cis_turns_value(args[1].clone(), std::f64::consts::TAU, "polar")?;
                stack.push(Value::Number(Fraction::from_float(r) * z));
            }
            AsmInstr::Gamma => {
                let args = pop_n(&mut stack, 2)?;
                stack.push(Value::Number(gamma_value(&args[0], &args[1])?));
            }
            AsmInstr::Rapidity => {
                let args = pop_n(&mut stack, 2)?;
                let v = require_real(&args[0], "rapidity")?;
                let c = require_real(&args[1], "rapidity")?;
                if c == 0.0 {
                    return Err(err("rapidity requires c != 0".to_string()));
                }
                stack.push(Value::Number(Fraction::from_float(v / c).atanh().map_err(LangError::new)?));
            }
            AsmInstr::LorentzT => {
                let args = pop_n(&mut stack, 4)?;
                stack.push(Value::Number(lorentz_transform(&args[0], &args[1], &args[2], &args[3], true)?));
            }
            AsmInstr::LorentzX => {
                let args = pop_n(&mut stack, 4)?;
                stack.push(Value::Number(lorentz_transform(&args[0], &args[1], &args[2], &args[3], false)?));
            }
            AsmInstr::GordonTx => {
                let args = pop_n(&mut stack, 2)?;
                let v = args[0].clone();
                let c = args[1].clone();
                if c.is_zero() {
                    return Err(err("gordon_tx requires c != 0".to_string()));
                }
                stack.push(Value::Number(v / (c.clone() * c)));
            }
            AsmInstr::GordonXX => {
                let c = pop_num(&mut stack)?;
                if c.is_zero() {
                    return Err(err("gordon_xx requires c != 0".to_string()));
                }
                stack.push(Value::Number(-Fraction::one() / (c.clone() * c)));
            }
            AsmInstr::GordonDet => {
                let args = pop_n(&mut stack, 2)?;
                let v = args[0].clone();
                let c = args[1].clone();
                if c.is_zero() {
                    return Err(err("gordon_det requires c != 0".to_string()));
                }
                let c2 = c.clone() * c.clone();
                let gtt = Fraction::one() - (v.clone() * v.clone()) / c2.clone();
                let gtx = v / c2.clone();
                let gxx = -Fraction::one() / c2;
                stack.push(Value::Number(gtt * gxx - gtx.clone() * gtx));
            }
            AsmInstr::MinkowskiDot1 => {
                let args = pop_n(&mut stack, 5)?;
                let c = args[4].clone();
                if c.is_zero() {
                    return Err(err("minkowski_dot1 requires c != 0".to_string()));
                }
                let spatial = args[1].clone() * args[3].clone() / (c.clone() * c);
                stack.push(Value::Number(args[0].clone() * args[2].clone() - spatial));
            }
            AsmInstr::GeodesicInterval => {
                let args = pop_n(&mut stack, 5)?;
                let c = args[4].clone();
                if c.is_zero() {
                    return Err(err("geodesic_interval requires c != 0".to_string()));
                }
                let spatial = args[1].clone() * args[1].clone()
                    + args[2].clone() * args[2].clone()
                    + args[3].clone() * args[3].clone();
                stack.push(Value::Number(args[0].clone() * args[0].clone() - spatial / (c.clone() * c)));
            }
            AsmInstr::NewtonianPhi => {
                let args = pop_n(&mut stack, 3)?;
                if args[2].is_zero() {
                    return Err(err("newtonian_phi requires r != 0".to_string()));
                }
                stack.push(Value::Number(-(args[1].clone() * args[0].clone()) / args[2].clone()));
            }
            AsmInstr::EscapeVelocity => {
                let args = pop_n(&mut stack, 3)?;
                if args[2].is_zero() {
                    return Err(err("escape_velocity requires r != 0".to_string()));
                }
                let ratio = Fraction::from_i128(2) * args[1].clone() * args[0].clone() / args[2].clone();
                stack.push(Value::Number(ratio.sqrt().map_err(LangError::new)?));
            }
            AsmInstr::OrbitalVelocity => {
                let args = pop_n(&mut stack, 3)?;
                if args[2].is_zero() {
                    return Err(err("orbital_velocity requires r != 0".to_string()));
                }
                let ratio = args[1].clone() * args[0].clone() / args[2].clone();
                stack.push(Value::Number(ratio.sqrt().map_err(LangError::new)?));
            }
            AsmInstr::SchwarzschildRadius => {
                let args = pop_n(&mut stack, 3)?;
                let c = args[2].clone();
                if c.is_zero() {
                    return Err(err("schwarzschild_radius requires c != 0".to_string()));
                }
                stack.push(Value::Number(Fraction::from_i128(2) * args[1].clone() * args[0].clone() / (c.clone() * c)));
            }
            AsmInstr::Norm2 => {
                let a = pop_n(&mut stack, 2)?;
                let sq = a[0].clone() * a[0].clone() + a[1].clone() * a[1].clone();
                stack.push(Value::Number(sq.sqrt().map_err(LangError::new)?));
            }
            AsmInstr::Norm3 => {
                let a = pop_n(&mut stack, 3)?;
                let sq = a[0].clone() * a[0].clone()
                    + a[1].clone() * a[1].clone()
                    + a[2].clone() * a[2].clone();
                stack.push(Value::Number(sq.sqrt().map_err(LangError::new)?));
            }
            AsmInstr::Dot2 => {
                let a = pop_n(&mut stack, 4)?;
                stack.push(Value::Number(a[0].clone() * a[2].clone() + a[1].clone() * a[3].clone()));
            }
            AsmInstr::Dist2 => {
                let a = pop_n(&mut stack, 4)?;
                let dx = a[0].clone() - a[2].clone();
                let dy = a[1].clone() - a[3].clone();
                stack.push(Value::Number((dx.clone() * dx + dy.clone() * dy).sqrt().map_err(LangError::new)?));
            }
            AsmInstr::Cross2 => {
                let a = pop_n(&mut stack, 4)?;
                stack.push(Value::Number(a[0].clone() * a[3].clone() - a[1].clone() * a[2].clone()));
            }
            AsmInstr::CrossX => {
                let a = pop_n(&mut stack, 6)?;
                // 六维输入 a = [ax, ay, az, bx, by, bz]
                stack.push(Value::Number(a[1].clone() * a[5].clone() - a[2].clone() * a[4].clone()));
            }
            AsmInstr::CrossY => {
                let a = pop_n(&mut stack, 6)?;
                stack.push(Value::Number(a[2].clone() * a[3].clone() - a[0].clone() * a[5].clone()));
            }
            AsmInstr::CrossZ => {
                let a = pop_n(&mut stack, 6)?;
                stack.push(Value::Number(a[0].clone() * a[4].clone() - a[1].clone() * a[3].clone()));
            }
            AsmInstr::GramDet2 => {
                let a = pop_n(&mut stack, 4)?;
                let det = a[0].clone() * a[3].clone() - a[1].clone() * a[2].clone();
                stack.push(Value::Number(det.clone() * det));
            }
            AsmInstr::Dot3 => {
                let a = pop_n(&mut stack, 6)?;
                stack.push(Value::Number(
                    a[0].clone() * a[3].clone()
                        + a[1].clone() * a[4].clone()
                        + a[2].clone() * a[5].clone(),
                ));
            }
            AsmInstr::Dist3 => {
                let a = pop_n(&mut stack, 6)?;
                let dx = a[0].clone() - a[3].clone();
                let dy = a[1].clone() - a[4].clone();
                let dz = a[2].clone() - a[5].clone();
                let sq = dx.clone() * dx + dy.clone() * dy + dz.clone() * dz;
                stack.push(Value::Number(sq.sqrt().map_err(LangError::new)?));
            }
            AsmInstr::Det3 => {
                let a = pop_n(&mut stack, 9)?;
                stack.push(Value::Number(det3_slice(&a)));
            }
            AsmInstr::Det4 => {
                let a = pop_n(&mut stack, 16)?;
                stack.push(Value::Number(det4_slice(&a)));
            }
            AsmInstr::DetN => {
                let n_val = pop_num(&mut stack)?;
                let n = n_val.to_nonneg_integer(32).map_err(LangError::new)?;
                let count = n.checked_mul(n).ok_or_else(|| err("DET_N dimension overflow".to_string()))?;
                let entries = pop_n(&mut stack, count)?;
                stack.push(Value::Number(det_matrix(&entries, n)));
            }
            AsmInstr::DotN => {
                let n_val = pop_num(&mut stack)?;
                let n = n_val.to_nonneg_integer(32).map_err(LangError::new)?;
                let count = n.checked_mul(2).ok_or_else(|| err("DOT_N dimension overflow".to_string()))?;
                let entries = pop_n(&mut stack, count)?;
                let mut total = Fraction::zero();
                for i in 0..n {
                    total = total + entries[i].clone() * entries[n + i].clone();
                }
                stack.push(Value::Number(total));
            }
            AsmInstr::MinkowskiDot4 => {
                let a = pop_n(&mut stack, 9)?;
                // 输入参数 t1 x1 y1 z1 t2 x2 y2 z2 c
                let c = a[8].clone();
                if c.is_zero() {
                    return Err(err("minkowski_dot4 requires c != 0".to_string()));
                }
                let spatial = a[1].clone() * a[5].clone()
                    + a[2].clone() * a[6].clone()
                    + a[3].clone() * a[7].clone();
                stack.push(Value::Number(a[0].clone() * a[4].clone() - spatial / (c.clone() * c)));
            }
            AsmInstr::Closure => {
                let t = pop_num(&mut stack)?;
                stack.push(Value::Number(closure_sign(t)));
            }
            AsmInstr::SpinorSign => {
                let t = pop_num(&mut stack)?;
                // 相位 t 以圈数计（theta / 2pi）。对 U(theta) =
                // cos(theta/2) I + i sin(theta/2) sigma_3，U 恰好在整数圈时为 ±I：
                // 整数圈对应 U(2pi) = -I、U(4pi) = +I。
                let out = if t.is_integer() {
                    if t.is_even_integer() { Fraction::one() } else { -Fraction::one() }
                } else {
                    Fraction::zero()
                };
                stack.push(Value::Number(out));
            }
            AsmInstr::Threshold => {
                let sigma = pop_num(&mut stack)?;
                stack.push(Value::Number(threshold_value(sigma)?));
            }
            AsmInstr::Floor => {
                let x = pop_num(&mut stack)?;
                stack.push(Value::Number(floor_fraction(x)?));
            }
            AsmInstr::Pass3 => {
                let sigma = pop_num(&mut stack)?;
                let mu = pop_num(&mut stack)?;
                if mu == Fraction::one() {
                    return Err(err("pass3 is undefined at mu = 1".to_string()));
                }
                let rci = mu.clone() / (Fraction::one() - mu);
                let out = if Fraction::from_i128(3) * sigma < rci {
                    Fraction::one()
                } else {
                    Fraction::zero()
                };
                stack.push(Value::Number(out));
            }
            AsmInstr::Pow => {
                let exp = pop_num(&mut stack)?;
                let base = pop_num(&mut stack)?;
                stack.push(Value::Number(base.pow_number(&exp).map_err(LangError::new)?));
            }
            AsmInstr::Det2 => {
                let d = pop_num(&mut stack)?;
                let c = pop_num(&mut stack)?;
                let b = pop_num(&mut stack)?;
                let a = pop_num(&mut stack)?;
                stack.push(Value::Number(a * d - b * c));
            }
            AsmInstr::ProperTime => {
                let c = pop_num(&mut stack)?;
                let dx = pop_num(&mut stack)?;
                let dt = pop_num(&mut stack)?;
                if c.is_zero() {
                    return Err(err("proper_time requires c != 0".to_string()));
                }
                stack.push(Value::Number(dt.clone() * dt.clone() - (dx.clone() * dx) / (c.clone() * c)));
            }
            AsmInstr::FlowDeviation => {
                let c = pop_num(&mut stack)?;
                let dt = pop_num(&mut stack)?;
                let dx = pop_num(&mut stack)?;
                if dt.is_zero() {
                    return Err(err("flow_deviation requires dt != 0".to_string()));
                }
                stack.push(Value::Number(dx / dt - c));
            }
            AsmInstr::GordonTT => {
                let c = pop_num(&mut stack)?;
                let v = pop_num(&mut stack)?;
                if c.is_zero() {
                    return Err(err("gordon_tt requires c != 0".to_string()));
                }
                stack.push(Value::Number(Fraction::one() - (v.clone() * v) / (c.clone() * c)));
            }
            AsmInstr::GordonProperTime => {
                let c = pop_num(&mut stack)?;
                let v = pop_num(&mut stack)?;
                let dx = pop_num(&mut stack)?;
                let dt = pop_num(&mut stack)?;
                if c.is_zero() {
                    return Err(err("gordon_proper_time requires c != 0".to_string()));
                }
                let rel = dx - v * dt.clone();
                stack.push(Value::Number(dt.clone() * dt.clone() - (rel.clone() * rel) / (c.clone() * c)));
            }
            AsmInstr::DefectMu => {
                let defect = pop_num(&mut stack)?;
                let coupling = pop_num(&mut stack)?;
                let base = pop_num(&mut stack)?;
                stack.push(Value::Number(base + coupling * defect));
            }
            AsmInstr::Capacity => {
                let n = pop_num(&mut stack)?;
                let q = pop_num(&mut stack)?;
                stack.push(Value::Number(pow_fraction(q, n)?));
            }
            AsmInstr::HoloOk => {
                let n = pop_num(&mut stack)?;
                let q = pop_num(&mut stack)?;
                let d = pop_num(&mut stack)?;
                let l = pop_num(&mut stack)?;
                let lhs = pow_fraction(l, d)?;
                let rhs = pow_fraction(q, n)?;
                stack.push(Value::Number(if lhs <= rhs { Fraction::one() } else { Fraction::zero() }));
            }
            AsmInstr::MinDepth => {
                let d = pop_num(&mut stack)?;
                let l = pop_num(&mut stack)?;
                stack.push(Value::Number(min_sign_depth(l, d)?));
            }
            AsmInstr::FreqDepth => {
                let c = pop_num(&mut stack)?;
                let omega = pop_num(&mut stack)?;
                let r = pop_num(&mut stack)?;
                if c.is_zero() {
                    return Err(err("freq_depth requires c != 0".to_string()));
                }
                let bound = Fraction::from_i128(2) * r * omega / c;
                stack.push(Value::Number(floor_fraction(bound)? + Fraction::one()));
            }
            AsmInstr::EnergyMin => {
                let n = pop_num(&mut stack)?;
                let r = pop_num(&mut stack)?;
                let c = pop_num(&mut stack)?;
                let hbar = pop_num(&mut stack)?;
                stack.push(Value::Number(quadratic_energy_bound(hbar, c, r, n)?));
            }
            AsmInstr::MinEnergyBudget => {
                let d = pop_num(&mut stack)?;
                let l = pop_num(&mut stack)?;
                let r = pop_num(&mut stack)?;
                let c = pop_num(&mut stack)?;
                let hbar = pop_num(&mut stack)?;
                let n = min_sign_depth(l, d)?;
                stack.push(Value::Number(quadratic_energy_bound(hbar, c, r, n)?));
            }
            AsmInstr::Rank2MassSq => {
                let d = pop_num(&mut stack)?;
                let c = pop_num(&mut stack)?;
                let b = pop_num(&mut stack)?;
                let a = pop_num(&mut stack)?;
                let det = a * d - b * c;
                stack.push(Value::Number(det.norm_sq()));
            }
            AsmInstr::LorentzForce => {
                let a = pop_n(&mut stack, 10)?;
                let e = [a[1].clone(), a[2].clone(), a[3].clone()];
                let b = [a[4].clone(), a[5].clone(), a[6].clone()];
                let v = [a[7].clone(), a[8].clone(), a[9].clone()];
                let f = crate::sectors::lorentz_force(&a[0], &e, &b, &v);
                stack.push(Value::array(f.into_iter().map(Value::Number).collect()));
            }
            AsmInstr::LorentzPower => {
                let a = pop_n(&mut stack, 7)?;
                let e = [a[1].clone(), a[2].clone(), a[3].clone()];
                let v = [a[4].clone(), a[5].clone(), a[6].clone()];
                stack.push(Value::Number(crate::sectors::lorentz_power(&a[0], &e, &v)));
            }
            AsmInstr::ChargeFlux => {
                let field = pop_value(&mut stack)?;
                let xs = match field {
                    Value::Array(items) => Rc::unwrap_or_clone(items)
                        .into_iter()
                        .map(|v| v.into_number().map_err(LangError::new))
                        .collect::<Result<Vec<_>, _>>()?,
                    other => {
                        return Err(err(format!(
                            "CHARGE_FLUX requires a numeric array, got {}",
                            other.type_name()
                        )))
                    }
                };
                stack.push(Value::Number(
                    crate::sectors::charge_flux(&xs).map_err(LangError::new)?,
                ));
            }
            AsmInstr::WilsonLoop => {
                let turns = pop_value(&mut stack)?;
                let xs = match turns {
                    Value::Array(items) => Rc::unwrap_or_clone(items)
                        .into_iter()
                        .map(|v| v.into_number().map_err(LangError::new))
                        .collect::<Result<Vec<_>, _>>()?,
                    other => {
                        return Err(err(format!(
                            "WILSON_LOOP requires a numeric array, got {}",
                            other.type_name()
                        )))
                    }
                };
                stack.push(Value::Number(
                    crate::sectors::wilson_loop(&xs).map_err(LangError::new)?,
                ));
            }
            AsmInstr::Hypercharge => {
                let t3 = pop_num(&mut stack)?;
                let q = pop_num(&mut stack)?;
                stack.push(Value::Number(crate::sectors::hypercharge(q, t3)));
            }
            AsmInstr::WeakCharge => {
                let y = pop_num(&mut stack)?;
                let t3 = pop_num(&mut stack)?;
                stack.push(Value::Number(
                    crate::sectors::weak_charge(t3, y).map_err(LangError::new)?,
                ));
            }
            AsmInstr::ColorSinglet => {
                let a = pop_n(&mut stack, 3)?;
                let (r, g, b) = (
                    a[0].to_i128_exact().ok_or_else(|| err("COLOR_SINGLET requires exact integers".to_string()))?,
                    a[1].to_i128_exact().ok_or_else(|| err("COLOR_SINGLET requires exact integers".to_string()))?,
                    a[2].to_i128_exact().ok_or_else(|| err("COLOR_SINGLET requires exact integers".to_string()))?,
                );
                stack.push(Value::bool(crate::sectors::color_singlet(r, g, b)));
            }
            AsmInstr::ColorTriality => {
                let a = pop_n(&mut stack, 3)?;
                let (r, g, b) = (
                    a[0].to_i128_exact().ok_or_else(|| err("COLOR_TRIALITY requires exact integers".to_string()))?,
                    a[1].to_i128_exact().ok_or_else(|| err("COLOR_TRIALITY requires exact integers".to_string()))?,
                    a[2].to_i128_exact().ok_or_else(|| err("COLOR_TRIALITY requires exact integers".to_string()))?,
                );
                stack.push(Value::Number(Fraction::from_i128(
                    crate::sectors::color_triality(r, g, b),
                )));
            }
            AsmInstr::TidalGradient => {
                let d = pop_num(&mut stack)?;
                let v2 = pop_num(&mut stack)?;
                let v1 = pop_num(&mut stack)?;
                stack.push(Value::Number(
                    crate::sectors::tidal_gradient(&v1, &v2, &d).map_err(LangError::new)?,
                ));
            }
            AsmInstr::PhaseCanon => {
                let t = pop_num(&mut stack)?;
                stack.push(Value::Number(
                    crate::phase::phase_canon(&t).map_err(LangError::new)?,
                ));
            }
            AsmInstr::PhaseWinding => {
                let t = pop_num(&mut stack)?;
                stack.push(Value::Number(
                    crate::phase::phase_winding(&t).map_err(LangError::new)?,
                ));
            }
            AsmInstr::PhaseOrder => {
                let t = pop_num(&mut stack)?;
                stack.push(Value::Number(
                    crate::phase::phase_order(&t).map_err(LangError::new)?,
                ));
            }
            AsmInstr::PhaseConj => {
                let t = pop_num(&mut stack)?;
                stack.push(Value::Number(
                    crate::phase::phase_conj(&t).map_err(LangError::new)?,
                ));
            }
            AsmInstr::PhaseMajorana => {
                let t = pop_num(&mut stack)?;
                stack.push(Value::bool(
                    crate::phase::phase_majorana(&t).map_err(LangError::new)?,
                ));
            }
            AsmInstr::PhaseDiff => {
                let b = pop_num(&mut stack)?;
                let a = pop_num(&mut stack)?;
                stack.push(Value::Number(
                    crate::phase::phase_diff(&a, &b).map_err(LangError::new)?,
                ));
            }
            AsmInstr::PhaseQuantized => {
                let qv = pop_num(&mut stack)?;
                let t = pop_num(&mut stack)?;
                let q = qv
                    .to_i128_exact()
                    .ok_or_else(|| err("PHASE_QUANTIZED requires an exact integer q".to_string()))?;
                stack.push(Value::bool(
                    crate::phase::phase_quantized(&t, q).map_err(LangError::new)?,
                ));
            }
            AsmInstr::FlavorOsc => {
                let phase = pop_num(&mut stack)?;
                let mixing = pop_num(&mut stack)?;
                stack.push(Value::Number(
                    crate::phase::flavor_osc(&mixing, &phase).map_err(LangError::new)?,
                ));
            }
            AsmInstr::Not => {
                let a = pop_num(&mut stack)?;
                stack.push(Value::Number(if a.is_zero() { Fraction::one() } else { Fraction::zero() }));
            }
            AsmInstr::And | AsmInstr::Or => {
                let b = pop_num(&mut stack)?;
                let a = pop_num(&mut stack)?;
                let out = match ins {
                    AsmInstr::And => if !a.is_zero() && !b.is_zero() { Fraction::one() } else { Fraction::zero() },
                    AsmInstr::Or => if !a.is_zero() || !b.is_zero() { Fraction::one() } else { Fraction::zero() },
                    _ => unreachable!(),
                };
                stack.push(Value::Number(out));
            }
            AsmInstr::Jmp(label) => {
                pc = jump_targets[pc_here]
                    .ok_or_else(|| err(format!("unknown label {label:?}")))?;
            }
            AsmInstr::Jz(label) => {
                let v = stack.pop().ok_or_else(|| err("stack underflow".to_string()))?;
                if !v.truthy() {
                    pc = jump_targets[pc_here]
                        .ok_or_else(|| err(format!("unknown label {label:?}")))?;
                }
            }
            AsmInstr::Jnz(label) => {
                let v = stack.pop().ok_or_else(|| err("stack underflow".to_string()))?;
                if v.truthy() {
                    pc = jump_targets[pc_here]
                        .ok_or_else(|| err(format!("unknown label {label:?}")))?;
                }
            }
            AsmInstr::Func(_, _) | AsmInstr::Label(_) => {}
            AsmInstr::Call(name, argc) => {
                let params = funcs
                    .get(name)
                    .ok_or_else(|| err(format!("unknown function {name:?}")))?;
                if params.len() != *argc {
                    return Err(err(format!(
                        "function {name:?} expects {} argument(s), got {argc}",
                        params.len()
                    )));
                }
                if stack.len() < *argc {
                    return Err(err("stack underflow in CALL".to_string()));
                }
                let start = stack.len() - *argc;
                let mut locals: FastMap<Value> = FastMap::default();
                for (p, v) in params.iter().zip(stack.drain(start..)) {
                    locals.insert(p.clone(), v);
                }
                let target = func_entries
                    .get(name)
                    .and_then(|t| *t)
                    .ok_or_else(|| err(format!("missing label for function {name:?}")))?;
                if frames.len() >= config.max_call_depth {
                    return Err(err(format!(
                        "call stack overflow (depth {}); set LUCK_MAX_CALL_DEPTH to raise",
                        config.max_call_depth
                    )));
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
                if outputs.len() >= config.max_outputs {
                    return Err(err("output limit exceeded".to_string()));
                }
                outputs.push(v.display());
            }
            AsmInstr::PrintNamed(label) => {
                let v = stack.pop().ok_or_else(|| err("stack underflow at PRINT".to_string()))?;
                if outputs.len() >= config.max_outputs {
                    return Err(err("output limit exceeded".to_string()));
                }
                outputs.push(format!("{label} = {}", v.display()));
            }
            AsmInstr::PrintField(name) => {
                let vals = fields
                    .get(name)
                    .ok_or_else(|| err(format!("unknown field {name:?}")))?;
                if outputs.len() >= config.max_outputs {
                    return Err(err("output limit exceeded".to_string()));
                }
                outputs.push(format!("field {name} = {}", fmt_field(vals)));
            }
            AsmInstr::AssertTrue => {
                let v = stack.pop().ok_or_else(|| err("stack underflow at ASSERT".to_string()))?;
                if !v.truthy() {
                    return Err(err("assertion failed".to_string()));
                }
            }
            AsmInstr::AssertField(name, eq, expected) => {
                let actual = fields
                    .get(name)
                    .ok_or_else(|| err(format!("unknown field {name:?}")))?;
                let ok = actual.as_slice() == expected.as_slice();
                if (*eq && !ok) || (!*eq && ok) {
                    return Err(err(format!(
                        "field assertion failed: field {name} is {}, expected {} {}",
                        fmt_field(actual),
                        if *eq { "==" } else { "!=" },
                        fmt_field(expected)
                    )));
                }
            }
            AsmInstr::PushMu(name) => {
                let v = mus
                    .get(name)
                    .cloned()
                    .ok_or_else(|| err(format!("unknown mu state {name:?}")))?;
                stack.push(Value::Number(v));
            }
            AsmInstr::PushMassFactor(name) => {
                let v = mus
                    .get(name)
                    .cloned()
                    .ok_or_else(|| err(format!("unknown mu state {name:?}")))?;
                stack.push(Value::Number(Fraction::one() - v));
            }
            AsmInstr::PushRci(name) => {
                let v = mus
                    .get(name)
                    .cloned()
                    .ok_or_else(|| err(format!("unknown mu state {name:?}")))?;
                if v == Fraction::one() {
                    return Err(err(format!("rci is undefined at mu {name} = 1")));
                }
                stack.push(Value::Number(v.clone() / (Fraction::one() - v)));
            }
            AsmInstr::PushEnergy(region, field_name) => {
                let reg = regions
                    .get(region)
                    .cloned()
                    .ok_or_else(|| err(format!("unknown region {region:?}")))?;
                let fname = field_name.as_deref().unwrap_or(default_field.as_str());
                let values = fields
                    .get(fname)
                    .ok_or_else(|| err(format!("unknown field {fname:?}")))?;
                if let Some(bad) = reg.iter().copied().find(|i| *i >= values.len()) {
                    return Err(err(format!("region {region:?} index {bad} out of bounds")));
                }
                stack.push(Value::Number(fluctuation_energy(&reg, values)));
            }
            AsmInstr::PushProgress(region, snapshot, field_name) => {
                let reg = regions
                    .get(region)
                    .cloned()
                    .ok_or_else(|| err(format!("unknown region {region:?}")))?;
                let ref_vals = snapshots
                    .get(snapshot)
                    .ok_or_else(|| err(format!("unknown snapshot {snapshot:?}")))?;
                let fname = field_name.as_deref().unwrap_or(default_field.as_str());
                let values = fields
                    .get(fname)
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
                stack.push(Value::Number(Fraction::one() - q / q0));
            }
            AsmInstr::PushCost => stack.push(Value::Number(cost.clone())),
            AsmInstr::PushSteps => stack.push(Value::Number(Fraction::from_i128(steps as i128))),
            AsmInstr::PushKappa => stack.push(Value::Number(kappa.clone())),
        }
    }

    if !frames.is_empty() {
        return Err(err("function did not return".to_string()));
    }

    if sample {
        let mut rows: Vec<(u128, usize)> = time_by_pc.iter().map(|(pc, ns)| (*ns, *pc)).collect();
        rows.sort_by(|a, b| b.0.cmp(&a.0));
        rows.truncate(30);
        eprintln!("-- LUCK_SAMPLE top pcs by wall ns --");
        for (ns, pc) in rows {
            let ins = &instrs[pc];
            eprintln!("{ns}\t{pc}\t{}", render_asm(std::slice::from_ref(ins)));
        }
    }
    if profile {
        let mut rows: Vec<(u64, usize)> = pc_counts
            .iter()
            .enumerate()
            .filter(|(_, c)| **c > 0)
            .map(|(pc, c)| (*c, pc))
            .collect();
        rows.sort_by(|a, b| b.0.cmp(&a.0));
        rows.truncate(400);
        eprintln!("-- LUCK_PROFILE total executed: {executed} --");
        eprintln!("-- LUCK_PROFILE top instructions (count pc instruction) --");
        for (c, pc) in rows {
            eprintln!("{c}\t{pc}\t{}", render_asm(&instrs[pc..pc + 1]));
        }
    }
    let fields_out: BTreeMap<String, Vec<Fraction>> = fields
        .into_iter()
        .map(|(k, v)| (k, (*v).clone()))
        .collect();
    let snapshots_out: BTreeMap<String, Vec<Fraction>> = snapshots
        .into_iter()
        .map(|(k, v)| (k, (*v).clone()))
        .collect();
    let mus_out: BTreeMap<String, Fraction> = mus.into_iter().collect();
    Ok(VmResult { fields: fields_out, snapshots: snapshots_out, mus: mus_out, cost, steps,
        instructions: executed, outputs, warnings, ledger })
}

pub fn region_mean(region: &[usize], values: &[Fraction]) -> Fraction {
    let mut sum = Fraction::zero();
    for &i in region {
        sum = sum + values[i].clone();
    }
    sum / Fraction::from_i128(region.len() as i128)
}

pub fn fluctuation_energy(region: &[usize], values: &[Fraction]) -> Fraction {
    let mean = region_mean(region, values);
    let mut total = Fraction::zero();
    for &i in region {
        let d = values[i].clone() - mean.clone();
        total = total + d.clone() * d;
    }
    total
}

/// 识别 `x = append(x, e)`：append 的第一个参数就是被赋值变量本身。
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

/// 识别 `x = x + t1 + t2 + ...`（左结合加法链，最左项是同一个变量 `x`），
/// 且每个加项都不引用 `x`（保证右值先算后写回的语义不变）。
fn add_assign_terms<'a>(name: &str, expr: &'a Expr) -> Option<Vec<(&'a Expr, bool)>> {
    // 每项 (term, is_sub)：识别 x = x + a - b + c ...
    let mut terms: Vec<(&Expr, bool)> = Vec::new();
    let mut cur = expr;
    loop {
        match cur {
            Expr::Binary { op: BinOp::Add, left, right, .. } => {
                terms.push((right.as_ref(), false));
                cur = left.as_ref();
            }
            Expr::Binary { op: BinOp::Sub, left, right, .. } => {
                terms.push((right.as_ref(), true));
                cur = left.as_ref();
            }
            Expr::Var(v, _) if v == name => {
                if terms.is_empty() {
                    return None;
                }
                if terms.iter().any(|(t, _)| expr_mentions_var(t, name)) {
                    return None;
                }
                terms.reverse();
                return Some(terms);
            }
            _ => return None,
        }
    }
}

fn expr_mentions_var(expr: &Expr, name: &str) -> bool {
    match expr {
        Expr::Var(v, _) => v == name,
        Expr::Number(_, _) | Expr::String(_, _) => false,
        Expr::Array(items, _) => items.iter().any(|e| expr_mentions_var(e, name)),
        Expr::Struct { fields, .. } => fields.iter().any(|(_, e)| expr_mentions_var(e, name)),
        Expr::Kappa(_)
        | Expr::Field(_, _)
        | Expr::Mu(_, _)
        | Expr::MassFactor(_, _)
        | Expr::Rci(_, _)
        | Expr::Energy { .. }
        | Expr::Progress { .. }
        | Expr::Cost(_)
        | Expr::Steps(_) => false,
        Expr::Index { target, index, .. } => {
            expr_mentions_var(target, name) || expr_mentions_var(index, name)
        }
        Expr::FieldAccess { target, .. } => expr_mentions_var(target, name),
        Expr::Neg(inner, _) => expr_mentions_var(inner, name),
        Expr::Binary { left, right, .. } => {
            expr_mentions_var(left, name) || expr_mentions_var(right, name)
        }
        Expr::Call { args, .. } => args.iter().any(|e| expr_mentions_var(e, name)),
    }
}
