//! 参考本地 P-NP 形式化项目中的数学结构实现的精确内建层。
//!
//! 对应关系：
//! - 第一临界极性与圆谐振共识：`Pnp.FirstCriticalPolarity` / `Pnp.CircleResonanceConsensus` /
//!   `Pnp.EnergyFlowPhaseDerivation`：运动相位、手性、引导能量流与谐振极性；
//! - `Pnp.CircleInteractionPolarity` / `Pnp.EnergyWinding`：交点净能量与绕行量；
//! - 超球面相位共振与圆切谱：`Pnp.HyperspherePhaseResonance` / `Pnp.CircleTangentSpectrum`：
//!   超球面平面旋转、离散相位模 `ZMod q` 与闭环相位谱；
//! - `Pnp.CircleRollingArithmetic`：滚动接触的精确比例约束；
//! - Walsh 谱与 NOR 因子化谱：`Pnp.WalshSpectrum` / `Pnp.NORFactorSpectrum` / `Pnp.FactorizedSpectrum` /
//!   `Pnp.FactorizedSpectrumMass`：Walsh 谱、因子化谱、格点质量与分支势。
//!
//! 所有实现只依赖标准库和本项目的 `Number` 数值塔；整数索引、模同余、
//! 谱求值与质量计数均保持精确有理/整数语义。

use std::collections::BTreeMap;
use std::rc::Rc;

use crate::fraction::Fraction;
use crate::value::Value;

/// 有限格点质量枚举允许的最大自由变量数（2^16 个赋值）。
const MAX_GRID_FREE: usize = 16;
/// 因子化谱展开允许的最大项数，防止笛卡尔积爆炸。
const MAX_EXPAND_TERMS: usize = 4096;

/// 本模块负责的内建函数固定参数个数。
pub fn arity(name: &str) -> Option<usize> {
    match name {
        "motion_phase" | "flow_polarity" | "walsh_char" | "spectrum_eval"
        | "factorized_spectrum_eval" | "hypersphere_step" | "zmod"
        | "phase_resonant" | "cycle_step" => Some(2),
        "guided_energy" | "plane_rotate" | "zmod_phase" | "total_phase_at"
        | "cycle_phase" | "rolling_turns" | "nor_factor_spectrum"
        | "nor_factor_scale" | "factorized_grid_frequency"
        | "factorized_grid_mass" | "spectrum_grid_mass"
        | "multi_frequency_step" => Some(3),
        "resonance" | "circle_interaction" | "rolling_contact" | "nor_holds"
        | "factorized_mass_split" | "holographic_branch" => Some(4),
        "factorized_spectrum_expand" | "factorized_spectrum_storage"
        | "cycle_phase_spectrum" | "nor_clause_factors" | "winding"
        | "winding_harmony" | "vibration_mode" | "fixed_prefix_count" => Some(1),
        "factorized_branch_potential" => Some(5),
        _ => None,
    }
}

/// 判断名字是否属于本模块的内建函数。
pub fn is_builtin(name: &str) -> bool {
    arity(name).is_some()
}

fn expect_args(args: &[Value], expected: usize, name: &str) -> Result<(), String> {
    if args.len() != expected {
        Err(format!(
            "builtin {name} expects {expected} argument(s), got {}",
            args.len()
        ))
    } else {
        Ok(())
    }
}

fn struct_value(name: &str, fields: Vec<(&str, Value)>) -> Value {
    let mut map = BTreeMap::new();
    for (k, v) in fields {
        map.insert(k.to_string(), v);
    }
    Value::Struct(name.to_string(), map)
}

fn array_of_numbers(xs: Vec<Fraction>) -> Value {
    Value::array(xs.into_iter().map(Value::Number).collect())
}

fn bool_num(v: bool) -> Value {
    Value::bool(v)
}

fn real_num(v: Value, what: &str) -> Result<Fraction, String> {
    match v {
        Value::Number(n) if n.is_real() && n.is_finite() && !n.is_nan() => Ok(n),
        Value::Number(n) => Err(format!(
            "{what} requires a finite real number, got {}",
            n.display_exact()
        )),
        other => Err(format!(
            "{what} requires a number, got {}",
            other.type_name()
        )),
    }
}

fn exact_i128(v: Value, what: &str) -> Result<i128, String> {
    match v {
        Value::Number(n) => n.to_i128_exact().ok_or_else(|| {
            format!(
                "{what} requires an exact integer (rational), got {}",
                n.display_exact()
            )
        }),
        other => Err(format!(
            "{what} requires an integer number, got {}",
            other.type_name()
        )),
    }
}

fn exact_usize(v: Value, what: &str) -> Result<usize, String> {
    let i = exact_i128(v, what)?;
    if i < 0 {
        return Err(format!("{what} must be a non-negative integer, got {i}"));
    }
    usize::try_from(i).map_err(|_| format!("{what} overflows usize: {i}"))
}

fn exact_int_num(v: Value, what: &str) -> Result<i128, String> {
    exact_i128(v, what)
}

fn bool_from_value(v: &Value, what: &str) -> Result<bool, String> {
    let i = exact_i128(v.clone(), what)?;
    match i {
        0 => Ok(false),
        1 => Ok(true),
        _ => Err(format!("{what} must be 0 or 1, got {i}")),
    }
}

fn numbers_from_value(v: Value, what: &str) -> Result<Vec<Fraction>, String> {
    match v {
        Value::Array(items) => Rc::unwrap_or_clone(items)
            .into_iter()
            .map(|x| real_num(x, what))
            .collect::<Result<Vec<_>, _>>(),
        Value::Tensor(t) if t.rank() == 1 => Ok(t.data),
        other => Err(format!(
            "{what} requires a numeric array, got {}",
            other.type_name()
        )),
    }
}

fn integer_array(v: Value, what: &str) -> Result<Vec<i128>, String> {
    numbers_from_value(v, what)?
        .into_iter()
        .enumerate()
        .map(|(i, n)| {
            n.to_i128_exact().ok_or_else(|| {
                format!(
                    "{what}[{i}] requires an exact integer, got {}",
                    n.display_exact()
                )
            })
        })
        .collect()
}

fn sign_num(n: &Fraction) -> Result<i128, String> {
    let s = n.signum()?;
    s.to_i128_exact()
        .ok_or_else(|| format!("cannot determine integer sign of {}", n.display_exact()))
}

fn real_sign_struct(n: &Fraction) -> Result<Value, String> {
    Ok(Value::Number(Fraction::from_i128(sign_num(n)?)))
}

/// 由两个动量符号构造运动相位（正动量为顺时针 +1，非正为逆时针 -1）。
fn build_motion_phase(tx: Fraction, spin: Fraction) -> Value {
    let translation = if tx.is_zero() || tx.is_negative() { -1 } else { 1 };
    let spin_dir = if spin.is_zero() || spin.is_negative() { -1 } else { 1 };
    let chirality = if translation == spin_dir { 1 } else { -1 };
    struct_value(
        "MotionPhase",
        vec![
            ("translation", Value::Number(Fraction::from_i128(translation))),
            ("spin", Value::Number(Fraction::from_i128(spin_dir))),
            ("chirality", Value::Number(Fraction::from_i128(chirality))),
        ],
    )
}

fn parity_chirality(c: &Fraction) -> Result<i128, String> {
    match c.to_i128_exact() {
        Some(1) => Ok(1),
        Some(-1) => Ok(-1),
        _ => Err(format!(
            "chirality must be exactly +1 (same) or -1 (opposite), got {}",
            c.display_exact()
        )),
    }
}

/// 给定手性与基准/漂移能量，构造两侧圆周能量流与极性。
fn build_guided_energy(chirality: i128, base: Fraction, drift: Fraction) -> Value {
    let (cw, ccw) = if chirality == 1 {
        (base.clone() + drift.clone(), base - drift)
    } else {
        (base.clone() - drift.clone(), base + drift)
    };
    let imbalance = cw.clone() - ccw.clone();
    let polarity = sign_num(&imbalance).unwrap_or(0);
    let polarity_v = Value::Number(Fraction::from_i128(polarity));
    struct_value(
        "EnergyFlow",
        vec![
            ("clockwise", Value::Number(cw)),
            ("counter_clockwise", Value::Number(ccw)),
            ("imbalance", Value::Number(imbalance)),
            ("polarity", polarity_v),
        ],
    )
}

/// 构造 Walsh 谱项结构体。
fn term_value(mask: Vec<usize>, coeff: Fraction) -> Value {
    struct_value(
        "SpectrumTerm",
        vec![
            (
                "mask",
                Value::array(mask.into_iter().map(|i| Value::Number(Fraction::from_i128(i as i128))).collect()),
            ),
            ("coefficient", Value::Number(coeff)),
        ],
    )
}

#[derive(Clone, Debug)]
struct SpectrumTerm {
    mask: Vec<usize>,
    coeff: Fraction,
}

fn parse_term(v: &Value, what: &str) -> Result<SpectrumTerm, String> {
    match v {
        Value::Struct(_, fields) => {
            let mask_v = fields
                .get("mask")
                .cloned()
                .ok_or_else(|| format!("{what} term is missing field \"mask\""))?;
            let coeff_v = fields
                .get("coefficient")
                .cloned()
                .ok_or_else(|| format!("{what} term is missing field \"coefficient\""))?;
            let mut mask = Vec::new();
            for (i, x) in integer_array(mask_v, "spectrum term mask")?.into_iter().enumerate() {
                if x < 0 {
                    return Err(format!("{what}: mask entry {i} is negative: {x}"));
                }
                mask.push(usize::try_from(x).map_err(|_| format!("{what}: mask entry overflows usize"))?);
            }
            let coeff = real_num(coeff_v, "spectrum term coefficient")?;
            Ok(SpectrumTerm { mask, coeff })
        }
        other => Err(format!(
            "{what} term must be a SpectrumTerm struct, got {}",
            other.type_name()
        )),
    }
}

fn parse_spectrum(v: Value, what: &str) -> Result<Vec<SpectrumTerm>, String> {
    match v {
        Value::Array(items) => items
            .iter()
            .enumerate()
            .map(|(i, item)| parse_term(item, &format!("{what}[{i}]")))
            .collect(),
        other => Err(format!(
            "{what} requires an array of SpectrumTerm, got {}",
            other.type_name()
        )),
    }
}

fn parse_factors(v: Value, what: &str) -> Result<Vec<Vec<SpectrumTerm>>, String> {
    match v {
        Value::Array(items) => Rc::unwrap_or_clone(items)
            .into_iter()
            .enumerate()
            .map(|(i, item)| parse_spectrum(item, &format!("{what}[{i}]")))
            .collect(),
        other => Err(format!(
            "{what} requires an array of spectra, got {}",
            other.type_name()
        )),
    }
}

fn eval_term(term: &SpectrumTerm, assignment: &[bool]) -> Result<Fraction, String> {
    let mut sign = Fraction::one();
    for &idx in &term.mask {
        let bit = assignment.get(idx).copied().ok_or_else(|| {
            format!(
                "spectrum term mask index {idx} out of bounds for assignment length {}",
                assignment.len()
            )
        })?;
        // P-NP 约定：true 编码为 -1，false 编码为 +1。
        if bit {
            sign = -sign;
        }
    }
    Ok(term.coeff.clone() * sign)
}

fn eval_spectrum(spectrum: &[SpectrumTerm], assignment: &[bool]) -> Result<Fraction, String> {
    let mut total = Fraction::zero();
    for term in spectrum {
        total = total + eval_term(term, assignment)?;
    }
    Ok(total)
}

fn nor_holds_bool(a: bool, b: bool, c: bool) -> bool {
    a == !(b || c)
}

/// 由 P-NP 的 `norFactorSpectrum` 模式选择生成谱项。
fn nor_factor_terms(a: usize, b: usize, c: usize) -> Vec<SpectrumTerm> {
    let t = |mask: Vec<usize>, coeff: i128| SpectrumTerm {
        mask,
        coeff: Fraction::from_i128(coeff),
    };
    if a == b {
        // 锁定模式公式：locked(a, c) = [[], 1], [[a], 1], [[c], -1], [[a, c], -1]
        vec![t(vec![], 1), t(vec![a], 1), t(vec![c], -1), t(vec![a, c], -1)]
    } else if a == c {
        // 锁定模式 locked(a, b)
        vec![t(vec![], 1), t(vec![a], 1), t(vec![b], -1), t(vec![a, b], -1)]
    } else if b == c {
        // 进位模式公式：carries(a, b) = [[], 2], [[a, b], -2]
        vec![t(vec![], 2), t(vec![a, b], -2)]
    } else {
        // open(a, b, c) = 5 项
        vec![
            t(vec![], 4),
            t(vec![a], 2),
            t(vec![a, b], -2),
            t(vec![a, c], -2),
            t(vec![a, b, c], -2),
        ]
    }
}

fn nor_factor_scale_value(a: usize, b: usize, c: usize) -> i128 {
    if a == b && b == c {
        2
    } else if a == b || a == c || b == c {
        4
    } else {
        8
    }
}

fn parse_clauses(v: Value) -> Result<Vec<(usize, usize, usize)>, String> {
    match v {
        Value::Array(items) => Rc::unwrap_or_clone(items)
            .into_iter()
            .enumerate()
            .map(|(i, item)| {
                let vals = match item {
                    Value::Array(xs) => Rc::unwrap_or_clone(xs),
                    other => {
                        return Err(format!(
                            "clause {i} must be an array [a, b, c], got {}",
                            other.type_name()
                        ))
                    }
                };
                if vals.len() != 3 {
                    return Err(format!(
                        "clause {i} must have exactly 3 variable indices, got {}",
                        vals.len()
                    ));
                }
                let mut ids = Vec::with_capacity(3);
                for (j, x) in vals.into_iter().enumerate() {
                    let n = exact_usize(x, &format!("clause {i} index {j}"))?;
                    ids.push(n);
                }
                Ok((ids[0], ids[1], ids[2]))
            })
            .collect(),
        other => Err(format!(
            "clauses must be an array of [a, b, c], got {}",
            other.type_name()
        )),
    }
}

fn validate_clauses(clauses: &[(usize, usize, usize)], n: usize) -> Result<(), String> {
    for (i, &(a, b, c)) in clauses.iter().enumerate() {
        for (name, idx) in [("a", a), ("b", b), ("c", c)] {
            if idx >= n {
                return Err(format!(
                    "clause {i} index {name}={idx} out of bounds for n={n}"
                ));
            }
        }
    }
    Ok(())
}

/// 校验任意长度的部分赋值：-1 表示未定（EI），0 表示 false，1 表示 true。
fn parse_partial_any(v: Value, what: &str) -> Result<Vec<Option<bool>>, String> {
    let vals = integer_array(v, what)?;
    let mut out = Vec::with_capacity(vals.len());
    for (i, x) in vals.into_iter().enumerate() {
        match x {
            -1 => out.push(None),
            0 => out.push(Some(false)),
            1 => out.push(Some(true)),
            other => {
                return Err(format!(
                    "{what}[{i}] must be -1 (unassigned), 0, or 1, got {other}"
                ))
            }
        }
    }
    Ok(out)
}

/// 部分赋值编码：-1 表示未定（EI），0 表示 false，1 表示 true。
fn parse_partial(v: Value, n: usize) -> Result<Vec<Option<bool>>, String> {
    let out = parse_partial_any(v, "partial assignment")?;
    if out.len() != n {
        return Err(format!(
            "partial assignment length {} does not match n={n}",
            out.len()
        ));
    }
    Ok(out)
}

fn assignment_bits(v: Value, what: &str) -> Result<Vec<bool>, String> {
    let vals = integer_array(v, what)?;
    let mut out = Vec::with_capacity(vals.len());
    for (i, x) in vals.into_iter().enumerate() {
        match x {
            0 => out.push(false),
            1 => out.push(true),
            other => return Err(format!("{what}[{i}] must be 0 or 1, got {other}")),
        }
    }
    Ok(out)
}

fn clauses_satisfied(clauses: &[(usize, usize, usize)], assignment: &[bool]) -> bool {
    clauses.iter().all(|&(a, b, c)| {
        nor_holds_bool(assignment[a], assignment[b], assignment[c])
    })
}

fn scale_product(clauses: &[(usize, usize, usize)]) -> Fraction {
    let mut prod = Fraction::one();
    for &(a, b, c) in clauses {
        prod = prod * Fraction::from_i128(nor_factor_scale_value(a, b, c));
    }
    prod
}

fn free_positions(partial: &[Option<bool>]) -> Vec<usize> {
    partial
        .iter()
        .enumerate()
        .filter_map(|(i, v)| if v.is_none() { Some(i) } else { None })
        .collect()
}

fn make_assignment(partial: &[Option<bool>], free: &[usize], mask: u32) -> Vec<bool> {
    let mut out: Vec<bool> = partial
        .iter()
        .map(|v| v.unwrap_or(false))
        .collect();
    for (bit_idx, &pos) in free.iter().enumerate() {
        out[pos] = ((mask >> bit_idx) & 1) == 1;
    }
    out
}

fn grid_frequency(
    clauses: &[(usize, usize, usize)],
    partial: &[Option<bool>],
) -> Result<Fraction, String> {
    let free = free_positions(partial);
    if free.len() > MAX_GRID_FREE {
        return Err(format!(
            "factorized grid enumeration supports at most {MAX_GRID_FREE} free variables, got {}",
            free.len()
        ));
    }
    let total = 1u32 << free.len();
    let mut count = 0i128;
    for mask in 0..total {
        let assignment = make_assignment(partial, &free, mask);
        if clauses_satisfied(clauses, &assignment) {
            count += 1;
        }
    }
    Ok(Fraction::from_i128(count))
}

fn grid_mass(
    clauses: &[(usize, usize, usize)],
    partial: &[Option<bool>],
) -> Result<Fraction, String> {
    let freq = grid_frequency(clauses, partial)?;
    Ok(scale_product(clauses) * freq)
}

fn spectrum_grid_mass(
    factors: &[Vec<SpectrumTerm>],
    n: usize,
    partial: &[Option<bool>],
) -> Result<Fraction, String> {
    for (fi, factor) in factors.iter().enumerate() {
        for (ti, term) in factor.iter().enumerate() {
            if let Some(&bad) = term.mask.iter().find(|&&idx| idx >= n) {
                return Err(format!(
                    "factor {fi} term {ti} mask index {bad} out of bounds for n={n}"
                ));
            }
        }
    }
    let free = free_positions(partial);
    if free.len() > MAX_GRID_FREE {
        return Err(format!(
            "spectrum grid enumeration supports at most {MAX_GRID_FREE} free variables, got {}",
            free.len()
        ));
    }
    let total = 1u32 << free.len();
    let mut sum = Fraction::zero();
    for mask in 0..total {
        let assignment = make_assignment(partial, &free, mask);
        let mut value = Fraction::one();
        for factor in factors {
            value = value * eval_spectrum(factor, &assignment)?;
        }
        sum = sum + value;
    }
    Ok(sum)
}

/// 计算相位在整圈上的正弦与余弦；四分之一圈倍数保持精确有理数。
fn sin_cos_turns(turns: &Fraction) -> (Fraction, Fraction) {
    if turns.is_real() && turns.is_finite() && !turns.is_nan() {
        if let Ok(fl) = turns.to_floor() {
            let frac = turns.clone() - fl;
            let four = frac * Fraction::from_i128(4);
            if let Some(k) = four.to_i128_exact() {
                return match k.rem_euclid(4) {
                    0 => (Fraction::zero(), Fraction::one()),
                    1 => (Fraction::one(), Fraction::zero()),
                    2 => (Fraction::zero(), -Fraction::one()),
                    3 => (-Fraction::one(), Fraction::zero()),
                    _ => unreachable!(),
                };
            }
        }
    }
    let angle = turns.to_f64() * std::f64::consts::TAU;
    (
        Fraction::from_float(angle.sin()),
        Fraction::from_float(angle.cos()),
    )
}

fn zmod_i128(q: i128, value: i128) -> Result<i128, String> {
    if q <= 0 {
        return Err(format!("modulus q must be positive, got {q}"));
    }
    Ok(value.rem_euclid(q))
}

fn add_mod_i128(q: i128, a: i128, b: i128) -> Result<i128, String> {
    let x = a.rem_euclid(q);
    let y = b.rem_euclid(q);
    let sum = x
        .checked_add(y)
        .ok_or_else(|| "modular addition overflows i128".to_string())?;
    Ok(sum.rem_euclid(q))
}

fn mul_mod_i128(q: i128, a: i128, b: i128) -> Result<i128, String> {
    let x = a.rem_euclid(q);
    let y = b.rem_euclid(q);
    let prod = x
        .checked_mul(y)
        .ok_or_else(|| "modular multiplication overflows i128".to_string())?;
    Ok(prod.rem_euclid(q))
}

fn exact_winding_sign(n: &Fraction, index: usize) -> Result<i128, String> {
    // 绕行方向只接受精确的 +1 或 -1，而不是任意正负号。
    match n.to_i128_exact() {
        Some(1) => Ok(1),
        Some(-1) => Ok(-1),
        _ => Err(format!(
            "winding sign[{index}] must be exactly +1 or -1, got {}",
            n.display_exact()
        )),
    }
}

/// 由极性（+1 同向 / -1 反向）构造正漂移振动模式。
fn build_vibration_mode(polarity: i128) -> Value {
    let (spin, chirality) = if polarity == 1 { (1, 1) } else { (-1, -1) };
    let phase = struct_value(
        "MotionPhase",
        vec![
            ("translation", Value::Number(Fraction::one())),
            ("spin", Value::Number(Fraction::from_i128(spin))),
            ("chirality", Value::Number(Fraction::from_i128(chirality))),
        ],
    );
    let flow = build_guided_energy(chirality, Fraction::zero(), Fraction::one());
    struct_value(
        "VibrationMode",
        vec![
            ("phase", phase),
            ("chirality", Value::Number(Fraction::from_i128(chirality))),
            ("base", Value::Number(Fraction::zero())),
            ("drift", Value::Number(Fraction::one())),
            ("flow", flow),
            ("polarity", Value::Number(Fraction::from_i128(polarity))),
        ],
    )
}

/// 构造全息分支选择结构体，直接对应 `HolographicExpansionOfMass`。
fn build_holographic_branch(
    chosen: bool,
    mass_true: Fraction,
    mass_false: Fraction,
) -> Value {
    let polarity = if chosen { 1 } else { -1 };
    let mode = build_vibration_mode(polarity);
    let true_positive = mass_true > Fraction::zero();
    let false_positive = mass_false > Fraction::zero();
    let safe = if chosen { true_positive } else { false_positive };
    struct_value(
        "HolographicBranch",
        vec![
            ("chosen", bool_num(chosen)),
            ("polarity", Value::Number(Fraction::from_i128(polarity))),
            ("mode", mode),
            ("true_positive", bool_num(true_positive)),
            ("false_positive", bool_num(false_positive)),
            ("mass_true", Value::Number(mass_true)),
            ("mass_false", Value::Number(mass_false)),
            ("safe", bool_num(safe)),
        ],
    )
}

/// 执行本模块的内建函数。
pub fn call(name: &str, args: Vec<Value>) -> Result<Value, String> {
    match name {
        "vibration_mode" => {
            expect_args(&args, 1, name)?;
            let c_num = real_num(args[0].clone(), "vibration_mode polarity")?;
            let polarity = parity_chirality(&c_num).map_err(|_| {
                format!(
                    "vibration_mode polarity must be +1 (same/true) or -1 (opposite/false), got {}",
                    c_num.display_exact()
                )
            })?;
            Ok(build_vibration_mode(polarity))
        }
        "fixed_prefix_count" => {
            expect_args(&args, 1, name)?;
            let partial = parse_partial_any(args[0].clone(), "fixed_prefix_count partial")?;
            let count = partial.iter().filter(|x| x.is_some()).count();
            Ok(Value::Number(Fraction::from_i128(count as i128)))
        }
        "multi_frequency_step" => {
            expect_args(&args, 3, name)?;
            let freqs = numbers_from_value(args[0].clone(), "multi_frequency_step frequencies")?;
            let tick = real_num(args[1].clone(), "multi_frequency_step tick")?;
            let mut point = numbers_from_value(args[2].clone(), "multi_frequency_step point")?;
            let needed = freqs
                .len()
                .checked_mul(2)
                .ok_or_else(|| "multi_frequency_step size overflows".to_string())?;
            if point.len() < needed {
                return Err(format!(
                    "multi_frequency_step has {} frequencies but point only has {} coordinates (needs at least {needed})",
                    freqs.len(),
                    point.len()
                ));
            }
            for (i, freq) in freqs.iter().enumerate() {
                let turns = freq.clone() * tick.clone();
                let (sin, cos) = sin_cos_turns(&turns);
                let x = point[2 * i].clone();
                let y = point[2 * i + 1].clone();
                point[2 * i] = cos.clone() * x.clone() - sin.clone() * y.clone();
                point[2 * i + 1] = sin * x + cos * y;
            }
            Ok(array_of_numbers(point))
        }
        "holographic_branch" => {
            expect_args(&args, 4, name)?;
            let n = exact_usize(args[0].clone(), "holographic_branch n")?;
            let clauses = parse_clauses(args[1].clone())?;
            validate_clauses(&clauses, n)?;
            let partial = parse_partial(args[2].clone(), n)?;
            let var = exact_usize(args[3].clone(), "holographic_branch var")?;
            if var >= n {
                return Err(format!(
                    "holographic_branch var {var} out of bounds for n={n}"
                ));
            }
            if partial[var].is_some() {
                return Err(format!(
                    "holographic_branch requires variable {var} to be unassigned (-1)"
                ));
            }
            let mut p_true = partial.clone();
            p_true[var] = Some(true);
            let mut p_false = partial.clone();
            p_false[var] = Some(false);
            let mass_true = grid_mass(&clauses, &p_true)?;
            let mass_false = grid_mass(&clauses, &p_false)?;
            // P-NP 的 chosenBranch 优先选择 true 分支，否则选择 false。
            let chosen = mass_true > Fraction::zero();
            Ok(build_holographic_branch(chosen, mass_true, mass_false))
        }
        "motion_phase" => {
            expect_args(&args, 2, name)?;
            let tx = real_num(args[0].clone(), "motion_phase translation momentum")?;
            let spin = real_num(args[1].clone(), "motion_phase spin momentum")?;
            Ok(build_motion_phase(tx, spin))
        }
        "guided_energy" => {
            expect_args(&args, 3, name)?;
            let c_num = real_num(args[0].clone(), "guided_energy chirality")?;
            let chirality = parity_chirality(&c_num)?;
            let base = real_num(args[1].clone(), "guided_energy base")?;
            let drift = real_num(args[2].clone(), "guided_energy drift")?;
            Ok(build_guided_energy(chirality, base, drift))
        }
        "flow_polarity" => {
            expect_args(&args, 2, name)?;
            let cw = real_num(args[0].clone(), "flow_polarity clockwise")?;
            let ccw = real_num(args[1].clone(), "flow_polarity counter_clockwise")?;
            real_sign_struct(&(cw - ccw))
        }
        "resonance" => {
            expect_args(&args, 4, name)?;
            let tx = real_num(args[0].clone(), "resonance translation momentum")?;
            let spin = real_num(args[1].clone(), "resonance spin momentum")?;
            let base = real_num(args[2].clone(), "resonance base")?;
            let drift = real_num(args[3].clone(), "resonance drift")?;
            if drift.is_zero() || drift.is_negative() {
                return Err(format!(
                    "resonance requires positive drift (0 < drift), got {}",
                    drift.display_exact()
                ));
            }
            let chirality = if (tx.is_zero() || tx.is_negative()) == (spin.is_zero() || spin.is_negative()) {
                1
            } else {
                -1
            };
            let phase = build_motion_phase(tx, spin);
            let flow = build_guided_energy(chirality, base.clone(), drift.clone());
            let polarity = match &flow {
                Value::Struct(_, fields) => fields
                    .get("polarity")
                    .cloned()
                    .unwrap_or(Value::Number(Fraction::zero())),
                _ => Value::Number(Fraction::zero()),
            };
            Ok(struct_value(
                "Resonance",
                vec![
                    ("phase", phase),
                    ("chirality", Value::Number(Fraction::from_i128(chirality))),
                    ("base", Value::Number(base)),
                    ("drift", Value::Number(drift)),
                    ("flow", flow),
                    ("polarity", polarity),
                ],
            ))
        }
        "circle_interaction" => {
            expect_args(&args, 4, name)?;
            let old_cw = real_num(args[0].clone(), "circle_interaction old clockwise")?;
            let old_ccw = real_num(args[1].clone(), "circle_interaction old counter_clockwise")?;
            let new_cw = real_num(args[2].clone(), "circle_interaction new clockwise")?;
            let new_ccw = real_num(args[3].clone(), "circle_interaction new counter_clockwise")?;
            let net_cw = old_cw + new_cw;
            let net_ccw = old_ccw + new_ccw;
            let imbalance = net_cw.clone() - net_ccw.clone();
            let chirality = if sign_num(&imbalance)? == 1 { 1 } else { -1 };
            let polarity = if sign_num(&imbalance)? == 1 { 1 } else { -1 };
            Ok(struct_value(
                "Interaction",
                vec![
                    ("net_clockwise", Value::Number(net_cw)),
                    ("net_counter_clockwise", Value::Number(net_ccw)),
                    ("imbalance", Value::Number(imbalance)),
                    ("chirality", Value::Number(Fraction::from_i128(chirality))),
                    ("polarity", Value::Number(Fraction::from_i128(polarity))),
                ],
            ))
        }
        "winding" => {
            expect_args(&args, 1, name)?;
            let nums = numbers_from_value(args[0].clone(), "winding signs")?;
            let mut total = Fraction::zero();
            for (i, n) in nums.iter().enumerate() {
                let s = exact_winding_sign(n, i)?;
                total = total + Fraction::from_i128(s);
            }
            Ok(Value::Number(total))
        }
        "winding_harmony" => {
            expect_args(&args, 1, name)?;
            let nums = numbers_from_value(args[0].clone(), "winding_harmony signs")?;
            let mut total = 0i128;
            for (i, n) in nums.iter().enumerate() {
                total += exact_winding_sign(n, i)?;
            }
            Ok(bool_num(total == 0))
        }
        "plane_rotate" => {
            expect_args(&args, 3, name)?;
            let turns = real_num(args[0].clone(), "plane_rotate turns")?;
            let x = real_num(args[1].clone(), "plane_rotate x")?;
            let y = real_num(args[2].clone(), "plane_rotate y")?;
            let (s, c) = sin_cos_turns(&turns);
            let nx = c.clone() * x.clone() - s.clone() * y.clone();
            let ny = s * x + c * y;
            Ok(array_of_numbers(vec![nx, ny]))
        }
        "hypersphere_step" => {
            expect_args(&args, 2, name)?;
            let turns = real_num(args[0].clone(), "hypersphere_step turns")?;
            let mut point = numbers_from_value(args[1].clone(), "hypersphere_step point")?;
            if point.len() < 2 {
                return Err(format!(
                    "hypersphere_step requires a point with at least 2 coordinates, got {}",
                    point.len()
                ));
            }
            let (s, c) = sin_cos_turns(&turns);
            let x = point[0].clone();
            let y = point[1].clone();
            point[0] = c.clone() * x.clone() - s.clone() * y.clone();
            point[1] = s * x + c * y;
            Ok(array_of_numbers(point))
        }
        "zmod" => {
            expect_args(&args, 2, name)?;
            let q = exact_int_num(args[0].clone(), "zmod modulus")?;
            let v = exact_int_num(args[1].clone(), "zmod value")?;
            Ok(Value::Number(Fraction::from_i128(zmod_i128(q, v)?)))
        }
        "zmod_phase" => {
            expect_args(&args, 3, name)?;
            let q = exact_int_num(args[0].clone(), "zmod_phase modulus")?;
            let freq = exact_int_num(args[1].clone(), "zmod_phase frequency")?;
            let tick = exact_int_num(args[2].clone(), "zmod_phase tick")?;
            if tick < 0 {
                return Err(format!("zmod_phase tick must be non-negative, got {tick}"));
            }
            Ok(Value::Number(Fraction::from_i128(mul_mod_i128(q, freq, tick)?)))
        }
        "total_phase_at" => {
            expect_args(&args, 3, name)?;
            let q = exact_int_num(args[0].clone(), "total_phase_at modulus")?;
            let freqs = integer_array(args[1].clone(), "total_phase_at frequencies")?;
            let tick = exact_int_num(args[2].clone(), "total_phase_at tick")?;
            if tick < 0 {
                return Err(format!("total_phase_at tick must be non-negative, got {tick}"));
            }
            let mut sum = 0i128;
            for f in freqs {
                sum = add_mod_i128(q, sum, f)?;
            }
            Ok(Value::Number(Fraction::from_i128(mul_mod_i128(q, sum, tick)?)))
        }
        "phase_resonant" => {
            expect_args(&args, 2, name)?;
            let q = exact_int_num(args[0].clone(), "phase_resonant modulus")?;
            let freqs = integer_array(args[1].clone(), "phase_resonant frequencies")?;
            let mut sum = 0i128;
            for f in freqs {
                sum = add_mod_i128(q, sum, f)?;
            }
            Ok(bool_num(sum == 0))
        }
        "cycle_phase" => {
            expect_args(&args, 3, name)?;
            let n = exact_int_num(args[0].clone(), "cycle_phase n")?;
            if n <= 0 {
                return Err(format!("cycle_phase n must be positive, got {n}"));
            }
            let index = exact_int_num(args[1].clone(), "cycle_phase index")?;
            if index < 0 {
                return Err(format!("cycle_phase index must be non-negative, got {index}"));
            }
            let positive = bool_from_value(&args[2], "cycle_phase positive bit")?;
            let residue = if positive {
                zmod_i128(n, index)?
            } else {
                zmod_i128(n, -index)?
            };
            Ok(Value::Number(Fraction::from_i128(residue)))
        }
        "cycle_step" => {
            expect_args(&args, 2, name)?;
            let n = exact_int_num(args[0].clone(), "cycle_step n")?;
            if n <= 0 {
                return Err(format!("cycle_step n must be positive, got {n}"));
            }
            let phase = exact_int_num(args[1].clone(), "cycle_step phase")?;
            Ok(Value::Number(Fraction::from_i128(add_mod_i128(n, phase, 1)?)))
        }
        "cycle_phase_spectrum" => {
            expect_args(&args, 1, name)?;
            let n = exact_int_num(args[0].clone(), "cycle_phase_spectrum n")?;
            if n < 2 {
                return Err(format!(
                    "cycle_phase_spectrum requires n >= 2, got {n}"
                ));
            }
            let step_three = 3i128.rem_euclid(n);
            let triangle = step_three == 0;
            let iff = triangle == (n == 3);
            Ok(struct_value(
                "CycleSpectrum",
                vec![
                    ("length", Value::Number(Fraction::from_i128(n))),
                    ("step_three", Value::Number(Fraction::from_i128(step_three))),
                    ("triangle_phase_zero", bool_num(triangle)),
                    ("triangle_iff_three", bool_num(iff)),
                    ("closure_step", Value::Number(Fraction::from_i128(n.rem_euclid(n)))),
                    ("satisfiable", bool_num(true)),
                ],
            ))
        }
        "rolling_turns" => {
            expect_args(&args, 3, name)?;
            let r1 = real_num(args[0].clone(), "rolling_turns r1")?;
            let r2 = real_num(args[1].clone(), "rolling_turns r2")?;
            let turns1 = real_num(args[2].clone(), "rolling_turns turns1")?;
            if r2.is_zero() {
                return Err("rolling_turns requires r2 != 0".to_string());
            }
            Ok(Value::Number(turns1 * r1.clone() / r2))
        }
        "rolling_contact" => {
            expect_args(&args, 4, name)?;
            let r1 = real_num(args[0].clone(), "rolling_contact r1")?;
            let r2 = real_num(args[1].clone(), "rolling_contact r2")?;
            let t1 = real_num(args[2].clone(), "rolling_contact turns1")?;
            let t2 = real_num(args[3].clone(), "rolling_contact turns2")?;
            Ok(bool_num(r1 * t1 == r2 * t2))
        }
        "walsh_char" => {
            expect_args(&args, 2, name)?;
            let mask = integer_array(args[0].clone(), "walsh_char mask")?;
            let assignment = assignment_bits(args[1].clone(), "walsh_char assignment")?;
            let mut sign = Fraction::one();
            for (i, idx) in mask.into_iter().enumerate() {
                if idx < 0 {
                    return Err(format!("walsh_char mask[{i}] is negative: {idx}"));
                }
                let idx = usize::try_from(idx)
                    .map_err(|_| format!("walsh_char mask[{i}] overflows usize"))?;
                let bit = assignment.get(idx).copied().ok_or_else(|| {
                    format!(
                        "walsh_char mask[{i}]={idx} out of bounds for assignment length {}",
                        assignment.len()
                    )
                })?;
                if bit {
                    sign = -sign;
                }
            }
            Ok(Value::Number(sign))
        }
        "spectrum_eval" => {
            expect_args(&args, 2, name)?;
            let spectrum = parse_spectrum(args[0].clone(), "spectrum_eval")?;
            let assignment = assignment_bits(args[1].clone(), "spectrum_eval assignment")?;
            Ok(Value::Number(eval_spectrum(&spectrum, &assignment)?))
        }
        "factorized_spectrum_eval" => {
            expect_args(&args, 2, name)?;
            let factors = parse_factors(args[0].clone(), "factorized_spectrum_eval")?;
            let assignment =
                assignment_bits(args[1].clone(), "factorized_spectrum_eval assignment")?;
            let mut value = Fraction::one();
            for factor in &factors {
                value = value * eval_spectrum(factor, &assignment)?;
            }
            Ok(Value::Number(value))
        }
        "factorized_spectrum_expand" => {
            expect_args(&args, 1, name)?;
            let factors = parse_factors(args[0].clone(), "factorized_spectrum_expand")?;
            let mut terms = vec![SpectrumTerm {
                mask: Vec::new(),
                coeff: Fraction::one(),
            }];
            for factor in factors {
                let new_len = terms
                    .len()
                    .checked_mul(factor.len())
                    .ok_or_else(|| "factorized_spectrum_expand size overflows".to_string())?;
                if new_len > MAX_EXPAND_TERMS {
                    return Err(format!(
                        "factorized_spectrum_expand would produce {new_len} terms (limit {MAX_EXPAND_TERMS})"
                    ));
                }
                let mut next = Vec::with_capacity(new_len);
                for a in &terms {
                    for b in &factor {
                        let mut mask = a.mask.clone();
                        mask.extend(b.mask.iter().copied());
                        next.push(SpectrumTerm {
                            mask,
                            coeff: a.coeff.clone() * b.coeff.clone(),
                        });
                    }
                }
                terms = next;
            }
            Ok(Value::array(
                terms
                    .into_iter()
                    .map(|t| term_value(t.mask, t.coeff))
                    .collect(),
            ))
        }
        "factorized_spectrum_storage" => {
            expect_args(&args, 1, name)?;
            let factors = parse_factors(args[0].clone(), "factorized_spectrum_storage")?;
            let total: usize = factors.iter().map(|f| f.len()).sum();
            Ok(Value::Number(Fraction::from_i128(total as i128)))
        }
        "nor_factor_spectrum" => {
            expect_args(&args, 3, name)?;
            let a = exact_usize(args[0].clone(), "nor_factor_spectrum a")?;
            let b = exact_usize(args[1].clone(), "nor_factor_spectrum b")?;
            let c = exact_usize(args[2].clone(), "nor_factor_spectrum c")?;
            let terms = nor_factor_terms(a, b, c);
            Ok(Value::array(
                terms
                    .into_iter()
                    .map(|t| term_value(t.mask, t.coeff))
                    .collect(),
            ))
        }
        "nor_factor_scale" => {
            expect_args(&args, 3, name)?;
            let a = exact_usize(args[0].clone(), "nor_factor_scale a")?;
            let b = exact_usize(args[1].clone(), "nor_factor_scale b")?;
            let c = exact_usize(args[2].clone(), "nor_factor_scale c")?;
            Ok(Value::Number(Fraction::from_i128(nor_factor_scale_value(a, b, c))))
        }
        "nor_holds" => {
            expect_args(&args, 4, name)?;
            let a = exact_usize(args[0].clone(), "nor_holds a")?;
            let b = exact_usize(args[1].clone(), "nor_holds b")?;
            let c = exact_usize(args[2].clone(), "nor_holds c")?;
            let assignment = assignment_bits(args[3].clone(), "nor_holds assignment")?;
            for (name, idx) in [("a", a), ("b", b), ("c", c)] {
                if idx >= assignment.len() {
                    return Err(format!(
                        "nor_holds index {name}={idx} out of bounds for assignment length {}",
                        assignment.len()
                    ));
                }
            }
            Ok(bool_num(nor_holds_bool(
                assignment[a],
                assignment[b],
                assignment[c],
            )))
        }
        "nor_clause_factors" => {
            expect_args(&args, 1, name)?;
            let clauses = parse_clauses(args[0].clone())?;
            let mut factors = Vec::with_capacity(clauses.len());
            for (a, b, c) in clauses {
                let terms = nor_factor_terms(a, b, c);
                factors.push(Value::array(
                    terms
                        .into_iter()
                        .map(|t| term_value(t.mask, t.coeff))
                        .collect(),
                ));
            }
            Ok(Value::array(factors))
        }
        "factorized_grid_frequency" => {
            expect_args(&args, 3, name)?;
            let n = exact_usize(args[0].clone(), "factorized_grid_frequency n")?;
            let clauses = parse_clauses(args[1].clone())?;
            validate_clauses(&clauses, n)?;
            let partial = parse_partial(args[2].clone(), n)?;
            Ok(Value::Number(grid_frequency(&clauses, &partial)?))
        }
        "factorized_grid_mass" => {
            expect_args(&args, 3, name)?;
            let n = exact_usize(args[0].clone(), "factorized_grid_mass n")?;
            let clauses = parse_clauses(args[1].clone())?;
            validate_clauses(&clauses, n)?;
            let partial = parse_partial(args[2].clone(), n)?;
            Ok(Value::Number(grid_mass(&clauses, &partial)?))
        }
        "spectrum_grid_mass" => {
            expect_args(&args, 3, name)?;
            let n = exact_usize(args[0].clone(), "spectrum_grid_mass n")?;
            let factors = parse_factors(args[1].clone(), "spectrum_grid_mass factors")?;
            let partial = parse_partial(args[2].clone(), n)?;
            let mass = spectrum_grid_mass(&factors, n, &partial)?;
            Ok(Value::Number(mass))
        }
        "factorized_mass_split" => {
            expect_args(&args, 4, name)?;
            let n = exact_usize(args[0].clone(), "factorized_mass_split n")?;
            let clauses = parse_clauses(args[1].clone())?;
            validate_clauses(&clauses, n)?;
            let partial = parse_partial(args[2].clone(), n)?;
            let var = exact_usize(args[3].clone(), "factorized_mass_split var")?;
            if var >= n {
                return Err(format!("factorized_mass_split var {var} out of bounds for n={n}"));
            }
            if partial[var].is_some() {
                return Err(format!(
                    "factorized_mass_split requires variable {var} to be unassigned (-1)"
                ));
            }
            let current = grid_mass(&clauses, &partial)?;
            let mut p_true = partial.clone();
            p_true[var] = Some(true);
            let mut p_false = partial.clone();
            p_false[var] = Some(false);
            let branch_true = grid_mass(&clauses, &p_true)?;
            let branch_false = grid_mass(&clauses, &p_false)?;
            let conserved = current == branch_true.clone() + branch_false.clone();
            Ok(struct_value(
                "MassSplit",
                vec![
                    ("current", Value::Number(current)),
                    ("branch_true", Value::Number(branch_true)),
                    ("branch_false", Value::Number(branch_false)),
                    ("conserved", bool_num(conserved)),
                ],
            ))
        }
        "factorized_branch_potential" => {
            expect_args(&args, 5, name)?;
            let n = exact_usize(args[0].clone(), "factorized_branch_potential n")?;
            let clauses = parse_clauses(args[1].clone())?;
            validate_clauses(&clauses, n)?;
            let partial = parse_partial(args[2].clone(), n)?;
            let var = exact_usize(args[3].clone(), "factorized_branch_potential var")?;
            if var >= n {
                return Err(format!(
                    "factorized_branch_potential var {var} out of bounds for n={n}"
                ));
            }
            if partial[var].is_some() {
                return Err(format!(
                    "factorized_branch_potential requires variable {var} to be unassigned (-1)"
                ));
            }
            let branch = bool_from_value(&args[4], "factorized_branch_potential branch")?;
            let mut pinned = partial;
            pinned[var] = Some(branch);
            let mass = grid_mass(&clauses, &pinned)?;
            Ok(bool_num(mass > Fraction::zero()))
        }
        "" => Err("empty builtin name".to_string()),
        other => Err(format!("unknown P-NP math builtin {other:?}")),
    }
}
